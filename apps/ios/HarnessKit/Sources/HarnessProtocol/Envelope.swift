public let protocolVersion = 1

public enum Command: Encodable, Sendable {
    case chat(Chat.Command)
    case agents(Agents.Command)
    case providers(Providers.Command)
    case learning(Learning.Command)
    case connectors(Connectors.Command)
    case browser(Browser.Command)
    case settings(Settings.Command)
    case journeys(Journeys.Command)
    case push(Push.Command)

    private enum Key: CodingKey {
        case domain, command
    }

    public func encode(to encoder: any Encoder) throws {
        var container = encoder.container(keyedBy: Key.self)
        let (domain, command): (String, any Encodable) =
            switch self {
            case .chat(let command): ("chat", command)
            case .agents(let command): ("agents", command)
            case .providers(let command): ("providers", command)
            case .learning(let command): ("learning", command)
            case .connectors(let command): ("connectors", command)
            case .browser(let command): ("browser", command)
            case .settings(let command): ("settings", command)
            case .journeys(let command): ("journeys", command)
            case .push(let command): ("push", command)
            }
        try container.encode(domain, forKey: .domain)
        try container.encode(command, forKey: .command)
    }
}

public enum Event: Decodable, Sendable {
    case chat(Chat.Event)
    case agents(Agents.Event)
    case providers(Providers.Event)
    case learning(Learning.Event)
    case connectors(Connectors.Event)
    case browser(Browser.Event)
    case settings(Settings.Event)
    case journeys(Journeys.Event)

    private enum Key: CodingKey {
        case domain, event
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: Key.self)
        switch try container.decode(String.self, forKey: .domain) {
        case "chat": self = .chat(try container.decode(Chat.Event.self, forKey: .event))
        case "agents": self = .agents(try container.decode(Agents.Event.self, forKey: .event))
        case "providers":
            self = .providers(try container.decode(Providers.Event.self, forKey: .event))
        case "learning": self = .learning(try container.decode(Learning.Event.self, forKey: .event))
        case "connectors":
            self = .connectors(try container.decode(Connectors.Event.self, forKey: .event))
        case "browser": self = .browser(try container.decode(Browser.Event.self, forKey: .event))
        case "settings": self = .settings(try container.decode(Settings.Event.self, forKey: .event))
        case "journeys": self = .journeys(try container.decode(Journeys.Event.self, forKey: .event))
        case let domain: throw UnknownVariant(name: domain)
        }
    }
}

public enum ClientMessage: Encodable, Sendable {
    case hello(build: String, clientID: String, lastSeq: UInt64?)
    case command(id: UInt64, Command)
    case setActive(Bool)

    private enum Key: CodingKey {
        case type, `protocol`, build, client, clientId, lastSeq, id, command, active
    }

    public func encode(to encoder: any Encoder) throws {
        var container = encoder.container(keyedBy: Key.self)
        switch self {
        case .hello(let build, let clientID, let lastSeq):
            try container.encode("hello", forKey: .type)
            try container.encode(protocolVersion, forKey: .protocol)
            try container.encode(build, forKey: .build)
            try container.encode("mobile", forKey: .client)
            try container.encode(clientID, forKey: .clientId)
            try container.encode(lastSeq, forKey: .lastSeq)
        case .command(let id, let command):
            try container.encode("command", forKey: .type)
            try container.encode(id, forKey: .id)
            try container.encode(command, forKey: .command)
        case .setActive(let active):
            try container.encode("set_active", forKey: .type)
            try container.encode(active, forKey: .active)
        }
    }
}

public enum ServerMessage: Decodable, Sendable {
    case welcome
    case updateRequired
    case snapshot(seq: UInt64, WorkspaceState)
    case event(seq: UInt64, Event)
    case unknownEvent(seq: UInt64)
    case reply(id: UInt64, error: String?)
    case unknown

    private enum Key: CodingKey {
        case type, seq, state, event, id, error
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: Key.self)
        switch try container.decode(String.self, forKey: .type) {
        case "welcome": self = .welcome
        case "update_required": self = .updateRequired
        case "snapshot":
            self = .snapshot(
                seq: try container.decode(UInt64.self, forKey: .seq),
                try container.decode(WorkspaceState.self, forKey: .state))
        case "event":
            let seq = try container.decode(UInt64.self, forKey: .seq)
            do {
                self = .event(
                    seq: seq,
                    try container.decode(Event.self, forKey: .event))
            } catch is UnknownVariant {
                self = .unknownEvent(seq: seq)
            }
        case "reply":
            self = .reply(
                id: try container.decode(UInt64.self, forKey: .id),
                error: try container.decodeIfPresent(String.self, forKey: .error))
        default: self = .unknown
        }
    }
}
