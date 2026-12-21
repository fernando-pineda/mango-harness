import Foundation
import HarnessProtocol
import Observation
import Synchronization

@testable import HarnessSync

final class ManualClock: Clock {
    struct Instant: InstantProtocol {
        var offset: Duration = .zero

        func advanced(by duration: Duration) -> Instant { Instant(offset: offset + duration) }
        func duration(to other: Instant) -> Duration { other.offset - offset }
        static func < (a: Instant, b: Instant) -> Bool { a.offset < b.offset }
    }

    private struct Sleeper {
        let deadline: Instant
        let wake: CheckedContinuation<Void, any Error>
    }

    private struct State {
        var now = Instant()
        var nextID = 0
        var sleepers: [Int: Sleeper] = [:]
    }

    private let state = Mutex(State())
    let minimumResolution = Duration.zero

    var now: Instant { state.withLock { $0.now } }

    func sleep(until deadline: Instant, tolerance: Duration?) async throws {
        let id = state.withLock { state in
            state.nextID += 1
            return state.nextID
        }
        try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { wake in
                let cancelled = state.withLock { state in
                    guard !Task.isCancelled else { return true }
                    state.sleepers[id] = Sleeper(deadline: deadline, wake: wake)
                    return false
                }
                if cancelled { wake.resume(throwing: CancellationError()) }
            }
        } onCancel: {
            state.withLock { $0.sleepers.removeValue(forKey: id) }?.wake
                .resume(throwing: CancellationError())
        }
    }

    func isSleeping(for duration: Duration) -> Bool {
        state.withLock { state in
            state.sleepers.values.contains { $0.deadline == state.now.advanced(by: duration) }
        }
    }

    func untilSleeping(for duration: Duration) async {
        while !isSleeping(for: duration) { await Task.yield() }
    }

    func advance(by duration: Duration) async {
        await untilSleeping(for: duration)
        let due = state.withLock { state in
            state.now = state.now.advanced(by: duration)
            let due = state.sleepers.filter { $0.value.deadline <= state.now }
            for id in due.keys { state.sleepers.removeValue(forKey: id) }
            return due.values.map(\.wake)
        }
        for wake in due { wake.resume() }
    }
}

final class FakeLink: Connection {
    private let incoming: AsyncThrowingStream<Data, any Error>
    private let feed: AsyncThrowingStream<Data, any Error>.Continuation
    private let sent: AsyncStream<Data>
    private let record: AsyncStream<Data>.Continuation
    private let mute = Mutex(false)

    init() {
        (incoming, feed) = AsyncThrowingStream.makeStream()
        (sent, record) = AsyncStream.makeStream()
    }

    func send(_ text: String) async throws { record.yield(Data(text.utf8)) }

    func receive() async throws -> Data {
        for try await data in incoming { return data }
        throw URLError(.networkConnectionLost)
    }

    func ping() async throws {
        if mute.withLock({ $0 }) { try await Task.sleep(for: .seconds(3600)) }
    }

    func close() { drop() }

    func goSilent() { mute.withLock { $0 = true } }

    func drop() {
        feed.finish()
        record.finish()
    }

    func say(_ json: String) { feed.yield(Data(json.utf8)) }

    func welcome() { say(#"{"type":"welcome","protocol":1,"build":"0.1.0"}"#) }

    func snapshot(_ seq: Int, busy: Bool = false) {
        say(#"{"type":"snapshot","seq":\#(seq),"state":{"chat":{"chief_busy":\#(busy)}}}"#)
    }

    func busy(_ seq: Int, _ busy: Bool = true) {
        say(
            #"{"type":"event","seq":\#(seq),"event":{"domain":"chat","event":{"type":"chief_busy","data":\#(busy)}}}"#
        )
    }

    func reply(_ id: Int, error: String? = nil) {
        let error = error.map { "\"\($0)\"" } ?? "null"
        say(#"{"type":"reply","id":\#(id),"error":\#(error)}"#)
    }

    func next(_ type: String) async -> Sent? {
        for await data in sent {
            let message = try? Wire.decoder().decode(Sent.self, from: data)
            if message?.type == type { return message }
        }
        return nil
    }

    func hello() async -> Sent? { await next("hello") }

    func command() async -> Sent? { await next("command") }
}

struct Sent: Decodable, Equatable {
    struct Wrapper: Decodable, Equatable {
        struct Inner: Decodable, Equatable {
            struct Fields: Decodable, Equatable {
                var text: String?
                var dataB64: String?
                var gate: String?
            }
            let type: String
            var data: Fields?
        }
        let domain: String
        let command: Inner
    }

    let type: String
    var id: Int?
    var clientId: String?
    var lastSeq: Int?
    var command: Wrapper?
    var active: Bool?

    var summary: String {
        "\(id ?? 0) \(command?.command.type ?? type) \(command?.command.data?.text ?? "")"
    }
}

final class FakeDaemon: Transport {
    private let links: AsyncStream<FakeLink>
    private let open: AsyncStream<FakeLink>.Continuation
    private let refusal = Mutex<TransportError?>(nil)

    init() { (links, open) = AsyncStream.makeStream() }

    func refuse(_ error: TransportError) { refusal.withLock { $0 = error } }

    func connect(_ request: URLRequest) async throws -> any Connection {
        if let error = refusal.withLock({ $0 }) { throw error }
        let link = FakeLink()
        open.yield(link)
        return link
    }

    func accept() async -> FakeLink {
        for await link in links { return link }
        fatalError("the daemon stopped")
    }
}

@MainActor
func until(_ condition: @escaping @MainActor @Sendable () -> Bool) async {
    for await met in Observations({ condition() }) where met { return }
}
