import Foundation

public enum Push {
    public enum Environment: String, Encodable, Sendable {
        case sandbox, production

        public init?(profile: Data) {
            guard let start = profile.range(of: Data("<?xml".utf8))?.lowerBound,
                let end = profile[start...].range(of: Data("</plist>".utf8))?.upperBound,
                let plist = try? PropertyListSerialization.propertyList(
                    from: profile[start..<end], format: nil) as? [String: Any],
                let entitlements = plist["Entitlements"] as? [String: Any],
                let name = entitlements["aps-environment"] as? String
            else { return nil }
            self = name == "production" ? .production : .sandbox
        }
    }

    public enum Command: Encodable, Sendable {
        case register(device: String, token: String, environment: Environment)
        case unregister(device: String)

        public func encode(to encoder: any Encoder) throws {
            try wire.encode(to: encoder)
        }

        private var wire: TaggedCommand {
            switch self {
            case .register(let device, let token, let environment):
                TaggedCommand(
                    "register", ["device": device, "token": token, "environment": environment])
            case .unregister(let device): TaggedCommand("unregister", ["device": device])
            }
        }
    }

    public struct GateRef: Equatable, Hashable, Sendable {
        public let agent: String
        public let gate: String?

        public init(agent: String, gate: String? = nil) {
            self.agent = agent
            self.gate = gate
        }

        public init?(notification: [AnyHashable: Any]) {
            guard let open = notification["open"] as? [String: Any],
                let agent = open["agent"] as? String, !agent.isEmpty
            else { return nil }
            let rawGate = open["gate"] as? String
            self.agent = agent
            self.gate = rawGate.flatMap { $0.isEmpty ? nil : $0 }
        }
    }

    public static func isGateOpen(_ ref: GateRef, in agents: Agents.State) -> Bool {
        guard let agent = agents.agents.first(where: { $0.id == ref.agent }) else { return false }
        guard agent.status == .gate else { return false }
        if let expected = ref.gate {
            return agent.gateID == expected
        }
        return true
    }

    public static func shouldPresent(
        target: Target,
        gateRef: GateRef?,
        in agents: Agents.State,
        hasState: Bool,
        viewingAgent: String?
    ) -> Bool {
        switch target {
        case .chat:
            return false
        case .agent(let agentID):
            if viewingAgent == agentID {
                return false
            }
            if hasState, let gateRef, !isGateOpen(gateRef, in: agents) {
                return false
            }
            return true
        }
    }

    public enum Target: Equatable, Sendable {
        case agent(String)
        case chat

        public init?(notification: [AnyHashable: Any]) {
            guard let open = notification["open"] as? [String: Any] else { return nil }
            if let agent = open["agent"] as? String {
                guard !agent.isEmpty else { return nil }
                self = .agent(agent)
            } else {
                self = .chat
            }
        }
    }

    public enum Sender: Decodable, Equatable, Sendable {
        case agent(shape: String)
        case chief(Settings.Avatar)

        private enum Key: CodingKey {
            case agent, chief
        }

        public init(from decoder: any Decoder) throws {
            let container = try decoder.container(keyedBy: Key.self)
            if let shape = try container.decodeIfPresent(String.self, forKey: .agent) {
                self = .agent(shape: shape)
            } else {
                self = .chief(try container.decode(Settings.Avatar.self, forKey: .chief))
            }
        }

        public init?(notification: [AnyHashable: Any]) {
            guard let sender = notification["sender"] as? [String: Any],
                let data = try? JSONSerialization.data(withJSONObject: sender),
                let decoded = try? Wire.decoder().decode(Self.self, from: data)
            else { return nil }
            self = decoded
        }
    }
}
