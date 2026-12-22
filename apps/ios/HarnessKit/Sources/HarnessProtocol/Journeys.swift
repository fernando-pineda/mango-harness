public enum Journeys {
    public enum Status: String, Model {
        case published, review, approved, changes
    }

    public enum Platform: String, Model {
        case desktopWeb = "desktop-web"
        case mobile
    }

    public struct Screen: Model, Identifiable {
        public var id: String
        @Default public var title: String
        @Default public var subtitle: String
        public var dark: String?
        public var light: String?
        public var nextLabel: String?
        public var darkSize: [Int]?
        public var lightSize: [Int]?
    }

    public struct Branch: Model, Identifiable {
        public var id: String
        @Default public var from: String
        @Default public var title: String
        @Default public var action: String
        @Default public var screens: [String]
    }

    public struct Reply: Model {
        @Default public var author: String
        @Default public var body: String
        @Default public var at: Int
        @Default public var byAgent: Bool
        public var delivered: Bool?
    }

    public struct Comment: Model, Identifiable {
        public var id: String
        @Default public var screen: String
        @Default public var screens: [String]
        @Default public var pinX: Double
        @Default public var pinY: Double
        @Default public var bulk: Bool
        @Default public var author: String
        @Default public var body: String
        @Default public var at: Int
        @Default public var resolved: Bool
        @Default public var replies: [Reply]
        @Default public var byAgent: Bool
        public var delivered: Bool?
    }

    public struct Journey: Model, Identifiable {
        public var id: String
        @Default public var title: String
        public var platform: Platform
        public var status: Status
        @Default public var updatedAt: Int
        @Default public var screens: [Screen]
        @Default public var branches: [Branch]
        @Default public var comments: [Comment]
    }

    public struct State: Model, DefaultValue {
        @Default public var journeys: [Journey]

        public static let defaultValue = State()
    }

    public enum Command: Encodable, Sendable {
        case addComment(
            journey: String, screen: String, screens: [String] = [], pinX: Double, pinY: Double,
            bulk: Bool = false, body: String)
        case reply(journey: String, comment: String, body: String)
        case resolve(journey: String, comment: String)
        case reopen(journey: String, comment: String)
        case deleteComment(journey: String, comment: String)
        case sendComments(journey: String)
        case remove(journey: String)

        public func encode(to encoder: any Encoder) throws {
            try wire.encode(to: encoder)
        }

        private var wire: TaggedCommand {
            switch self {
            case .addComment(
                let journey, let screen, let screens, let pinX, let pinY, let bulk, let body):
                TaggedCommand(
                    "add_comment",
                    [
                        "journey": journey, "screen": screen, "screens": screens, "pinX": pinX,
                        "pinY": pinY, "bulk": bulk, "body": body,
                    ])
            case .reply(let journey, let comment, let body):
                TaggedCommand("reply", ["journey": journey, "comment": comment, "body": body])
            case .resolve(let journey, let comment):
                TaggedCommand("resolve", ["journey": journey, "comment": comment])
            case .reopen(let journey, let comment):
                TaggedCommand("reopen", ["journey": journey, "comment": comment])
            case .deleteComment(let journey, let comment):
                TaggedCommand("delete_comment", ["journey": journey, "comment": comment])
            case .sendComments(let journey):
                TaggedCommand("send_comments", ["journey": journey])
            case .remove(let journey): TaggedCommand("remove", ["journey": journey])
            }
        }
    }

    public enum Event: Decodable, Sendable {
        case journeyUpserted(Journey)
        case journeyRemoved(id: String)

        public init(from decoder: any Decoder) throws {
            let tagged = try Tagged(from: decoder)
            switch tagged.type {
            case "journey_upserted": self = .journeyUpserted(try tagged.data())
            case "journey_removed": self = .journeyRemoved(id: try tagged.field("id"))
            default: throw UnknownVariant(name: tagged.type)
            }
        }
    }
}

extension Journeys.State {
    public mutating func apply(_ event: Journeys.Event) {
        switch event {
        case .journeyUpserted(let journey): journeys.upsert(journey)
        case .journeyRemoved(let id): journeys.remove(id)
        }
    }
}
