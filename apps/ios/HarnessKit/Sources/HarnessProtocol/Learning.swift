public enum Learning {
    public enum Store: String, Model, CaseIterable {
        case memorias, wiki
    }

    public enum Category: String, Model, DefaultValue {
        case decision, lesson
        case avoidedMistake = "avoided_mistake"

        public static let defaultValue = lesson

        public init(from decoder: any Decoder) throws {
            let id = try decoder.singleValueContainer().decode(String.self)
            self = Self(rawValue: id) ?? .defaultValue
        }
    }

    public enum EntryStatus: String, Model {
        case saved, reviewing
    }

    public struct Entry: Model, Identifiable {
        public var id: String
        public var store: Store
        @Default public var folder: String
        @Default public var category: Category
        @Default public var text: String
        public var agent: String?
        @Default public var at: Int
        public var status: EntryStatus
    }

    public struct State: Model, DefaultValue {
        @Default public var activeTasks: [String]
        @Default public var provider: String
        @Default public var model: String
        @Default public var entries: [Entry]

        public static let defaultValue = State()
    }

    public enum Command: Encodable, Sendable {
        case add(store: Store, folder: String, category: Category = .lesson, text: String)
        case forget(id: String)

        public func encode(to encoder: any Encoder) throws {
            switch self {
            case .add(let store, let folder, let category, let text):
                try TaggedCommand(
                    "add",
                    [
                        "store": store.rawValue,
                        "folder": folder,
                        "category": category.rawValue,
                        "text": text,
                    ]
                ).encode(to: encoder)
            case .forget(let id): try TaggedCommand("forget", ["id": id]).encode(to: encoder)
            }
        }
    }

    public struct ReviewStarted: Decodable, Sendable {
        public var agent: String
        @Default public var provider: String
        @Default public var model: String
    }

    public enum Event: Decodable, Sendable {
        case reviewStarted(ReviewStarted)
        case reviewFinished(agent: String)
        case entryUpserted(Entry)
        case entryRemoved(id: String)

        public init(from decoder: any Decoder) throws {
            let tagged = try Tagged(from: decoder)
            switch tagged.type {
            case "review_started": self = .reviewStarted(try tagged.data())
            case "review_finished": self = .reviewFinished(agent: try tagged.field("agent"))
            case "entry_upserted": self = .entryUpserted(try tagged.data())
            case "entry_removed": self = .entryRemoved(id: try tagged.field("id"))
            default: throw UnknownVariant(name: tagged.type)
            }
        }
    }
}

extension Learning.State {
    public mutating func apply(_ event: Learning.Event) {
        switch event {
        case .reviewStarted(let review):
            if !activeTasks.contains(review.agent) { activeTasks.append(review.agent) }
            provider = review.provider
            model = review.model
        case .reviewFinished(let agent): activeTasks.removeAll { $0 == agent }
        case .entryUpserted(let entry): entries.upsert(entry)
        case .entryRemoved(let id): entries.remove(id)
        }
    }
}
