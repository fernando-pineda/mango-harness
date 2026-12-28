import Foundation
import HarnessProtocol

public struct AgentProgressModel: Equatable, Sendable {
    public enum StepState: Equatable, Sendable {
        case done, active, pending
    }

    public struct Step: Equatable, Sendable, Identifiable {
        public let id: Int
        public let label: String
        public let state: StepState

        public init(id: Int, label: String, state: StepState) {
            self.id = id
            self.label = label
            self.state = state
        }
    }

    public let remaining: Int
    public let fraction: Double
    public let isDone: Bool
    public let steps: [Step]

    public static func build(for agent: Agents.Agent) -> AgentProgressModel? {
        let valid = agent.plan.filter {
            !$0.title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        }
        guard !valid.isEmpty else { return nil }
        let steps = valid.enumerated().map { index, step -> Step in
            let state: StepState = switch step.status {
            case .completed: .done
            case .inProgress: .active
            case .pending: .pending
            }
            return Step(id: index, label: step.title, state: state)
        }
        let doneCount = steps.count { $0.state == .done }
        let remaining = max(0, steps.count - doneCount)
        let isDone = remaining == 0 || agent.status == .done
        let fraction =
            isDone
            ? 1.0
            : min(max(Double(doneCount) / Double(steps.count), 0.18), 0.96)
        return AgentProgressModel(
            remaining: remaining,
            fraction: fraction,
            isDone: isDone,
            steps: steps)
    }
}

public struct SubagentsModel: Equatable, Sendable {
    public enum ItemState: Equatable, Sendable {
        case running, done, gate, failed
    }

    public struct Item: Equatable, Sendable, Identifiable {
        public let id: String
        public let name: String
        public let task: String
        public let state: ItemState
        public let activity: Chat.ChiefActivity?
        public let startedAt: Int
        public let finishedAt: Int?

        public init(
            id: String,
            name: String,
            task: String,
            state: ItemState,
            activity: Chat.ChiefActivity? = nil,
            startedAt: Int = 0,
            finishedAt: Int? = nil
        ) {
            self.id = id
            self.name = name
            self.task = task
            self.state = state
            self.activity = activity
            self.startedAt = startedAt
            self.finishedAt = finishedAt
        }
    }

    public let activeCount: Int
    public let anyFailed: Bool
    public let items: [Item]

    public var pillCount: Int { activeCount > 0 ? activeCount : items.count }

    public static func build(for parentId: String, in state: Agents.State) -> SubagentsModel? {
        let direct = state.agents.filter { $0.parent == parentId && $0.id != parentId }
        guard !direct.isEmpty else { return nil }
        let sorted = direct.sorted { a, b in
            let aRun = a.status == .planning || a.status == .running
            let bRun = b.status == .planning || b.status == .running
            if aRun != bRun { return aRun }
            if a.startedAt != b.startedAt { return a.startedAt < b.startedAt }
            return a.id < b.id
        }
        let items = sorted.map { sub -> Item in
            let itemState: ItemState = switch sub.status {
            case .planning, .running: .running
            case .done: .done
            case .gate: .gate
            case .failed: .failed
            }
            return Item(
                id: sub.id,
                name: sub.name,
                task: sub.task,
                state: itemState,
                activity: sub.activity,
                startedAt: sub.startedAt,
                finishedAt: sub.finishedAt)
        }
        let activeCount = items.count { $0.state == .running }
        let anyFailed = items.contains { $0.state == .failed }
        return SubagentsModel(activeCount: activeCount, anyFailed: anyFailed, items: items)
    }

    public static func build(for chiefSubagents: [Chat.ChiefSubagent]) -> SubagentsModel? {
        guard !chiefSubagents.isEmpty else { return nil }
        let sorted = chiefSubagents.sorted { a, b in
            let aRun = a.status == .running
            let bRun = b.status == .running
            if aRun != bRun { return aRun }
            if a.startedAt != b.startedAt { return a.startedAt < b.startedAt }
            return a.id < b.id
        }
        let items = sorted.map { sub -> Item in
            let itemState: ItemState = switch sub.status {
            case .running: .running
            case .done: .done
            case .failed: .failed
            }
            return Item(
                id: sub.id,
                name: sub.name,
                task: sub.task,
                state: itemState,
                activity: sub.activity,
                startedAt: sub.startedAt,
                finishedAt: sub.finishedAt)
        }
        let activeCount = items.count { $0.state == .running }
        let anyFailed = items.contains { $0.state == .failed }
        return SubagentsModel(activeCount: activeCount, anyFailed: anyFailed, items: items)
    }
}
