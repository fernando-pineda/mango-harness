import Foundation
import Network
import Testing

@testable import HarnessSync

@Suite(.timeLimit(.minutes(1)))
struct WebSocketTransportTests {
    @Test func carriesTheTokenAndMessagesOfSeveralMegabytes() async throws {
        let options = NWProtocolWebSocket.Options()
        options.maximumMessageSize = 32 << 20
        options.setClientRequestHandler(.global()) { _, headers in
            let allowed = headers.contains {
                $0.name == "Authorization" && $0.value == "Bearer secret"
            }
            return NWProtocolWebSocket.Response(
                status: allowed ? .accept : .reject, subprotocol: nil)
        }
        let parameters = NWParameters.tcp
        parameters.defaultProtocolStack.applicationProtocols.insert(options, at: 0)
        let big = Data(repeating: UInt8(ascii: "a"), count: 5 << 20)
        let (listener, url) = try await listen(parameters) { connection in
            connection.receiveMessage { data, _, _, _ in
                let text = NWConnection.ContentContext(
                    identifier: "text", metadata: [NWProtocolWebSocket.Metadata(opcode: .text)])
                connection.send(content: data, contentContext: text, completion: .idempotent)
                connection.send(content: big, contentContext: text, completion: .idempotent)
            }
        }
        defer { listener.cancel() }
        let endpoint = Endpoint(url: url, token: "secret")
        let connection = try await WebSocketTransport().connect(endpoint.request("/v1/ws"))
        try await connection.send("hola")
        #expect(try await connection.receive() == Data("hola".utf8))
        #expect(try await connection.receive() == big)
        connection.close()
    }

    @Test func aPeerThatNeverAnswersDoesNotHoldThePingOrTheReceive() async throws {
        let parameters = NWParameters.tcp
        parameters.defaultProtocolStack.applicationProtocols
            .insert(NWProtocolWebSocket.Options(), at: 0)
        let (listener, url) = try await listen(parameters) { _ in }
        defer { listener.cancel() }
        let endpoint = Endpoint(url: url, token: "secret")
        let connection = try await WebSocketTransport().connect(endpoint.request("/v1/ws"))
        let receive = Task { try await connection.receive() }
        let ping = Task { try await connection.ping() }
        ping.cancel()
        await #expect(throws: (any Error).self) { try await ping.value }
        await #expect(throws: (any Error).self) { try await receive.value }
    }

    @Test func reportsARefusedToken() async throws {
        let (listener, url) = try await answer("401 Unauthorized")
        defer { listener.cancel() }
        let endpoint = Endpoint(url: url, token: "wrong")
        await #expect(throws: TransportError.unauthorized) {
            _ = try await WebSocketTransport().connect(endpoint.request("/v1/ws"))
        }
    }
}
