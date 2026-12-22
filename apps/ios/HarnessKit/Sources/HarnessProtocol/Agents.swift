public enum Agents {
    public enum Status: String, Model {
        case planning, running, gate, done, failed
    }

    public struct Avatar: Model, DefaultValue {
        @Default public var shape: String
        @Default public var color: String

        public static let defaultValue = Avatar()
    }

    public enum LineKind: String, Model {
        case context, add, del, hunk
    }

    public struct DiffLine: Model {
        public var kind: LineKind
        public var oldNo: Int?
        public var newNo: Int?
        @Default public var text: String
    }

    public struct FileDiff: Model {
        @Default public var path: String
        @Default public var additions: Int
        @Default public var deletions: Int
        @Default public var lines: [DiffLine]
    }

    public struct PullRequest: Model {
        @Default public var number: Int
        @Default public var title: String
        @Default public var url: String
        @Default public var branch: String
        @Default public var base: String
        @Default public var additions: Int
        @Default public var deletions: Int
        @Default public var checksPassed: Int
        @Default public var checksTotal: Int
        public var mergeable: Bool?
        @Default public var updatedAt: Int
        @Default public var files: [FileDiff]
    }

    public struct Shot: Model {
        @Default public var label: String
        @Default public var caption: String
        @Default public var path: String
        @Default public var width: Int
        @Default public var height: Int
    }

    public struct VisualEvidence: Model {
        @Default public var title: String
        @Default public var summary: String
        public var before: Shot?
        public var after: Shot
        @Default public var notes: [String]
        public var pr: PullRequest?
        @Default public var filesChanged: Int
        @Default public var checksPassed: Int
        @Default public var checksTotal: Int
    }

    public struct GateFact: Model {
        @Default public var text: String
        @Default public var warn: Bool
    }

    public struct Gate: Model, Identifiable {
        @Default public var id: String
        @Default public var title: String
        @Default public var summary: String
        @Default public var facts: [GateFact]
        @Default public var files: [FileDiff]
        @Default public var requestedAt: Int
    }

    public enum Inspector: Model {
        case pr(PullRequest)
        case visual(VisualEvidence)
        case gate(Gate)
        case task(note: String)

        private enum Key: CodingKey {
            case kind, note
        }

        public init(from decoder: any Decoder) throws {
            let container = try decoder.container(keyedBy: Key.self)
            switch try container.decode(String.self, forKey: .kind) {
            case "pr": self = .pr(try PullRequest(from: decoder))
            case "visual": self = .visual(try VisualEvidence(from: decoder))
            case "gate": self = .gate(try Gate(from: decoder))
            case "task": self = .task(note: try container.decode(String.self, forKey: .note))
            case let kind: throw UnknownVariant(name: kind)
            }
        }

        public func encode(to encoder: any Encoder) throws {
            var container = encoder.container(keyedBy: Key.self)
            switch self {
            case .pr(let request):
                try container.encode("pr", forKey: .kind)
                try request.encode(to: encoder)
            case .visual(let evidence):
                try container.encode("visual", forKey: .kind)
                try evidence.encode(to: encoder)
            case .gate(let gate):
                try container.encode("gate", forKey: .kind)
                try gate.encode(to: encoder)
            case .task(let note):
                try container.encode("task", forKey: .kind)
                try container.encode(note, forKey: .note)
            }
        }
    }

    public struct Agent: Model, Identifiable {
        public var id: String
        @Default public var name: String
        @Default public var folder: String
        @Default public var provider: String
        public var model: String?
        public var effort: String?
        @Default public var task: String
        public var status: Status
        @Default public var startedAt: Int
        public var finishedAt: Int?
        public var progress: Int?
        @Default public var output: String
        @Default public var answer: String
        @Default public var approved: Bool
        public var parent: String?
        @Default public var avatar: Avatar
        public var inspector: Inspector?

        public var gateID: String? {
            guard case .gate(let gate) = inspector else { return nil }
            return gate.id
        }

        public var hasReview: Bool {
            switch inspector {
            case .pr, .visual, .gate: true
            case .task, nil: false
            }
        }

        public var takesMessages: Bool {
            let isWorking = status == .planning || status == .running
            return hasReview || !isWorking && parent == nil
        }
    }

    public struct State: Model, DefaultValue {
        @Default public var agents: [Agent]

        public static let defaultValue = State()

        public var topLevel: [Agent] { agents.filter { $0.parent == nil } }

        public func subagents(of parent: String) -> [Agent] {
            agents.filter { $0.parent == parent && $0.id != parent }
                .flatMap { [$0] + subagents(of: $0.id) }
        }
    }

    public enum Command: Encodable, Sendable {
        case approveGate(agent: String, gate: String?)
        case requestChanges(agent: String, gate: String?, note: String)
        case requestChangesAudio(agent: String, gate: String?, mime: String, dataB64: String)
        case stop(agent: String)
        case dismiss(agent: String)

        public func encode(to encoder: any Encoder) throws {
            try wire.encode(to: encoder)
        }

        private var wire: TaggedCommand {
            switch self {
            case .approveGate(let agent, let gate):
                TaggedCommand("approve_gate", ["agent": agent, "gate": gate])
            case .requestChanges(let agent, let gate, let note):
                TaggedCommand("request_changes", ["agent": agent, "gate": gate, "note": note])
            case .requestChangesAudio(let agent, let gate, let mime, let dataB64):
                TaggedCommand(
                    "request_changes_audio",
                    ["agent": agent, "gate": gate, "mime": mime, "dataB64": dataB64])
            case .stop(let agent): TaggedCommand("stop", ["agent": agent])
            case .dismiss(let agent): TaggedCommand("dismiss", ["agent": agent])
            }
        }
    }

    public struct Progress: Decodable, Sendable {
        public var id: String
        public var status: Status
        public var progress: Int?
        @Default public var output: String
    }

    public enum Event: Decodable, Sendable {
        case agentUpserted(Agent)
        case agentProgress(Progress)
        case agentRemoved(id: String)

        public init(from decoder: any Decoder) throws {
            let tagged = try Tagged(from: decoder)
            switch tagged.type {
            case "agent_upserted": self = .agentUpserted(try tagged.data())
            case "agent_progress": self = .agentProgress(try tagged.data())
            case "agent_removed": self = .agentRemoved(id: try tagged.field("id"))
            default: throw UnknownVariant(name: tagged.type)
            }
        }
    }
}

extension Agents.State {
    public mutating func apply(_ event: Agents.Event) {
        switch event {
        case .agentUpserted(let agent): agents.upsert(agent)
        case .agentProgress(let live):
            agents.update(live.id) {
                $0.status = live.status
                $0.progress = live.progress
                $0.output = live.output
            }
        case .agentRemoved(let id): agents.removeAll { $0.id == id || $0.parent == id }
        }
    }
}
