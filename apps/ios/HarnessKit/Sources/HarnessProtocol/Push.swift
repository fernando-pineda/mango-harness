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
        viewingAgent: String?,
        viewingBot: String? = nil,
        viewingBotGroup: String? = nil,
        viewingGroup: String? = nil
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
        case .bot(let botID):
            return viewingBot != botID
        case .botGroup(let groupID):
            return viewingBotGroup != groupID
        case .group(let groupID):
            return viewingGroup != groupID && viewingBotGroup != groupID
        }
    }

    public enum Target: Equatable, Sendable {
        case agent(String)
        case bot(String)
        case botGroup(String)
        case group(String)
        case chat

        public init?(notification: [AnyHashable: Any]) {
            guard let open = notification["open"] as? [String: Any] else { return nil }
            if let botGroup = open["bot_group"] as? String {
                guard !botGroup.isEmpty else { return nil }
                self = .botGroup(botGroup)
            } else if let group = open["group"] as? String {
                guard !group.isEmpty else { return nil }
                self = .group(group)
            } else if let bot = open["bot"] as? String {
                guard !bot.isEmpty else { return nil }
                self = .bot(bot)
            } else if let agent = open["agent"] as? String {
                guard !agent.isEmpty else { return nil }
                self = .agent(agent)
            } else {
                self = .chat
            }
        }
    }

    public struct BotSender: Decodable, Equatable, Sendable {
        public let id: String?
        public let name: String?
        public let avatar: Settings.Avatar
        public let group: String?
        public let groupName: String?

        public init(
            id: String? = nil,
            name: String? = nil,
            avatar: Settings.Avatar,
            group: String? = nil,
            groupName: String? = nil
        ) {
            self.id = id
            self.name = name
            self.avatar = avatar
            self.group = group
            self.groupName = groupName
        }

        private enum Key: CodingKey {
            case id, name, avatar, shape, color, expression, group, groupName
        }

        public init(from decoder: any Decoder) throws {
            let container = try decoder.container(keyedBy: Key.self)
            id = try container.decodeIfPresent(String.self, forKey: .id)
            name = try container.decodeIfPresent(String.self, forKey: .name)
            group = try container.decodeIfPresent(String.self, forKey: .group)
            groupName = try container.decodeIfPresent(String.self, forKey: .groupName)
            if let nested = try container.decodeIfPresent(Settings.Avatar.self, forKey: .avatar) {
                avatar = Settings.Avatar(
                    expression: nested.expression.isEmpty ? "neutral" : nested.expression,
                    shape: nested.shape.isEmpty ? "flower" : nested.shape,
                    color: nested.color.isEmpty ? "#b494f0" : nested.color)
            } else {
                let shape = try container.decodeIfPresent(String.self, forKey: .shape)
                let color = try container.decodeIfPresent(String.self, forKey: .color)
                let expression = try container.decodeIfPresent(String.self, forKey: .expression)
                if shape == nil && color == nil && expression == nil {
                    throw DecodingError.keyNotFound(
                        Key.shape,
                        .init(
                            codingPath: decoder.codingPath,
                            debugDescription: "bot sender requires avatar fields"))
                }
                avatar = Settings.Avatar(
                    expression: (expression?.isEmpty == false ? expression : nil) ?? "neutral",
                    shape: (shape?.isEmpty == false ? shape : nil) ?? "flower",
                    color: (color?.isEmpty == false ? color : nil) ?? "#b494f0")
            }
        }
    }

    public enum Sender: Decodable, Equatable, Sendable {
        case agent(shape: String, avatar: Settings.Avatar? = nil)
        case chief(Settings.Avatar)
        case bot(BotSender)

        private enum Key: CodingKey {
            case agent, avatar, chief, bot
        }

        public init(from decoder: any Decoder) throws {
            let container = try decoder.container(keyedBy: Key.self)
            if let bot = try container.decodeIfPresent(BotSender.self, forKey: .bot) {
                self = .bot(bot)
            } else if let shape = try container.decodeIfPresent(String.self, forKey: .agent) {
                let avatar = try container.decodeIfPresent(Settings.Avatar.self, forKey: .avatar)
                self = .agent(shape: shape, avatar: avatar)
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

        public var personIdentifier: String {
            switch self {
            case .chief(let avatar):
                "chief:\(avatar.shape):\(avatar.color):\(avatar.expression)"
            case .agent(let shape, let avatar):
                if let avatar {
                    "agent:\(shape):\(avatar.shape):\(avatar.color):\(avatar.expression)"
                } else {
                    "agent:\(shape)"
                }
            case .bot(let bot):
                if let id = bot.id, !id.isEmpty {
                    "bot:\(id):\(bot.avatar.shape):\(bot.avatar.color):\(bot.avatar.expression)"
                } else {
                    "bot:\(bot.avatar.shape):\(bot.avatar.color):\(bot.avatar.expression)"
                }
            }
        }
    }
}
