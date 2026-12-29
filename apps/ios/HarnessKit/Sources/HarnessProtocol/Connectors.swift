public enum Connectors {
    public enum Transport: String, Model {
        case remote, stdio
    }

    public struct Tool: Model, Identifiable {
        public var name: String
        @Default public var description: String
        @Default public var enabled: Bool
        @Default public var blocked: Bool

        public var id: String { name }
    }

    public enum Credential: Model, Hashable {
        case clientId, clientSecret, token, scopes
        case header(String)
        case variable(String)

        private enum Key: CodingKey {
            case type, name
        }

        private var tag: (type: String, name: String?) {
            switch self {
            case .clientId: ("client_id", nil)
            case .clientSecret: ("client_secret", nil)
            case .token: ("token", nil)
            case .scopes: ("scopes", nil)
            case .header(let name): ("header", name)
            case .variable(let name): ("variable", name)
            }
        }

        public init(from decoder: any Decoder) throws {
            let container = try decoder.container(keyedBy: Key.self)
            switch try container.decode(String.self, forKey: .type) {
            case "client_id": self = .clientId
            case "client_secret": self = .clientSecret
            case "token": self = .token
            case "scopes": self = .scopes
            case "header": self = .header(try container.decode(String.self, forKey: .name))
            case "variable": self = .variable(try container.decode(String.self, forKey: .name))
            case let type: throw UnknownVariant(name: type)
            }
        }

        public func encode(to encoder: any Encoder) throws {
            var container = encoder.container(keyedBy: Key.self)
            try container.encode(tag.type, forKey: .type)
            try container.encodeIfPresent(tag.name, forKey: .name)
        }
    }

    public struct Credentials: Encodable, Sendable {
        public var clientId: String?
        public var clientSecret: String?
        public var token: String?
        public var headers: [String: String]?
        public var variables: [String: String]?
        public var scopes: [String]?

        public init(
            clientId: String? = nil, clientSecret: String? = nil, token: String? = nil,
            headers: [String: String]? = nil, variables: [String: String]? = nil,
            scopes: [String]? = nil
        ) {
            (self.clientId, self.clientSecret, self.token) = (clientId, clientSecret, token)
            (self.headers, self.variables, self.scopes) = (headers, variables, scopes)
        }
    }

    public struct Server: Model, Identifiable {
        public var id: String
        @Default public var name: String
        @Default public var endpoint: String
        @Default public var added: Bool
        public var transport: Transport
        @Default public var connected: Bool
        @Default public var exposed: Bool
        @Default public var summary: String
        @Default public var tools: [Tool]
        public var authorizationUrl: String?
        @Default public var credentials: [Credential]
        @Default public var missing: [Credential]
    }

    public enum GatewayStatus: String, Model, DefaultValue {
        case starting, ready, down

        public static let defaultValue = starting
    }

    public enum WatcherSource: String, Model, DefaultValue {
        case webhook, github, sentry, slack

        public static let defaultValue = webhook
    }

    public enum WatcherStatus: String, Model, DefaultValue {
        case idle, debouncing, evaluating, dismissed, escalated, error

        public static let defaultValue = idle
    }

    public enum WatcherRouting: String, Model, DefaultValue {
        case notifyChiefIfActionable = "notify_chief_if_actionable"
        case alwaysNotifyChief = "always_notify_chief"
        case dispatchToProject = "dispatch_to_project"
        case notifyBot = "notify_bot"

        public static let defaultValue = notifyChiefIfActionable
    }

    public struct WatcherDecision: Model, Identifiable {
        @Default public var id: String
        @Default public var source: String
        @Default public var passed: Bool
        @Default public var summary: String
        @Default public var at: Int
    }

    public struct WatcherConfig: Encodable, Sendable {
        public var id: String
        public var name: String
        public var enabled: Bool
        public var source: WatcherSource
        public var connector: String
        public var filter: String
        public var events: [String]?
        public var channels: [String]?
        public var debounceSecs: UInt64
        public var pollSecs: UInt64?
        public var provider: String
        public var model: String
        public var effort: String
        public var routing: WatcherRouting
        public var botId: String?
        public var evaluatorAgent: String?
        public var summarize: Bool?
        public var updateActiveAgents: Bool?
        public var targetProject: String?
        public var instructions: String?
        public var secret: String?

        public init(
            id: String, name: String, enabled: Bool, source: WatcherSource = .webhook,
            connector: String = "", filter: String = "", events: [String]? = nil,
            channels: [String]? = nil, debounceSecs: UInt64 = 30,
            pollSecs: UInt64? = nil, provider: String = "", model: String = "",
            effort: String = "", routing: WatcherRouting = .notifyChiefIfActionable,
            botId: String? = nil, evaluatorAgent: String? = nil, summarize: Bool? = nil,
            updateActiveAgents: Bool? = nil,
            targetProject: String? = nil, instructions: String? = nil, secret: String? = nil
        ) {
            self.id = id
            self.name = name
            self.enabled = enabled
            self.source = source
            self.connector = connector
            self.filter = filter
            self.events = events
            self.channels = channels
            self.debounceSecs = debounceSecs
            self.pollSecs = pollSecs
            self.provider = provider
            self.model = model
            self.effort = effort
            self.routing = routing
            self.botId = botId
            self.evaluatorAgent = evaluatorAgent
            self.summarize = summarize
            self.updateActiveAgents = updateActiveAgents
            self.targetProject = targetProject
            self.instructions = instructions
            self.secret = secret
        }
    }

    @propertyWrapper
    public struct DefaultPollSecs: Model {
        public var wrappedValue: UInt64

        public init(wrappedValue: UInt64 = 30) {
            self.wrappedValue = wrappedValue
        }

        public init(from decoder: any Decoder) throws {
            wrappedValue = try UInt64(from: decoder)
        }

        public func encode(to encoder: any Encoder) throws {
            try wrappedValue.encode(to: encoder)
        }
    }

    public struct Watcher: Model, Identifiable {
        public var id: String
        @Default public var name: String
        @Default public var enabled: Bool
        @Default public var source: WatcherSource
        @Default public var connector: String
        @Default public var filter: String
        @Default public var events: [String]
        @Default public var channels: [String]
        @Default public var debounceSecs: UInt64
        @DefaultPollSecs public var pollSecs: UInt64
        @Default public var provider: String
        @Default public var model: String
        @Default public var effort: String
        @Default public var routing: WatcherRouting
        public var botId: String?
        public var evaluatorAgent: String?
        @DefaultTrue public var summarize: Bool
        @DefaultTrue public var updateActiveAgents: Bool
        public var targetProject: String?
        @Default public var instructions: String
        @Default public var hasSecret: Bool
        @Default public var status: WatcherStatus
        @Default public var groupedEvents: UInt64
        @Default public var passedCount: UInt64
        @Default public var filteredCount: UInt64
        @Default public var recentDecisions: [WatcherDecision]
        public var lastSummary: String?
        public var escalatedTo: String?
        public var routedAgent: String?
        public var lastEventAt: Int64?
        public var lastEvaluatedAt: Int64?
    }

    public struct State: Model, DefaultValue {
        @Default public var gatewayUrl: String
        @Default public var status: GatewayStatus
        @Default public var servers: [Server]
        @Default public var watchers: [Watcher]

        public static let defaultValue = State()
    }

    public enum Command: Encodable, Sendable {
        case connect(server: String, credentials: Credentials? = nil)
        case completeAuthorization(callbackUrl: String)
        case disconnect(server: String)
        case addServer(name: String?, target: String, credentials: Credentials? = nil)
        case setExposed(server: String, exposed: Bool)
        case setToolEnabled(server: String, tool: String, enabled: Bool)
        case upsertWatcher(WatcherConfig)
        case removeWatcher(id: String)
        case setWatcherEnabled(id: String, enabled: Bool)

        public func encode(to encoder: any Encoder) throws {
            try wire.encode(to: encoder)
        }

        private static func wire(
            _ type: String, _ fields: [String: any Encodable], _ credentials: Credentials?
        ) -> TaggedCommand {
            var fields = fields
            if let credentials { fields["credentials"] = credentials }
            return TaggedCommand(type, fields)
        }

        private var wire: TaggedCommand {
            switch self {
            case .connect(let server, let credentials):
                Self.wire("connect", ["server": server], credentials)
            case .completeAuthorization(let callbackUrl):
                TaggedCommand("complete_authorization", ["callbackUrl": callbackUrl])
            case .disconnect(let server): TaggedCommand("disconnect", ["server": server])
            case .addServer(let name, let target, let credentials):
                Self.wire("add_server", ["name": name, "target": target], credentials)
            case .setExposed(let server, let exposed):
                TaggedCommand("set_exposed", ["server": server, "exposed": exposed])
            case .setToolEnabled(let server, let tool, let enabled):
                TaggedCommand(
                    "set_tool_enabled", ["server": server, "tool": tool, "enabled": enabled])
            case .upsertWatcher(let config):
                TaggedCommand("upsert_watcher", value: config)
            case .removeWatcher(let id):
                TaggedCommand("remove_watcher", ["id": id])
            case .setWatcherEnabled(let id, let enabled):
                TaggedCommand("set_watcher_enabled", ["id": id, "enabled": enabled])
            }
        }
    }

    public enum Event: Decodable, Sendable {
        case gateway(url: String, status: GatewayStatus)
        case serverUpserted(Server)
        case serverRemoved(id: String)
        case watcherUpserted(Watcher)
        case watcherRemoved(id: String)

        public init(from decoder: any Decoder) throws {
            let tagged = try Tagged(from: decoder)
            switch tagged.type {
            case "gateway":
                self = .gateway(url: try tagged.field("url"), status: try tagged.field("status"))
            case "server_upserted": self = .serverUpserted(try tagged.data())
            case "server_removed": self = .serverRemoved(id: try tagged.field("id"))
            case "watcher_upserted": self = .watcherUpserted(try tagged.data())
            case "watcher_removed": self = .watcherRemoved(id: try tagged.field("id"))
            default: throw UnknownVariant(name: tagged.type)
            }
        }
    }
}

extension KeyedDecodingContainer {
    public func decode(
        _ type: Connectors.DefaultPollSecs.Type, forKey key: Key
    ) throws -> Connectors.DefaultPollSecs {
        try decodeIfPresent(type, forKey: key) ?? Connectors.DefaultPollSecs()
    }
}

extension Connectors.State {
    public mutating func apply(_ event: Connectors.Event) {
        switch event {
        case .gateway(let url, let status):
            gatewayUrl = url
            self.status = status
        case .serverUpserted(let server): servers.upsert(server)
        case .serverRemoved(let id): servers.remove(id)
        case .watcherUpserted(let watcher): watchers.upsert(watcher)
        case .watcherRemoved(let id): watchers.remove(id)
        }
    }
}
