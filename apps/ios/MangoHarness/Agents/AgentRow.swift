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
            HStack(spacing: 13) {
                AvatarWithStatus(
                    agent: agent, profiles: client.workspace.settings.agents, size: 42, dotSize: 9)
                VStack(alignment: .leading, spacing: 0) {
                    HStack(spacing: 8) {
                        Text(agent.name).type(16, .bold).foregroundStyle(Theme.text)
                        FolderChip(folder: agent.folder)
                        if !subagents.isEmpty {
                            SubagentToggle(
                                name: agent.name, count: subagents.count, isExpanded: isExpanded
                            ) { app.expandedAgents.formSymmetricDifference([agent.id]) }
                        }
                        Spacer(minLength: 0)
                        ElapsedText(agent: agent)
                    }
                    .lineLimit(1)
                    .frame(minHeight: 22)
                    Text(agent.task).type(14.5).foregroundStyle(Theme.text2).lineLimit(1)
                        .frame(minHeight: 20)
                    if (agent.status == .planning || agent.status == .running),
                        let activity = agent.activity
                    {
                        WorkingLine(name: agent.name, activity: activity)
                            .frame(minHeight: 19)
                    }
                }
                if agent.hasLiveBrowser(in: client.workspace.browser) {
                    LiveThumbnail(agent: agent)
                }
            }
            .padding(.vertical, 9)
            .padding(.leading, 14)
            .padding(.trailing, 16)
            .contentShape(.rect)
            .onTapGesture { app.agentPath = [.agent(agent.id)] }
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(.isButton)
            .accessibilityAction { app.agentPath = [.agent(agent.id)] }
            if isExpanded {
                VStack(spacing: 0) { ForEach(subagents) { SubagentRow(agent: $0) } }
                    .padding(.leading, 69)
                    .padding(.bottom, 4)
            }
        }
        .animation(.easeOut(duration: 0.18), value: isExpanded)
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
    let agent: Agents.Agent
    let profiles: [Settings.AgentProfile]
    let size: CGFloat
    let dotSize: CGFloat

    var body: some View {
        DeployedAvatar(agent: agent, profiles: profiles, size: size)
            .overlay(alignment: .topTrailing) {
                Circle()
                    .fill(agent.status.color)
                    .frame(width: dotSize, height: dotSize)
                    .overlay {
                        Circle().stroke(Theme.panel, lineWidth: 2)
                    }
                    .offset(x: 2, y: -2)
            }
    }
}

private struct SubagentRow: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    let agent: Agents.Agent

    var body: some View {
        HStack(spacing: 10) {
            AvatarWithStatus(
                agent: agent, profiles: client.workspace.settings.agents, size: 24, dotSize: 7)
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
}

private struct LiveThumbnail: View {
    @Environment(AppModel.self) private var app
    let agent: Agents.Agent

    var body: some View {
        Button {
            app.browser = agent.id
        } label: {
            RemoteImage(path: "/v1/browser/\(agent.id)/screenshot", refresh: .seconds(3))
                .frame(width: 108, height: 62)
                .background(Theme.drawerCode)
                .clipShape(.rect(cornerRadius: 12))
                .overlay { RoundedRectangle(cornerRadius: 12).strokeBorder(Theme.lineStrong) }
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Open the live browser of \(agent.name)")
    }
}
