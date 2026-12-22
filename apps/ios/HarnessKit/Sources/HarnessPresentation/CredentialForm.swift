import Foundation
import HarnessProtocol

public struct CredentialForm: Equatable, Sendable {
    public typealias Credential = Connectors.Credential

    public private(set) var asked: [Credential]
    private var stored: [Credential] = []
    public var usesToken = false
    private var values: [Credential: String] = [:]

    public init(asking: [Credential] = []) { asked = asking }

    public var offersToken: Bool {
        !asked.contains(.token) && asked.contains(.clientId) && asked.contains(.clientSecret)
    }

    public var fields: [Credential] {
        guard offersToken, usesToken else { return asked }
        return [.token] + asked.filter { !Self.isClient($0) }
    }

    public var isComplete: Bool {
        fields.allSatisfy { mayStayEmpty($0) || !trimmed($0).isEmpty }
    }

    public subscript(credential: Credential) -> String {
        get { values[credential] ?? "" }
        set { values[credential] = newValue }
    }

    public mutating func ask(for credential: Credential) {
        if !asked.contains(credential) { asked.append(credential) }
    }

    public mutating func follow(_ server: Connectors.Server) {
        guard !server.missing.isEmpty else { return }
        if server.missing != asked { self = CredentialForm(asking: server.missing) }
        stored = server.credentials
    }

    public func credentials() -> Connectors.Credentials? {
        var credentials = Connectors.Credentials()
        var isEmpty = true
        for field in fields {
            let value = trimmed(field)
            guard !value.isEmpty || stored.contains(field) else { continue }
            isEmpty = false
            switch field {
            case .clientId: credentials.clientId = value
            case .clientSecret: credentials.clientSecret = value
            case .token: credentials.token = value
            case .header(let name):
                credentials.headers = (credentials.headers ?? [:]).merging([name: value]) { $1 }
            case .variable(let name):
                credentials.variables = (credentials.variables ?? [:]).merging([name: value]) { $1 }
            case .scopes:
                credentials.scopes = value.split { $0.isWhitespace || $0 == "," }.map(String.init)
            }
        }
        return isEmpty ? nil : credentials
    }

    private func mayStayEmpty(_ credential: Credential) -> Bool {
        credential == .clientSecret || stored.contains(credential)
    }

    private func trimmed(_ credential: Credential) -> String {
        self[credential].trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private static func isClient(_ credential: Credential) -> Bool {
        credential == .clientId || credential == .clientSecret
    }
}

extension Connectors.Credential {
    public var isSecret: Bool { self != .clientId && self != .scopes }
}

extension Connectors.Server {
    public var refused: [Connectors.Credential] { missing.filter(credentials.contains) }

    public var needsCredentials: Bool {
        !connected && (!refused.isEmpty || missing.contains { $0 != .clientSecret })
    }

    public var isWaitingForCredentials: Bool { !connected && authorizationUrl == nil }
}
