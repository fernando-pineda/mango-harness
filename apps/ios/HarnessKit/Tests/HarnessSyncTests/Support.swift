import Foundation
import HarnessProtocol
import HarnessTesting
import Observation
import Synchronization

@testable import HarnessSync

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

    func agent(_ seq: Int, _ id: String, status: String = "gate", gate: String? = nil) {
        let inspector = gate.map { #"{"kind":"gate","id":"\#($0)"}"# } ?? "null"
        say(
            #"{"type":"event","seq":\#(seq),"event":{"domain":"agents","event":{"type":"agent_upserted","data":{"id":"\#(id)","status":"\#(status)","inspector":\#(inspector)}}}}"#
        )
    }

    func removeAgent(_ seq: Int, _ id: String) {
        say(
            #"{"type":"event","seq":\#(seq),"event":{"domain":"agents","event":{"type":"agent_removed","data":{"id":"\#(id)"}}}}"#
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
                var note: String?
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
