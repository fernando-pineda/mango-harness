public enum Settings {
    public enum Theme: String, Model, DefaultValue, CaseIterable {
        case dark, light, system

        public static let defaultValue = dark
    }

    public struct General: Model, DefaultValue {
        @Default public var theme: Theme
        @Default public var autoUpdate: Bool
        @Default public var unifiedSync: Bool
        @Default public var language: String

        public static let defaultValue = General()
    }

    public struct Avatar: Model, DefaultValue {
        @Default public var expression: String
        @Default public var shape: String
        @Default public var color: String

        public static let defaultValue = Avatar()
    }

    public struct SelfLearning: Model, DefaultValue {
        @Default public var enabled: Bool
        @Default public var provider: String
        @Default public var model: String

        public static let defaultValue = SelfLearning()
    }

    public struct Chief: Model, DefaultValue {
        @Default public var name: String
        @Default public var avatar: Avatar
        @Default public var provider: String
        @Default public var effort: String
        @Default public var instructions: String
        @Default public var selfLearning: SelfLearning

        public static let defaultValue = Chief()
    }

    public struct AgentProfile: Model, Identifiable {
        public var id: String
        @Default public var name: String
        @Default public var avatar: Avatar
        @Default public var provider: String
        @Default public var model: String
        @Default public var effort: String
        @Default public var instructions: String
        public var defaultProject: String?
    }

    public struct Project: Model, Identifiable {
        public var id: String
        @Default public var name: String
        @Default public var path: String
        @Default public var instructions: String

        public init(id: String, name: String, path: String, instructions: String) {
            self.id = id
            self.name = name
            self.path = path
            self.instructions = instructions
        }
    }

    public struct Rules: Model, DefaultValue {
        @Default public var text: String
        @Default public var skillPath: String
        @Default public var skillEnabled: Bool
        @Default public var autoCompact: Bool
        @Default public var compactThresholdPct: Int

        public static let defaultValue = Rules()
    }

    public struct ProviderConfig: Model, Identifiable {
        public var id: String
        @Default public var enabled: Bool
        @Default public var command: String
        @Default public var defaultModel: String
        @Default public var defaultEffort: String
    }

    public struct BrowserSettings: Model, DefaultValue {
        @Default public var sharedProfile: Bool
        @Default public var homeUrl: String

        public static let defaultValue = BrowserSettings()
    }

    public struct Shortcut: Model {
        @Default public var action: String
        @Default public var keys: String
    }

    public struct Device: Model, Identifiable {
        public var id: String
        @Default public var name: String
        @Default public var pairedAt: Int
    }

    public struct State: Model, DefaultValue {
        @Default public var general: General
        @Default public var chief: Chief
        @Default public var agents: [AgentProfile]
        @Default public var projects: [Project]
        @Default public var rules: Rules
        @Default public var providers: [ProviderConfig]
        @Default public var browser: BrowserSettings
        @Default public var shortcuts: [Shortcut]
        @Default public var devices: [Device]

        public static let defaultValue = State()
    }

    public enum Command: Encodable, Sendable {
        case setGeneral(General)
        case setChief(Chief)
        case upsertProject(Project)
        case removeProject(id: String)
        case setRules(Rules)
        case revokeDevice(id: String)

        public func encode(to encoder: any Encoder) throws {
            try wire.encode(to: encoder)
        }

        private var wire: TaggedCommand {
            switch self {
            case .setGeneral(let general): TaggedCommand("set_general", value: general)
            case .setChief(let chief): TaggedCommand("set_chief", value: chief)
            case .upsertProject(let project): TaggedCommand("upsert_project", value: project)
            case .removeProject(let id): TaggedCommand("remove_project", ["id": id])
            case .setRules(let rules): TaggedCommand("set_rules", value: rules)
            case .revokeDevice(let id): TaggedCommand("revoke_device", ["id": id])
            }
        }
    }

    public enum Event: Decodable, Sendable {
        case general(General)
        case chief(Chief)
        case agentUpserted(AgentProfile)
        case agentRemoved(id: String)
        case projectUpserted(Project)
        case projectRemoved(id: String)
        case rules(Rules)
        case provider(ProviderConfig)
        case browser(BrowserSettings)
        case devicePaired(Device)
        case deviceRevoked(id: String)

        public init(from decoder: any Decoder) throws {
            let tagged = try Tagged(from: decoder)
            switch tagged.type {
            case "general": self = .general(try tagged.data())
            case "chief": self = .chief(try tagged.data())
            case "agent_upserted": self = .agentUpserted(try tagged.data())
            case "agent_removed": self = .agentRemoved(id: try tagged.field("id"))
            case "project_upserted": self = .projectUpserted(try tagged.data())
            case "project_removed": self = .projectRemoved(id: try tagged.field("id"))
            case "rules": self = .rules(try tagged.data())
            case "provider": self = .provider(try tagged.data())
            case "browser": self = .browser(try tagged.data())
            case "device_paired": self = .devicePaired(try tagged.data())
            case "device_revoked": self = .deviceRevoked(id: try tagged.field("id"))
            default: throw UnknownVariant(name: tagged.type)
            }
        }
    }
}

extension Settings.State {
    public mutating func apply(_ event: Settings.Event) {
        switch event {
        case .general(let general): self.general = general
        case .chief(let chief): self.chief = chief
        case .agentUpserted(let agent): agents.upsert(agent)
        case .agentRemoved(let id): agents.remove(id)
        case .projectUpserted(let project): projects.upsert(project)
        case .projectRemoved(let id): projects.remove(id)
        case .rules(let rules): self.rules = rules
        case .provider(let provider): providers.upsert(provider)
        case .browser(let browser): self.browser = browser
        case .devicePaired(let device): devices.upsert(device)
        case .deviceRevoked(let id): devices.remove(id)
        }
    }
}
