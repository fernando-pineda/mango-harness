import Foundation
import Network

func listen(
    _ parameters: NWParameters, _ serve: @escaping @Sendable (NWConnection) -> Void
) async throws -> (NWListener, URL) {
    let listener = try NWListener(using: parameters, on: .any)
    listener.newConnectionHandler = { connection in
        connection.start(queue: .global())
        serve(connection)
    }
    let port = await withCheckedContinuation { ready in
        listener.stateUpdateHandler = { state in
            if case .ready = state, let port = listener.port { ready.resume(returning: port) }
        }
        listener.start(queue: .global())
    }
    return (listener, URL(string: "http://127.0.0.1:\(port.rawValue)")!)
}

func answer(
    _ status: String, _ body: String = "",
    _ seen: @escaping @Sendable (String) -> Void = { _ in }
) async throws -> (NWListener, URL) {
    try await listen(.tcp) { connection in
        connection.receive(minimumIncompleteLength: 1, maximumLength: 1 << 16) { data, _, _, _ in
            seen(String(decoding: data ?? Data(), as: UTF8.self))
            let head = "HTTP/1.1 \(status)\r\nContent-Length: \(body.utf8.count)\r\n\r\n"
            connection.send(content: Data((head + body).utf8), completion: .idempotent)
        }
    }
}
