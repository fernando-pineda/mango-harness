import CoreGraphics
import Foundation
import HarnessSync
import Observation

@MainActor
@Observable
public final class BrowserStream {
    public private(set) var isLive = false
    public private(set) var isGone = false
    public private(set) var size = CGSize(width: 1440, height: 848)
    public private(set) var activity: CGPoint?

    @ObservationIgnored public var hasControl = false {
        didSet { if oldValue, !hasControl { outgoing?.yield(StreamInput.releaseAll.text) } }
    }

    @ObservationIgnored private let request: URLRequest
    @ObservationIgnored private let transport: any Transport
    @ObservationIgnored private let clock: any Clock<Duration>
    @ObservationIgnored private var loop: Task<Void, Never>?
    @ObservationIgnored private var outgoing: AsyncStream<String>.Continuation?
    @ObservationIgnored private var sinks: [UUID: (Picture) -> Void] = [:]
    @ObservationIgnored private var picture: Picture?
    @ObservationIgnored private var isHeard = false

    private static let silence = Duration.seconds(5)

    public convenience init(endpoint: Endpoint, path: String) {
        self.init(
            request: endpoint.request(path), transport: WebSocketTransport(),
            clock: ContinuousClock())
    }

    init(request: URLRequest, transport: any Transport, clock: any Clock<Duration>) {
        self.request = request
        self.transport = transport
        self.clock = clock
    }

    public func start() {
        guard loop == nil else { return }
        loop = Task { await run() }
    }

    public func stop() {
        loop?.cancel()
        loop = nil
        outgoing = nil
        isLive = false
    }

    public func send(_ inputs: [StreamInput]) {
        guard hasControl else { return }
        for input in inputs { outgoing?.yield(input.text) }
    }

    public func attach(_ show: @escaping (Picture) -> Void) -> UUID {
        let id = UUID()
        sinks[id] = show
        picture.map(show)
        return id
    }

    public func detach(_ id: UUID) { sinks[id] = nil }

    private func run() async {
        var retry = Duration.milliseconds(250)
        while !Task.isCancelled {
            do {
                try await play()
            } catch TransportError.refused(404) {
                isGone = true
            } catch {}
            guard !Task.isCancelled else { return }
            retry = isLive ? .milliseconds(250) : min(retry * 2, .seconds(5))
            isLive = false
            outgoing = nil
            try? await clock.sleep(for: retry)
        }
    }

    private func play() async throws -> Never {
        let connection = try await within(Self.silence, on: clock) { [transport, request] in
            try await transport.connect(request)
        }
        defer { connection.close() }
        try Task.checkCancellation()
        isGone = false
        let decoder = VideoDecoder()
        let (messages, outgoing) = AsyncStream<String>.makeStream()
        self.outgoing = outgoing
        outgoing.yield("v,1")
        async let _ = send(messages, over: connection)
        async let _ = watch(connection)
        while true {
            let message = try await connection.receive()
            isHeard = true
            try Task.checkCancellation()
            guard let packet = VideoPacket(message) else {
                try answer(Notice(message))
                continue
            }
            outgoing.yield("a,\(packet.frame)")
            do {
                if let picture = try await decoder.decode(packet.data) { show(picture) }
            } catch is DecodeError {
                outgoing.yield("kf")
            }
        }
    }

    private func watch(_ connection: any Connection) async throws {
        repeat {
            isHeard = false
            try await clock.sleep(for: Self.silence)
        } while isHeard
        connection.close()
    }

    private func send(_ messages: AsyncStream<String>, over connection: any Connection) async throws
    {
        defer { connection.close() }
        for await message in messages { try await connection.send(message) }
    }

    private func answer(_ notice: Notice) throws {
        switch notice {
        case .size(let width, let height): size = CGSize(width: width, height: height)
        case .ping(let sent): outgoing?.yield("po,\(sent)")
        case .close: throw TransportError.silent
        case .other: break
        }
    }

    private func show(_ picture: Picture) {
        self.picture = picture
        isLive = true
        if let change = picture.change {
            activity = CGPoint(x: change.x * size.width, y: change.y * size.height)
        }
        for sink in sinks.values { sink(picture) }
    }
}
