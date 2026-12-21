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

    public struct Server: Model, Identifiable {
        public var id: String
        @Default public var name: String
        @Default public var endpoint: String
        public var transport: Transport
        @Default public var connected: Bool
        @Default public var exposed: Bool
        @Default public var summary: String
        @Default public var tools: [Tool]
        public var authorizationUrl: String?
    }

    public enum GatewayStatus: String, Model, DefaultValue {
        case starting, ready, down

        public static let defaultValue = starting
    }

    public struct State: Model, DefaultValue {
        @Default public var gatewayUrl: String
        @Default public var status: GatewayStatus
        @Default public var servers: [Server]

        public static let defaultValue = State()
    }

    public enum Command: Encodable, Sendable {
        case connect(server: String)
        case completeAuthorization(callbackUrl: String)
        case disconnect(server: String)
        case addServer(name: String?, target: String)
        case setExposed(server: String, exposed: Bool)
        case setToolEnabled(server: String, tool: String, enabled: Bool)

        public func encode(to encoder: any Encoder) throws {
            try wire.encode(to: encoder)
        }

        private var wire: TaggedCommand {
            switch self {
            case .connect(let server): TaggedCommand("connect", ["server": server])
            case .completeAuthorization(let callbackUrl):
                TaggedCommand("complete_authorization", ["callbackUrl": callbackUrl])
            case .disconnect(let server): TaggedCommand("disconnect", ["server": server])
            case .addServer(let name, let target):
                TaggedCommand("add_server", ["name": name, "target": target])
            case .setExposed(let server, let exposed):
                TaggedCommand("set_exposed", ["server": server, "exposed": exposed])
            case .setToolEnabled(let server, let tool, let enabled):
                TaggedCommand(
                    "set_tool_enabled", ["server": server, "tool": tool, "enabled": enabled])
            }
        }
    }

    public enum Event: Decodable, Sendable {
        case gateway(url: String, status: GatewayStatus)
        case serverUpserted(Server)
        case serverRemoved(id: String)

        public init(from decoder: any Decoder) throws {
            let tagged = try Tagged(from: decoder)
            switch tagged.type {
            case "gateway":
                self = .gateway(url: try tagged.field("url"), status: try tagged.field("status"))
            case "server_upserted": self = .serverUpserted(try tagged.data())
            case "server_removed": self = .serverRemoved(id: try tagged.field("id"))
            default: throw UnknownVariant(name: tagged.type)
            }
        }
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
        }
    }
}
