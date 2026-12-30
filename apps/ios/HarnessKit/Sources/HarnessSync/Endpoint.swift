import Foundation
import HarnessProtocol

public struct Endpoint: Codable, Equatable, Sendable {
    public let url: URL
    public let token: String
    public let deviceID: String?

    public init(url: URL, token: String, deviceID: String? = nil) {
        self.url = url
        self.token = token
        self.deviceID = deviceID
    }

    public func request(_ path: String) -> URLRequest {
        let base = url.absoluteString.trimmingSuffix("/")
        var request = URLRequest(url: URL(string: base + path) ?? url)
        request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        return request
    }

    public func canNotify(session: URLSession = .shared) async throws -> Bool {
        let (_, response) = try await session.data(for: request("/v1/push"))
        return (response as? HTTPURLResponse)?.statusCode == 204
    }
}

public struct PairingLink: Equatable, Sendable {
    public let daemon: URL
    public let code: String

    public init?(_ text: String) {
        guard
            let link = URLComponents(string: text.trimmingCharacters(in: .whitespacesAndNewlines)),
            link.scheme?.lowercased() == "mangoharness", link.host?.lowercased() == "connect",
            let daemon = link.value(of: "url").flatMap(URL.init(string:)),
            daemon.scheme.map({ ["http", "https"].contains($0.lowercased()) }) == true,
            daemon.host() != nil,
            let code = link.value(of: "code"), !code.isEmpty
        else { return nil }
        self.daemon = daemon
        self.code = code
    }
}

public enum PairingError: Error, Equatable {
    case refused
    case unreachable
}

extension PairingLink {
    private struct Request: Encodable {
        let code: String
        let name: String
    }

    private struct Response: Decodable {
        let token: String
        let deviceId: String
    }

    public func redeem(as name: String, session: URLSession = .shared) async throws -> Endpoint {
        var request = URLRequest(url: daemon.appending(path: "v1/pair"))
        request.httpMethod = "POST"
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = try JSONEncoder().encode(Request(code: code, name: name))
        guard let (data, response) = try? await session.data(for: request) else {
            throw PairingError.unreachable
        }
        guard (response as? HTTPURLResponse)?.statusCode == 200 else { throw PairingError.refused }
        let answer = try Wire.decoder().decode(Response.self, from: data)
        return Endpoint(url: daemon, token: answer.token, deviceID: answer.deviceId)
    }
}

extension String {
    fileprivate func trimmingSuffix(_ suffix: String) -> String {
        hasSuffix(suffix) ? String(dropLast(suffix.count)) : self
    }
}

extension URLComponents {
    fileprivate func value(of name: String) -> String? {
        queryItems?.first { $0.name == name }?.value
    }
}
