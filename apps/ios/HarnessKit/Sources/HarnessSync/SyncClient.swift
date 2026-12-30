import Foundation
import HarnessProtocol
import Observation

public enum CommandError: Error, Codable, Equatable {
    case offline
    case unconfirmed
    case rejected(String)
}

@MainActor
@Observable
public final class SyncClient {
    public enum Link: Equatable, Sendable {
        case connecting, online, offline, unauthorized, incompatible
    }

    struct Timing {
        var connect: Duration = .seconds(10)
        var heartbeat: Duration = .seconds(10)
        var pong: Duration = .seconds(30)
        var probe: Duration = .milliseconds(1500)
        var grace: Duration = .seconds(3)
        var firstRetry: Duration = .milliseconds(250)
        var lastRetry: Duration = .seconds(10)
        var save: Duration = .seconds(15)
    }

    private enum Ending: Error {
        case incompatible
    }

    public let workspace = Workspace()
    public let requests: ChangeRequests
    public private(set) var link = Link.connecting
    public private(set) var hasState = false
    public private(set) var outbox: [QueuedMessage] = []

    public let endpoint: Endpoint
    @ObservationIgnored private let build: String
    @ObservationIgnored private let store: LocalStore
    @ObservationIgnored private let transport: any Transport
    @ObservationIgnored private let clock: any Clock<Duration>
    @ObservationIgnored private let timing: Timing
    @ObservationIgnored private var journal: Journal
    @ObservationIgnored private var lastSeq: UInt64?
    @ObservationIgnored private var connection: (any Connection)?
    @ObservationIgnored private var outgoing: AsyncStream<ClientMessage>.Continuation?
    @ObservationIgnored private var replies: [UInt64: CheckedContinuation<Void, any Error>] = [:]
    @ObservationIgnored private var loop: Task<Void, Never>?
    @ObservationIgnored private var pause: Task<Void, any Error>?
    @ObservationIgnored private var grace: Task<Void, any Error>?
    @ObservationIgnored private var saving: Task<Void, any Error>?
    @ObservationIgnored private var activeSave: Task<Void, any Error>?
    @ObservationIgnored private var saveGeneration: UInt64 = 0
    @ObservationIgnored private var dirtyVersion: UInt64 = 0
    @ObservationIgnored private var savedVersion: UInt64 = 0
    @ObservationIgnored private var retry: Duration
    @ObservationIgnored private var isActive = true

    public convenience init(endpoint: Endpoint, build: String, store: LocalStore) throws {
        try self.init(
            endpoint: endpoint, build: build, store: store, transport: WebSocketTransport(),
            clock: ContinuousClock(), timing: Timing())
    }

    init(
        endpoint: Endpoint, build: String, store: LocalStore, transport: any Transport,
        clock: any Clock<Duration>, timing: Timing
    ) throws {
        self.endpoint = endpoint
        self.build = build
        self.store = store
        self.transport = transport
        self.clock = clock
        self.timing = timing
        retry = timing.firstRetry
        journal = try store.loadJournal()
        requests = try ChangeRequests(store: store)
        outbox = journal.outbox
        if let saved = store.loadWorkspace(), saved.clientID == journal.clientID {
            workspace.replace(with: saved.state)
            lastSeq = saved.seq
            hasState = true
        }
    }

    public var isReadOnly: Bool { link == .incompatible }

    public func start() {
        guard loop == nil else { return }
        startGrace()
        loop = Task { await run() }
    }

    public func stop() {
        saveGeneration &+= 1
        for task in [pause, grace, saving, activeSave] { task?.cancel() }
        saving = nil
        activeSave = nil
        loop?.cancel()
        loop = nil
        connection?.close()
        requests.release()
        disconnected()
        if link == .online { link = .connecting }
    }

    public func enterBackground() async throws {
        setActive(false)
        grace?.cancel()
        try await saveNow()
    }

    public func enterForeground() async {
        setActive(true)
        guard loop != nil else {
            start()
            return
        }
        if link != .online {
            startGrace()
            retryNow()
            return
        }
        guard let connection else { return }
        do {
            try await within(timing.probe, on: clock) { try await connection.ping() }
        } catch {
            connection.close()
            retryNow()
        }
    }

    public func perform(_ command: Command) async throws {
        guard link == .online, let outgoing else { throw CommandError.offline }
        let id = try nextID()
        try await withCheckedThrowingContinuation { reply in
            replies[id] = reply
            outgoing.yield(.command(id: id, command))
        }
    }

    public func requestChanges(from agent: String) async throws -> Bool {
        do {
            guard let command = try requests.begin(agent) else { return false }
            try await perform(command)
        } catch {
            try requests.fail(agent, with: error as? CommandError)
            throw error
        }
        try requests.finish(agent)
        return true
    }

    public func say(
        _ content: QueuedMessage.Content, attachments: [Chat.Attachment] = [],
        replyTo: String? = nil
    ) throws {
        try enqueue(content, attachments: attachments, replyTo: replyTo, replacing: nil)
    }

    public func retry(_ message: QueuedMessage) throws {
        try enqueue(
            message.content, attachments: message.attachments, replyTo: message.replyTo,
            replacing: message.id)
    }

    public func discard(_ message: QueuedMessage) throws {
        try update { $0.outbox.removeAll { $0.id == message.id } }
    }

    public func uploadAttachment(
        name: String, mime: String, data: Data
    ) async throws -> Chat.Attachment {
        var request = endpoint.request(Self.attachmentsPath)
        request.httpMethod = "POST"
        request.setValue(mime, forHTTPHeaderField: "Content-Type")
        request.setValue(
            name.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed),
            forHTTPHeaderField: "X-Filename")
        let (answer, response) = try await URLSession.shared.upload(for: request, from: data)
        guard (response as? HTTPURLResponse)?.statusCode == 201 else {
            throw URLError(.badServerResponse)
        }
        return try Wire.decoder().decode(Chat.Attachment.self, from: answer)
    }

    public func downloadAttachment(_ attachment: Chat.Attachment) async throws -> URL {
        try await download(
            "\(Self.attachmentsPath)/\(attachment.id)", to: store.file(for: attachment))
    }

    public func downloadPoster(of attachment: Chat.Attachment) async throws -> URL {
        try await download(
            "\(Self.attachmentsPath)/\(attachment.id)/thumb", to: store.poster(for: attachment))
    }

    private static let attachmentsPath = "/v1/chat/attachments"

    private func download(_ path: String, to file: URL) async throws -> URL {
        let files = FileManager.default
        if files.fileExists(atPath: file.path) { return file }
        let (download, response) = try await URLSession.shared.download(for: endpoint.request(path))
        defer { try? files.removeItem(at: download) }
        try Task.checkCancellation()
        guard (response as? HTTPURLResponse)?.statusCode == 200 else {
            throw URLError(.badServerResponse)
        }
        if !files.fileExists(atPath: file.path) {
            try files.createDirectory(
                at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
            try files.moveItem(at: download, to: file)
        }
        return file
    }

    private func enqueue(
        _ content: QueuedMessage.Content, attachments: [Chat.Attachment], replyTo: String?,
        replacing old: UInt64?
    ) throws {
        let message = QueuedMessage(
            id: journal.lastID + 1, content: content, replyTo: replyTo, error: nil,
            attachments: attachments)
        try update {
            $0.lastID = message.id
            $0.outbox.removeAll { $0.id == old }
            $0.outbox.append(message)
        }
        transmit(message)
    }

    private func run() async {
        while true {
            let ending = await ending()
            guard !Task.isCancelled else { return }
            disconnected()
            let delay = retry
            switch ending {
            case TransportError.unauthorized:
                end(as: .unauthorized)
                return
            case Ending.incompatible:
                end(as: .incompatible)
                return
            default:
                retry = min(retry * 2, timing.lastRetry)
            }
            if link == .online { startGrace() }
            await wait(delay)
        }
    }

    private func ending() async -> any Error {
        do { try await session() } catch { return error }
    }

    private func session() async throws -> Never {
        let request = endpoint.request("/v1/ws")
        let transport = transport
        let connection = try await within(timing.connect, on: clock) {
            try await transport.connect(request)
        }
        defer { connection.close() }
        try Task.checkCancellation()
        let (messages, outgoing) = AsyncStream<ClientMessage>.makeStream()
        self.connection = connection
        self.outgoing = outgoing
        outgoing.yield(.hello(build: build, clientID: journal.clientID, lastSeq: lastSeq))
        async let _ = heartbeat(connection)
        async let _ = send(messages, over: connection)
        while true {
            let message = try await Self.next(connection)
            try Task.checkCancellation()
            try receive(message)
        }
    }

    @concurrent
    private func send(
        _ messages: AsyncStream<ClientMessage>, over connection: any Connection
    ) async throws {
        defer { connection.close() }
        for await message in messages {
            let data = try Wire.encoder().encode(message)
            try await connection.send(String(decoding: data, as: UTF8.self))
        }
    }

    private func heartbeat(_ connection: any Connection) async throws -> Never {
        defer { connection.close() }
        while true {
            try await clock.sleep(for: timing.heartbeat)
            try await within(timing.pong, on: clock) { try await connection.ping() }
            retry = timing.firstRetry
        }
    }

    @concurrent
    private static func next(_ connection: any Connection) async throws -> ServerMessage {
        try await Wire.decoder().decode(ServerMessage.self, from: connection.receive())
    }

    private func receive(_ message: ServerMessage) throws {
        switch message {
        case .welcome:
            grace?.cancel()
            link = .online
            setActive(isActive)
            for message in outbox where message.error == nil { transmit(message) }
        case .updateRequired:
            throw Ending.incompatible
        case .snapshot(let seq, let state):
            lastSeq = seq
            workspace.replace(with: state)
            hasState = true
            saveSoon()
            try requests.keep(only: state.agents.agents)
        case .event(let seq, let event):
            guard let lastSeq, seq > lastSeq else { return }
            self.lastSeq = seq
            workspace.apply(event)
            saveSoon()
            if case .agents(.agentRemoved) = event {
                try requests.keep(only: workspace.agents.agents)
            }
        case .unknownEvent(let seq):
            guard let lastSeq, seq > lastSeq else { return }
            self.lastSeq = seq
            saveSoon()
        case .reply(let id, let error):
            try settle(id, rejection: error)
        case .unknown:
            break
        }
    }

    private func settle(_ id: UInt64, rejection: String?) throws {
        if let reply = replies.removeValue(forKey: id) {
            reply.resume(
                with: rejection.map { .failure(CommandError.rejected($0)) } ?? .success(()))
        } else if let index = outbox.firstIndex(where: { $0.id == id }) {
            try update { journal in
                if let rejection {
                    journal.outbox[index].error = rejection
                } else {
                    journal.outbox.remove(at: index)
                }
            }
        }
    }

    private func disconnected() {
        connection = nil
        outgoing = nil
        for reply in replies.values { reply.resume(throwing: CommandError.unconfirmed) }
        replies = [:]
    }

    private func setActive(_ active: Bool) {
        isActive = active
        guard link == .online else { return }
        outgoing?.yield(.setActive(active))
    }

    private func transmit(_ message: QueuedMessage) {
        guard link == .online else { return }
        outgoing?.yield(.command(id: message.id, message.command))
    }

    private func end(as link: Link) {
        grace?.cancel()
        self.link = link
        loop = nil
    }

    private func startGrace() {
        guard link != .incompatible else { return }
        grace?.cancel()
        link = .connecting
        guard isActive else { return }
        grace = Task {
            try await clock.sleep(for: timing.grace)
            try Task.checkCancellation()
            if link == .connecting { link = .offline }
        }
    }

    private func wait(_ delay: Duration) async {
        let clock = clock
        let pause = Task { try await clock.sleep(for: delay) }
        self.pause = pause
        _ = await pause.result
    }

    private func retryNow() {
        retry = timing.firstRetry
        pause?.cancel()
    }

    private func nextID() throws -> UInt64 {
        try update { $0.lastID += 1 }
        return journal.lastID
    }

    private func update(_ change: (inout Journal) -> Void) throws {
        var next = journal
        change(&next)
        try store.save(next)
        journal = next
        if outbox != next.outbox {
            outbox = next.outbox
        }
    }

    private func saveSoon() {
        dirtyVersion &+= 1
        guard saving == nil, activeSave == nil else { return }
        let generation = saveGeneration
        saving = Task {
            try await clock.sleep(for: timing.save)
            try Task.checkCancellation()
            guard saveGeneration == generation else { return }
            saving = nil
            try await saveNow(immediate: false)
        }
    }

    private func saveNow(immediate: Bool = true) async throws {
        saving?.cancel()
        saving = nil
        while let current = activeSave {
            try await current.value
            try Task.checkCancellation()
        }
        while let seq = lastSeq, dirtyVersion != savedVersion {
            let targetVersion = dirtyVersion
            let generation = saveGeneration
            let snapshot = SavedWorkspace(
                clientID: journal.clientID, seq: seq, state: workspace.state)
            let work = Task { try await store.save(snapshot) }
            activeSave = work
            do {
                try await work.value
            } catch {
                if saveGeneration == generation { activeSave = nil }
                throw error
            }
            if saveGeneration == generation { activeSave = nil }
            guard saveGeneration == generation else { return }
            savedVersion = targetVersion
            if !immediate {
                if dirtyVersion != savedVersion {
                    saveSoon()
                }
                return
            }
        }
    }
}
