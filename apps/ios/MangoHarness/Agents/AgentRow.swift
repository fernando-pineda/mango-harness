import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

struct AgentRow: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    let agent: Agents.Agent

    var body: some View {
        let avatarColumnWidth = max(
            46,
            ceil(
                GroupAvatarStackMetrics.totalWidth(
                    memberCount: GroupAvatarStackMetrics.maxVisible,
                    itemSize: 22,
                    overlapRatio: 0.48)))
        HStack(spacing: 12) {
            AvatarWithStatus(
                agent: agent, profiles: client.workspace.settings.agents, size: 38
            )
            .frame(width: avatarColumnWidth, alignment: .leading)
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
                        .truncationMode(.tail)
                    Text(verbatim: "·")
                        .type(13)
                        .foregroundStyle(Theme.muted)
                        .fixedSize()
                    ProviderBadge(providerId: agent.provider, size: 12)
                    Text(agent.providerDisplayName)
                        .type(13)
                        .foregroundStyle(Theme.text3)
                        .lineLimit(1)
                        .fixedSize(horizontal: true, vertical: false)
                    Spacer(minLength: 4)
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
        .contextMenu {
            Button("Open chat") { app.agentPath = [.agent(agent.id)] }
            if agent.isActive {
                Button("Stop", role: .destructive) {
                    app.perform(.agents(.stop(agent: agent.id)))
                }
            } else {
                Button("Remove", role: .destructive) {
                    app.perform(.agents(.dismiss(agent: agent.id)))
                }
            }
        }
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
            DeployedAvatar(
                agent: agent, profiles: profiles, size: faceSize, isAnimated: isWorking)
        }
        .frame(width: size, height: size)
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
