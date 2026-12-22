public enum Chat {
    public enum Role: String, Model {
        case owner, chief
    }

    public struct Audio: Model {
        @Default public var durationMs: Int
        public var transcript: String?
    }

    public enum AttachmentKind: String, Model {
        case image, video, file
    }

    public struct Attachment: Model, Identifiable, Hashable {
        public var id: String
        public var kind: AttachmentKind
        public var name: String
        public var mime: String
        public var size: UInt64
        public var path: String
    }

    public struct Message: Model, Identifiable {
        public var id: String
        public var role: Role
        @Default public var text: String
        @Default public var at: Int
        @Default public var routed: [String]
        public var replyTo: String?
        public var audio: Audio?
        public var error: String?
        @Default public var attachments: [Attachment]
    }

    public enum ActivityKind: String, Model {
        case thinking, reading, editing, searching, running, browsing, delegating, replying
    }

    public struct ChiefActivity: Model {
        public var kind: ActivityKind
        public var target: String?
    }

    public struct State: Model, DefaultValue {
        @Default public var messages: [Message]
        @Default public var chiefBusy: Bool
        public var chiefActivity: ChiefActivity?

        public static let defaultValue = State()
    }

    public enum Command: Encodable, Sendable {
        case send(text: String, replyTo: String?, attachments: [Attachment] = [])
        case sendAudio(mime: String, dataB64: String, durationMs: Int, replyTo: String?)
        case edit(id: String, text: String)
        case regenerate(id: String)
        case stop

        public func encode(to encoder: any Encoder) throws {
            try wire.encode(to: encoder)
        }

        private var wire: TaggedCommand {
            switch self {
            case .send(let text, let replyTo, let attachments):
                TaggedCommand(
                    "send", ["text": text, "replyTo": replyTo, "attachments": attachments])
            case .sendAudio(let mime, let dataB64, let durationMs, let replyTo):
                TaggedCommand(
                    "send_audio",
                    [
                        "mime": mime, "dataB64": dataB64, "durationMs": durationMs,
                        "replyTo": replyTo,
                    ])
            case .edit(let id, let text): TaggedCommand("edit", ["id": id, "text": text])
            case .regenerate(let id): TaggedCommand("regenerate", ["id": id])
            case .stop: TaggedCommand("stop")
            }
        }
    }

    public enum Event: Decodable, Sendable {
        case messageUpserted(Message)
        case textAppended(id: String, text: String)
        case messageRemoved(id: String)
        case chiefBusy(Bool)
        case chiefActivity(ChiefActivity?)

        public init(from decoder: any Decoder) throws {
            let tagged = try Tagged(from: decoder)
            switch tagged.type {
            case "message_upserted": self = .messageUpserted(try tagged.data())
            case "text_appended":
                self = .textAppended(id: try tagged.field("id"), text: try tagged.field("text"))
            case "message_removed": self = .messageRemoved(id: try tagged.field("id"))
            case "chief_busy": self = .chiefBusy(try tagged.data())
            case "chief_activity": self = .chiefActivity(try tagged.data())
            default: throw UnknownVariant(name: tagged.type)
            }
        }
    }
}

extension Chat.State {
    public mutating func apply(_ event: Chat.Event) {
        switch event {
        case .messageUpserted(let message): messages.upsert(message)
        case .textAppended(let id, let text): messages.update(id) { $0.text += text }
        case .messageRemoved(let id): messages.remove(id)
        case .chiefBusy(let busy):
            chiefBusy = busy
            if !busy {
                chiefActivity = nil
            }
        case .chiefActivity(let activity): chiefActivity = activity
        }
    }
}
