import Foundation
import HarnessProtocol

public struct QueuedMessage: Codable, Equatable, Identifiable, Sendable {
    public enum Content: Codable, Equatable, Sendable {
        case text(String)
        case audio(mime: String, data: Data, durationMs: Int)
    }

    public var id: UInt64
    public var content: Content
    public var replyTo: String?
    public var error: String?
    @Default public var attachments: [Chat.Attachment]

    public init(
        id: UInt64, content: Content, replyTo: String?, error: String?,
        attachments: [Chat.Attachment] = []
    ) {
        self.id = id
        self.content = content
        self.replyTo = replyTo
        self.error = error
        self._attachments = Default(wrappedValue: attachments)
    }

    var command: Command {
        switch content {
        case .text(let text):
            .chat(.send(text: text, replyTo: replyTo, attachments: attachments))
        case .audio(let mime, let data, let durationMs):
            .chat(
                .sendAudio(
                    mime: mime, dataB64: data.base64EncodedString(), durationMs: durationMs,
                    replyTo: replyTo))
        }
    }
}

public struct Journal: Codable, Equatable, Sendable {
    public var clientID: String
    public var lastID: UInt64 = 0
    public var outbox: [QueuedMessage] = []

    public init(clientID: String = UUID().uuidString) {
        self.clientID = clientID
    }
}

public struct SavedWorkspace: Codable, Equatable, Sendable {
    public var clientID: String
    public var seq: UInt64
    public var state: WorkspaceState

    public init(clientID: String, seq: UInt64, state: WorkspaceState) {
        self.clientID = clientID
        self.seq = seq
        self.state = state
    }
}

public struct LocalStore: Sendable {
    private let journalFile: URL
    private let workspaceFile: URL
    private let requestsFile: URL
    private let attachments: URL

    public init(directory: URL, caches: URL = .cachesDirectory) throws {
        var directory = directory
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try directory.setResourceValues(values)
        journalFile = directory.appending(path: "journal.json")
        workspaceFile = directory.appending(path: "workspace.json")
        requestsFile = directory.appending(path: "requests.json")
        attachments = caches.appending(path: "MangoHarnessAttachments")
    }

    public func loadJournal() throws -> Journal {
        if let journal: Journal = try load(journalFile) { return journal }
        let journal = Journal()
        try save(journal)
        return journal
    }

    public func save(_ journal: Journal) throws {
        try write(journal, to: journalFile)
    }

    func loadRequests() throws -> [String: ChangeRequest] {
        try load(requestsFile) ?? [:]
    }

    func save(_ requests: [String: ChangeRequest]) throws {
        try write(requests, to: requestsFile)
    }

    public func loadWorkspace() -> SavedWorkspace? {
        try? load(workspaceFile)
    }

    @concurrent
    public func save(_ workspace: SavedWorkspace) async throws {
        try Task.checkCancellation()
        try write(workspace, to: workspaceFile)
    }

    public func clear() throws {
        for file in [journalFile, workspaceFile, requestsFile, attachments]
        where FileManager.default.fileExists(atPath: file.path) {
            try FileManager.default.removeItem(at: file)
        }
    }

    func file(for attachment: Chat.Attachment) -> URL {
        attachments.appending(path: attachment.id)
            .appending(path: attachment.name.replacing("/", with: "-"))
    }

    func poster(for attachment: Chat.Attachment) -> URL {
        attachments.appending(path: "\(attachment.id).jpg")
    }

    private func load<Value: Decodable>(_ file: URL) throws -> Value? {
        guard FileManager.default.fileExists(atPath: file.path) else { return nil }
        return try JSONDecoder().decode(Value.self, from: Data(contentsOf: file))
    }

    private func write(_ value: some Encodable, to file: URL) throws {
        try JSONEncoder().encode(value).write(
            to: file, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
    }
}
