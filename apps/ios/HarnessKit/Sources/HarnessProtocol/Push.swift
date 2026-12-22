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

    public enum Target: Equatable, Sendable {
        case agent(String)
        case chat

        public init?(notification: [AnyHashable: Any]) {
            guard let open = notification["open"] as? [String: Any] else { return nil }
            self = (open["agent"] as? String).map(Self.agent) ?? .chat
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
