import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

struct AgentRow: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    let agent: Agents.Agent

    var body: some View {
        let subagents = client.workspace.agents.subagents(of: agent.id)
        let hasGate = subagents.contains { $0.status == .gate }
        let isExpanded = hasGate != app.expandedAgents.contains(agent.id)
        VStack(spacing: 0) {
            HStack(spacing: 12) {
                AvatarWithStatus(
                    agent: agent, profiles: client.workspace.settings.agents, size: 38)
                VStack(alignment: .leading, spacing: 3) {
                    HStack(spacing: 8) {
                        Text(agent.task)
                            .type(15.5, .semibold)
                            .foregroundStyle(Theme.text)
                            .lineLimit(1)
                        Spacer(minLength: 4)
                        ElapsedText(agent: agent)
                    }
                    .frame(minHeight: 20)
                    HStack(spacing: 5) {
                        Text(agent.name)
                            .type(13, .medium)
                            .foregroundStyle(Theme.text2)
                            .lineLimit(1)
                        Text(verbatim: "·")
                            .type(13)
                            .foregroundStyle(Theme.muted)
                        ProviderBadge(id: agent.provider, size: 12)
                        Text(agent.providerDisplayName)
                            .type(13)
                            .foregroundStyle(Theme.text3)
                            .lineLimit(1)
                        Spacer(minLength: 4)
                        if !subagents.isEmpty {
                            SubagentToggle(
                                name: agent.name, count: subagents.count, isExpanded: isExpanded
                            ) { app.expandedAgents.formSymmetricDifference([agent.id]) }
                        }
                        StepProgressPill(agent: agent)
                    }
                    .lineLimit(1)
                    .frame(minHeight: 18)
                }
            }
            .padding(.vertical, 10)
            .padding(.leading, 14)
            .padding(.trailing, 16)
            .contentShape(.rect)
            .onTapGesture { app.agentPath = [.agent(agent.id)] }
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(.isButton)
            .accessibilityAction { app.agentPath = [.agent(agent.id)] }
            if isExpanded {
                VStack(spacing: 0) { ForEach(subagents) { SubagentRow(agent: $0) } }
                    .padding(.leading, 64)
                    .padding(.bottom, 4)
            }
        }
        .animation(.easeOut(duration: 0.18), value: isExpanded)
    }
}

private struct StepProgressPill: View {
    let agent: Agents.Agent

    var body: some View {
        let steps = agent.plan.filter { !$0.title.trimmingCharacters(in: .whitespaces).isEmpty }
        if !steps.isEmpty {
            let doneCount = steps.count(where: { $0.status == .completed })
            let remaining = steps.count - doneCount
            let isDone = remaining == 0 || agent.status == .done
            let pct = isDone ? 1.0 : min(max(Double(doneCount) / Double(steps.count), 0.18), 0.96)
            HStack(spacing: 5) {
                ZStack {
                    if isDone {
                        Image(systemName: "checkmark.circle.fill")
                            .font(.system(size: 12))
                            .foregroundStyle(Theme.text3)
                    } else {
                        Circle().stroke(Theme.lineStrong, lineWidth: 1.8)
                        Circle().trim(from: 0, to: pct)
                            .stroke(Theme.text2, style: StrokeStyle(lineWidth: 1.8, lineCap: .round))
                            .rotationEffect(.degrees(-90))
                    }
                }
                .frame(width: 12, height: 12)
                .accessibilityHidden(true)
                Group {
                    if isDone {
                        Text("All steps completed")
                    } else if remaining == 1 {
                        Text("1 step left")
                    } else {
                        Text("\(remaining) steps left")
                    }
                }
                .type(12, .medium)
                .foregroundStyle(Theme.text3)
            }
            .fixedSize()
        }
    }
}

private struct ProviderBadge: View {
    let id: String
    let size: CGFloat

    var body: some View {
        let lower = id.lowercased()
        Group {
            switch lower {
            case "anthropic":
                Text(verbatim: "A")
                    .font(.geist(fixed: size * 0.85, .bold))
                    .foregroundStyle(Theme.provider(lower))
            case "google":
                Text(verbatim: "G")
                    .font(.geist(fixed: size * 0.85, .bold))
                    .foregroundStyle(Theme.provider(lower))
            case "openai":
                Image(systemName: "sparkles")
                    .font(.system(size: size * 0.82, weight: .semibold))
                    .foregroundStyle(Theme.provider(lower))
            case "opencode", "fireworks":
                Image(systemName: "square.inset.filled")
                    .font(.system(size: size * 0.82, weight: .medium))
                    .foregroundStyle(Theme.text2)
            default:
                Circle()
                    .fill(Theme.muted)
                    .frame(width: size * 0.55, height: size * 0.55)
            }
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}

private struct SubagentToggle: View {
    let name: String
    let count: Int
    let isExpanded: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 4) {
                Icon("disclosure", 9).rotationEffect(.degrees(isExpanded ? 90 : 0))
                Text(verbatim: "\(count) sub").mono(11.5)
            }
            .foregroundStyle(Theme.muted)
            .fixedSize()
            .contentShape(.rect.inset(by: -12))
        }
        .buttonStyle(.plain)
        .accessibilityLabel(
            isExpanded ? "Hide the subagents of \(name)" : "Show the subagents of \(name)")
    }
}

struct AvatarWithStatus: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var spinning = false
    let agent: Agents.Agent
    let profiles: [Settings.AgentProfile]
    let size: CGFloat

    var body: some View {
        let faceSize = size * 0.67
        let stroke: CGFloat = size >= 32 ? 2.0 : 1.6
        let isWorking = agent.status == .planning || agent.status == .running
        ZStack {
            if isWorking {
                Circle()
                    .stroke(Theme.orangeSpinner.opacity(0.18), lineWidth: stroke)
                Circle()
                    .trim(from: 0, to: 0.62)
                    .stroke(
                        Theme.orangeSpinner,
                        style: StrokeStyle(lineWidth: stroke, lineCap: .round)
                    )
                    .rotationEffect(.degrees(reduceMotion ? -40 : (spinning ? 360 : 0)))
                    .onAppear {
                        guard !reduceMotion else { return }
                        withAnimation(.linear(duration: 0.95).repeatForever(autoreverses: false)) {
                            spinning = true
                        }
                    }
            } else {
                Circle()
                    .stroke(agent.status.ringColor, lineWidth: stroke)
            }
            DeployedAvatar(agent: agent, profiles: profiles, size: faceSize)
        }
        .frame(width: size, height: size)
    }
}

private struct SubagentRow: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    let agent: Agents.Agent

    var body: some View {
        HStack(spacing: 10) {
            AvatarWithStatus(
                agent: agent, profiles: client.workspace.settings.agents, size: 24)
            VStack(alignment: .leading, spacing: 0) {
                HStack {
                    Text(agent.name).type(14.5, .semibold).foregroundStyle(Theme.text)
                    Spacer(minLength: 0)
                    ElapsedText(agent: agent)
                }
                .frame(minHeight: 22)
                Text(agent.task).type(13.5).foregroundStyle(Theme.text2)
                if (agent.status == .planning || agent.status == .running),
                    let activity = agent.activity
                {
                    WorkingLine(name: agent.name, activity: activity)
                }
            }
            .lineLimit(1)
        }
        .padding(.vertical, 7)
        .padding(.trailing, 16)
        .contentShape(.rect)
        .onTapGesture { app.agentPath = [.agent(agent.id)] }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isButton)
        .accessibilityAction { app.agentPath = [.agent(agent.id)] }
    }
}

struct ElapsedText: View {
    let agent: Agents.Agent

    var body: some View {
        Ticking { Text(agent.elapsed(now: $0)) }
            .mono(12)
            .foregroundStyle(Theme.muted)
            .fixedSize()
    }
}

struct StatusLine: View {
    let agent: Agents.Agent
    let size: CGFloat

    var body: some View {
        HStack(spacing: 6) {
            Dot(color: agent.status.color)
            agent.statusText.type(size).foregroundStyle(Theme.text3)
            Text(verbatim: "·").type(size).foregroundStyle(Theme.muted)
            Text(agent.provider).mono(11.5).foregroundStyle(Theme.muted)
        }
        .lineLimit(1)
    }
}

extension Agents.Agent {
    var statusText: Text {
        output.isEmpty ? Text(status.label) : Text("\(Text(status.label)) · \(output)")
    }
}

extension Agents.Status {
    var color: Color {
        switch self {
        case .planning, .running: Theme.blue
        case .gate: Theme.amber
        case .done: Theme.green
        case .failed: Theme.red
        }
    }

    var ringColor: Color {
        switch self {
        case .planning, .running: Theme.orangeSpinner
        case .gate: Theme.amber
        case .done: Theme.greenRing
        case .failed: Theme.red
        }
    }
}
