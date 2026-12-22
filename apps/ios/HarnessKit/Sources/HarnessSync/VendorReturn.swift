import Foundation
import Network

public struct VendorReturn: Equatable, Sendable {
    let redirect: URLComponents
    let port: UInt16
    let state: String

    public init?(authorization: URL) {
        guard
            let page = URLComponents(url: authorization, resolvingAgainstBaseURL: false),
            let redirect = page.only("redirect_uri").flatMap(URLComponents.init(string:)),
            redirect.scheme == "http", let host = redirect.host,
            ["localhost", "127.0.0.1", "[::1]"].contains(host),
            let port = UInt16(exactly: redirect.port ?? 80), let state = page.only("state")
        else { return nil }
        (self.redirect, self.port, self.state) = (redirect, port, state)
    }

    func callback(_ request: Data) -> String? {
        let line = String(decoding: request, as: UTF8.self).prefix { !$0.isNewline }
        let words = line.split(separator: " ")
        guard words.count == 3, words[0] == "GET",
            let target = URLComponents(string: String(words[1])),
            target.path == redirect.path, target.only("state") == state
        else { return nil }
        var callback = redirect
        callback.percentEncodedQuery = target.percentEncodedQuery
        return callback.string
    }

    public func wait() async throws -> String {
        guard let port = NWEndpoint.Port(rawValue: port) else { throw CancellationError() }
        let parameters = NWParameters.tcp
        parameters.requiredInterfaceType = .loopback
        parameters.allowLocalEndpointReuse = true
        let listener = try NWListener(using: parameters, on: port)
        let (callbacks, report) = AsyncThrowingStream<String, any Error>.makeStream()
        listener.stateUpdateHandler = { state in
            if case .failed(let error) = state { report.finish(throwing: error) }
        }
        listener.newConnectionHandler = { connection in
            connection.start(queue: .global())
            connection.receive(minimumIncompleteLength: 1, maximumLength: 1 << 16) {
                data, _, _, _ in
                let callback = callback(data ?? Data())
                connection.send(
                    content: Self.answer(callback == nil ? "404 Not Found" : "200 OK"),
                    completion: .contentProcessed { _ in
                        connection.cancel()
                        if let callback { report.yield(callback) }
                    })
            }
        }
        listener.start(queue: .global())
        defer { listener.cancel() }
        for try await callback in callbacks { return callback }
        throw CancellationError()
    }

    private static func answer(_ status: String) -> Data {
        Data("HTTP/1.1 \(status)\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".utf8)
    }
}

extension URLComponents {
    fileprivate func only(_ name: String) -> String? {
        let values = (queryItems ?? []).filter { $0.name == name }
        return values.count == 1 ? values[0].value : nil
    }
}
