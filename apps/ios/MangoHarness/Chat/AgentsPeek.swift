import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

// MARK: - Shared Deployed Agents Presentation Helpers

enum DeployedAgentsPresentation {
    static func isStopped(_ agent: Agents.Agent) -> Bool {
        guard agent.status == .failed else { return false }
        let trimmed = agent.output.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.caseInsensitiveCompare("stopped") == .orderedSame
            || trimmed.caseInsensitiveCompare("detenido") == .orderedSame
    }

    static func statusRank(_ agent: Agents.Agent) -> Int {
        switch agent.status {
        case .running: 0
        case .planning: 1
        case .gate: 2
        case .done: 3
        case .failed: 4
        }
    }

    static func sorted(_ agents: [Agents.Agent]) -> [Agents.Agent] {
        agents.sorted { lhs, rhs in
            let lr = statusRank(lhs)
            let rr = statusRank(rhs)
            if lr != rr { return lr < rr }
            let lt = lhs.finishedAt ?? lhs.startedAt
            let rt = rhs.finishedAt ?? rhs.startedAt
            if lt != rt { return lt > rt }
            return lhs.id < rhs.id
        }
    }

    static func pillSummary(for agents: [Agents.Agent]) -> (label: LocalizedStringKey, count: Int) {
        var active = 0
        var gate = 0
        var done = 0
        var stopped = 0
        var failed = 0
        for agent in agents {
            switch agent.status {
            case .running, .planning: active += 1
            case .gate: gate += 1
            case .done: done += 1
            case .failed where isStopped(agent): stopped += 1
            case .failed: failed += 1
            }
        }
        if active > 0 {
            return ("deployed.pill.running", active)
        } else if gate > 0 {
            return ("Needs review", gate)
        } else if done > 0 {
            return (done == 1 ? "deployed.pill.completed.one" : "deployed.pill.completed", done)
        } else if stopped > 0 && failed == 0 {
            return (
                stopped == 1 ? "deployed.pill.stopped.one" : "deployed.pill.stopped", stopped
            )
        } else {
            let total = failed + stopped
            return (total == 1 ? "deployed.pill.failed.one" : "deployed.pill.failed", total)
        }
    }

    static func statusWord(for agent: Agents.Agent) -> LocalizedStringKey {
        switch agent.status {
        case .done: "deployed.status.completed"
        case .running: "deployed.status.running"
        case .planning: "deployed.status.planning"
        case .gate: "Needs review"
        case .failed where isStopped(agent): "deployed.status.stopped"
        case .failed: "deployed.status.failed"
        }
    }

    static func title(for agent: Agents.Agent) -> String {
        let trimmed = agent.task.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? agent.name : trimmed
    }

    static func foldAvatar(
        for agent: Agents.Agent, profiles: [Settings.AgentProfile]
    ) -> Settings.Avatar {
        if let profileId = agent.profileId,
            let found = profiles.first(where: { $0.id == profileId })
        {
            return found.avatar
        }
        if let found = profiles.first(where: {
            $0.name.compare(agent.name, options: .caseInsensitive) == .orderedSame
        }) {
            return found.avatar
        }
        let knownShape = FoldShape.allCases.contains { $0.rawValue == agent.avatar.shape }
        return Settings.Avatar(
            expression: "neutral",
            shape: knownShape ? agent.avatar.shape : FoldShape.pocket.rawValue,
            color: agent.avatar.color
        )
    }
}

// MARK: - Fold Avatar with Corner State Badge

struct DeployedStateBadge: View {
    @Environment(\.colorScheme) private var colorScheme
    let agent: Agents.Agent
    let size: CGFloat
    let cutoutColor: Color

    private var glyphInk: Color {
        colorScheme == .dark ? Color(hex: 0x111113) : .white
    }

    var body: some View {
        let inset: CGFloat = 1.4
        let inner = max(size - inset * 2, 6)
        ZStack {
            Circle().fill(cutoutColor)
            switch agent.status {
            case .running, .planning:
                OrangeSpinnerGlyph(size: inner, lineWidth: 1.6)
            case .done:
                Circle()
                    .fill(Theme.greenRing)
                    .frame(width: inner, height: inner)
                Image(systemName: "checkmark")
                    .font(.system(size: inner * 0.56, weight: .bold))
                    .foregroundStyle(glyphInk)
            case .gate:
                Circle()
                    .fill(Theme.amber)
                    .frame(width: inner, height: inner)
                Image(systemName: "exclamationmark")
                    .font(.system(size: inner * 0.58, weight: .bold))
                    .foregroundStyle(glyphInk)
            case .failed where DeployedAgentsPresentation.isStopped(agent):
                Circle()
                    .fill(Theme.text3)
                    .frame(width: inner, height: inner)
                RoundedRectangle(cornerRadius: 1)
                    .fill(glyphInk)
                    .frame(width: inner * 0.36, height: inner * 0.36)
            case .failed:
                Circle()
                    .fill(Theme.red)
                    .frame(width: inner, height: inner)
                Image(systemName: "xmark")
                    .font(.system(size: inner * 0.54, weight: .bold))
                    .foregroundStyle(.white)
            }
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}

struct DeployedFoldAvatarWithBadge: View {
    let agent: Agents.Agent
    let profiles: [Settings.AgentProfile]
    let avatarSize: CGFloat
    let badgeSize: CGFloat
    let cutoutColor: Color

    var body: some View {
        let slot = avatarSize + 2
        let avatar = DeployedAgentsPresentation.foldAvatar(for: agent, profiles: profiles)
        ZStack(alignment: .topTrailing) {
            ChiefAvatar(avatar: avatar, size: avatarSize, isAnimated: agent.isActive)
                .frame(width: avatarSize, height: avatarSize)
                .frame(width: slot, height: slot, alignment: .topTrailing)
            DeployedStateBadge(agent: agent, size: badgeSize, cutoutColor: cutoutColor)
                .frame(width: slot, height: slot, alignment: .bottomLeading)
        }
        .frame(width: slot, height: slot)
        .accessibilityHidden(true)
    }
}

struct DeployedAvatarStack: View {
    let agents: [Agents.Agent]
    let profiles: [Settings.AgentProfile]
    let avatarSize: CGFloat
    let badgeSize: CGFloat
    let cutoutColor: Color

    var body: some View {
        let shown = Array(agents.prefix(3))
        let slot = avatarSize + 2
        let step = (avatarSize * 0.75).rounded()
        let totalWidth = slot + step * CGFloat(max(shown.count - 1, 0))
        ZStack(alignment: .leading) {
            ForEach(Array(shown.enumerated()), id: \.element.id) { idx, agent in
                DeployedFoldAvatarWithBadge(
                    agent: agent,
                    profiles: profiles,
                    avatarSize: avatarSize,
                    badgeSize: badgeSize,
                    cutoutColor: cutoutColor
                )
                .offset(x: CGFloat(idx) * step)
            }
        }
        .frame(width: totalWidth, height: slot, alignment: .leading)
        .accessibilityHidden(true)
    }
}

// MARK: - Top-Right Header Pill + Popover (Bot / Group Chats)

struct DeployedAgentsPill: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client

    let parentBotIds: [String]
    @State private var isOpen = false

    private var deployed: [Agents.Agent] {
        let matching = client.workspace.agents.agents.filter { agent in
            agent.isActiveInPanel && !agent.isBot
                && agent.parent.map { parentBotIds.contains($0) } == true
        }
        return DeployedAgentsPresentation.sorted(matching)
    }

    var body: some View {
        let agents = deployed
        if !agents.isEmpty {
            let summary = DeployedAgentsPresentation.pillSummary(for: agents)
            let pillSurface =
                isOpen ? Board.backgroundPrimaryDefault : Board.backgroundSecondaryDefault
            Button {
                isOpen.toggle()
            } label: {
                HStack(spacing: 8) {
                    DeployedAvatarStack(
                        agents: agents,
                        profiles: client.workspace.settings.agents,
                        avatarSize: 20,
                        badgeSize: 11,
                        cutoutColor: pillSurface
                    )
                    HStack(spacing: 5) {
                        Text(summary.label)
                            .type(13, .medium)
                            .foregroundStyle(Theme.text)
                        Text(verbatim: "\(summary.count)")
                            .type(13, .regular)
                            .foregroundStyle(Theme.text3)
                    }
                    .fixedSize()
                }
                .frame(height: 32)
                .padding(.leading, 7)
                .padding(.trailing, 11)
                .background(pillSurface, in: .capsule)
                .overlay(
                    Capsule().strokeBorder(
                        isOpen ? Board.borderButtonHover : Board.borderButtonDefault,
                        lineWidth: 1
                    )
                )
            }
            .buttonStyle(.plain)
            .accessibilityLabel(
                Text("Deployed agents, \(Text(summary.label)) \(summary.count)")
            )
            .popover(isPresented: $isOpen, attachmentAnchor: .rect(.bounds), arrowEdge: .top) {
                DeployedAgentsPopoverList(
                    agents: agents,
                    onSelect: { agent in
                        isOpen = false
                        app.agentPath = [.agent(agent.id)]
                    }
                )
                .presentationCompactAdaptation(.popover)
                .preferredColorScheme(client.colorScheme)
            }
        }
    }
}

struct DeployedAgentsPopoverList: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client

    let agents: [Agents.Agent]
    let onSelect: (Agents.Agent) -> Void

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 2) {
                ForEach(agents) { agent in
                    DeployedAgentPopoverRow(
                        agent: agent,
                        profiles: client.workspace.settings.agents,
                        onOpen: { onSelect(agent) },
                        onStop: { app.perform(.agents(.stop(agent: agent.id))) },
                        onDismiss: { app.perform(.agents(.dismiss(agent: agent.id))) }
                    )
                }
            }
            .padding(8)
        }
        .scrollIndicators(.hidden)
        .frame(width: 344)
        .frame(maxHeight: 312)
        .background(Board.backgroundPrimaryDefault)
    }
}

private struct DeployedAgentPopoverRow: View {
    let agent: Agents.Agent
    let profiles: [Settings.AgentProfile]
    let onOpen: () -> Void
    let onStop: () -> Void
    let onDismiss: () -> Void

    var body: some View {
        let title = DeployedAgentsPresentation.title(for: agent)
        let statusWord = DeployedAgentsPresentation.statusWord(for: agent)
        HStack(alignment: .top, spacing: 8) {
            Button(action: onOpen) {
                HStack(alignment: .top, spacing: 11) {
                    DeployedFoldAvatarWithBadge(
                        agent: agent,
                        profiles: profiles,
                        avatarSize: 24,
                        badgeSize: 12,
                        cutoutColor: Board.backgroundPrimaryDefault
                    )
                    .padding(.top, 1)

                    VStack(alignment: .leading, spacing: 3) {
                        Text(verbatim: title)
                            .type(13.5, .medium)
                            .foregroundStyle(Theme.text)
                            .lineLimit(1)
                        HStack(spacing: 10) {
                            Text(statusWord)
                                .type(12.5, .regular)
                                .foregroundStyle(Theme.text3)
                            if let finishedAt = agent.finishedAt {
                                Text(verbatim: agent.elapsed(now: finishedAt))
                                    .type(12.5, .regular)
                                    .foregroundStyle(Theme.text3)
                            } else {
                                Ticking { Text(verbatim: agent.elapsed(now: $0)) }
                                    .type(12.5, .regular)
                                    .foregroundStyle(Theme.text3)
                            }
                        }
                        .lineLimit(1)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .contentShape(.rect)
            }
            .buttonStyle(.plain)

            if agent.isActive {
                Button(action: onStop) {
                    Image(systemName: "stop.fill")
                        .font(.system(size: 10, weight: .semibold))
                        .foregroundStyle(Theme.text3)
                        .frame(width: 26, height: 26)
                        .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .padding(.top, 5)
                .accessibilityLabel(Text("Stop \(agent.name)"))
            } else {
                Button(action: onDismiss) {
                    Image(systemName: "xmark")
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(Theme.text3)
                        .frame(width: 26, height: 26)
                        .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .padding(.top, 5)
                .accessibilityLabel(Text("Close \(agent.name)"))
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 9)
        .background(.clear, in: .rect(cornerRadius: 10))
        .contextMenu {
            Button("Open chat", action: onOpen)
            if agent.isActive {
                Button("Stop", role: .destructive, action: onStop)
            } else {
                Button("Close", role: .destructive, action: onDismiss)
            }
        }
    }
}

// MARK: - Main Chat Bottom Agents Peek

struct AgentsPeek: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client

    var body: some View {
        let agents = DeployedAgentsPresentation.sorted(client.workspace.agents.ungroupedTopLevel)
        Button(action: open) {
            HStack(spacing: 10) {
                if agents.isEmpty {
                    Text("No agents deployed").foregroundStyle(Theme.muted)
                    Spacer()
                } else {
                    let summary = DeployedAgentsPresentation.pillSummary(for: agents)
                    DeployedAvatarStack(
                        agents: agents,
                        profiles: client.workspace.settings.agents,
                        avatarSize: 22,
                        badgeSize: 11,
                        cutoutColor: Theme.panel
                    )
                    HStack(spacing: 6) {
                        Text(summary.label)
                            .type(14.5, .medium)
                            .foregroundStyle(Theme.text)
                        Text(verbatim: "\(summary.count)")
                            .type(14.5, .regular)
                            .foregroundStyle(Theme.text3)
                    }
                    Spacer()
                }
                Icon("chevron-up", 16).foregroundStyle(Theme.muted)
            }
            .type(15, .semibold)
            .foregroundStyle(Theme.text)
            .frame(minHeight: 32)
            .padding(.top, 15)
            .padding(.horizontal, 16)
            .padding(.bottom, 5)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .background(alignment: .top) {
            UnevenRoundedRectangle(topLeadingRadius: 20, topTrailingRadius: 20)
                .fill(Theme.panel)
                .strokeBorder(Theme.line)
                .padding(.horizontal, -1)
                .padding(.bottom, -1)
                .ignoresSafeArea()
        }
        .overlay(alignment: .top) {
            Capsule().fill(Theme.lineStrong).frame(width: 36, height: 4).padding(.top, 6)
        }
        .gesture(
            DragGesture(minimumDistance: 12).onEnded { if $0.translation.height < -20 { open() } }
        )
        .accessibilityLabel(
            agents.isEmpty
                ? Text("Open Deployed agents")
                : Text("Open Deployed agents, \(Text("\(agents.count) agents"))")
        )
    }

    private func open() {
        app.agentPath = []
        app.agentsTab = .deployed
        app.sheet = .agents
    }
}
