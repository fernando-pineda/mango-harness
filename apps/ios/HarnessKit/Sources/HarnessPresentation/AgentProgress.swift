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
