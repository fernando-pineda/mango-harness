public enum Browser {
    public enum Controller: String, Model {
        case agent, owner
    }

    public struct Session: Model, Identifiable {
        public var agent: String
        @Default public var url: String
        @Default public var title: String
        @Default public var width: Int
        @Default public var height: Int
        public var controller: Controller
        @Default public var streamPath: String

        public var id: String { agent }
    }

    public enum Navigation: String, Model {
        case back, forward, reload
    }

    public struct State: Model, DefaultValue {
        @Default public var sessions: [Session]
        public var mcp: String?

        public static let defaultValue = State()

        public func session(of agent: String) -> Session? {
            sessions.first { $0.agent == agent }
        }
    }

    public enum Command: Encodable, Sendable {
        case takeControl(agent: String)
        case releaseControl(agent: String)
        case navigate(agent: String, action: Navigation)
        case close(agent: String)

        public func encode(to encoder: any Encoder) throws {
            try wire.encode(to: encoder)
        }

        private var wire: TaggedCommand {
            switch self {
            case .takeControl(let agent): TaggedCommand("take_control", ["agent": agent])
            case .releaseControl(let agent): TaggedCommand("release_control", ["agent": agent])
            case .navigate(let agent, let action):
                TaggedCommand("navigate", ["agent": agent, "action": action])
            case .close(let agent): TaggedCommand("close", ["agent": agent])
            }
        }
    }

    public enum Event: Decodable, Sendable {
        case sessionUpserted(Session)
        case sessionClosed(agent: String)
        case mcpPublished(path: String?)

        public init(from decoder: any Decoder) throws {
            let tagged = try Tagged(from: decoder)
            switch tagged.type {
            case "session_upserted": self = .sessionUpserted(try tagged.data())
            case "session_closed": self = .sessionClosed(agent: try tagged.field("agent"))
            case "mcp_published": self = .mcpPublished(path: try tagged.field("path"))
            default: throw UnknownVariant(name: tagged.type)
            }
        }
    }
}

extension Browser.State {
    public mutating func apply(_ event: Browser.Event) {
        switch event {
        case .sessionUpserted(let session): sessions.upsert(session)
        case .sessionClosed(let agent): sessions.remove(agent)
        case .mcpPublished(let path): mcp = path
        }
    }
}
