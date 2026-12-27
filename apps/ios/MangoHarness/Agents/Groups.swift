import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

struct WorkingLine: View {
    let name: String
    let activity: Chat.ChiefActivity?

    var body: some View {
        Text(workingLabel(name: name, activity: activity))
            .type(12.5, .medium)
            .foregroundStyle(Theme.text2)
            .lineLimit(1)
    }
}

private struct StackEntry: Identifiable {
    let id: String
    let avatar: AnyView
}

struct GroupStack: View {
    @Environment(SyncClient.self) private var client
    let group: Agents.Group
    let size: CGFloat
    var overlapRatio: CGFloat = 0.28

    var body: some View {
        let entries = stackEntries()
        HStack(spacing: -size * overlapRatio) {
            if entries.isEmpty {
                ChiefAvatar(avatar: client.workspace.settings.chief.avatar, size: size)
            } else {
                ForEach(entries) { entry in entry.avatar }
            }
        }
        .fixedSize()
    }

    private func stackEntries() -> [StackEntry] {
        let state = client.workspace.agents
        let profiles = client.workspace.settings.agents
        var ordered: [String] = []
        if let chief = group.chief { ordered.append(chief) }
        for member in group.members
        where !ordered.contains(where: { $0.caseInsensitiveCompare(member) == .orderedSame }) {
            ordered.append(member)
        }
        var entries: [StackEntry] = []
        var seen = Set<String>()
        func add(_ id: String, _ avatar: AnyView) {
            if entries.count < 3, seen.insert(id).inserted {
                entries.append(StackEntry(id: id, avatar: avatar))
            }
        }
        for member in ordered {
            if entries.count >= 3 { break }
            if let agent = state.agents.first(where: {
                $0.id == member || $0.profileId == member
                    || $0.name.compare(member, options: .caseInsensitive) == .orderedSame
            }) {
                add(
                    "agent-\(agent.id)",
                    agent.isBot
                        ? AnyView(ChiefAvatar(avatar: agent.botAvatar, size: size))
                        : AnyView(DeployedAvatar(agent: agent, profiles: profiles, size: size)))
            } else if let profile = profiles.first(where: {
                $0.id == member || $0.name.compare(member, options: .caseInsensitive) == .orderedSame
            }) {
                add("profile-\(profile.id)", AnyView(ChiefAvatar(avatar: profile.avatar, size: size)))
            }
        }
        for agent in state.groupAgents(group) where agent.parent == nil {
            if entries.count >= 3 { break }
            add(
                "agent-\(agent.id)",
                AnyView(DeployedAvatar(agent: agent, profiles: profiles, size: size)))
        }
        return entries
    }
}

struct GroupRow: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    let group: Agents.Group
    let onEdit: () -> Void

    var body: some View {
        let state = client.workspace.agents
        let profiles = client.workspace.settings.agents
        let agents = GroupRoster.agents(in: group, of: state)
        let chief = GroupRoster.chiefName(for: group, state: state, profiles: profiles)
        let expanded = app.expandedGroups.contains(group.id)
        let live = GroupRoster.liveAgent(in: group, of: state)
        let names = group.members
            .filter { member in group.chief.map { $0 != member } ?? true }
            .map { GroupRoster.memberName($0, state: state, profiles: profiles) }
            .joined(separator: " · ")
        let avatarColumnWidth = max(
            46,
            ceil(
                GroupAvatarStackMetrics.totalWidth(
                    memberCount: GroupAvatarStackMetrics.maxVisible,
                    itemSize: 22,
                    overlapRatio: 0.48)))
        VStack(spacing: 0) {
            HStack(spacing: 12) {
                GroupStack(group: group, size: 22, overlapRatio: 0.48)
                    .frame(width: avatarColumnWidth, alignment: .leading)
                VStack(alignment: .leading, spacing: 1) {
                    HStack(spacing: 7) {
                        Text(group.name).type(16, .bold).foregroundStyle(Theme.text).lineLimit(1)
                        if !agents.isEmpty {
                            Button {
                                app.expandedGroups.formSymmetricDifference([group.id])
                            } label: {
                                HStack(spacing: 3) {
                                    Icon("disclosure", 9)
                                        .rotationEffect(.degrees(expanded ? 90 : 0))
                                    Text(verbatim: "\(agents.count)").mono(11.5)
                                }
                                .foregroundStyle(Theme.muted)
                                .fixedSize()
                                .contentShape(.rect.inset(by: -12))
                            }
                            .buttonStyle(.plain)
                            .accessibilityLabel(
                                expanded ? "Hide group agents" : "Show group agents")
                        }
                        Spacer(minLength: 0)
                        Ticking(every: 60) { now in
                            Moment.ago(group.updatedAt, now: now, isShort: true)
                        }
                        .mono(11.5)
                        .foregroundStyle(Theme.muted)
                        .fixedSize()
                    }
                    .frame(minHeight: 22)
                    HStack(spacing: 6) {
                        let chiefText =
                            if let chief {
                                Text("Group Chief · \(chief)")
                            } else {
                                Text("No Group Chief")
                            }
                        chiefText
                            .type(13, .semibold)
                            .foregroundStyle(chief == nil ? Theme.muted : Theme.blue)
                            .lineLimit(1)
                            .fixedSize()
                        if !names.isEmpty {
                            Text(verbatim: "·").type(13).foregroundStyle(Theme.muted)
                            Text(names).type(13).foregroundStyle(Theme.text2).lineLimit(1)
                        }
                    }
                    .frame(minHeight: 19)
                    if let live {
                        WorkingLine(name: live.name, activity: live.activity)
                            .frame(minHeight: 19)
                    } else {
                        snippet(chief: client.workspace.settings.chief)
                            .type(12.5)
                            .foregroundStyle(Theme.text3)
                            .lineLimit(1)
                            .frame(minHeight: 19)
                    }
                }
            }
            .padding(.vertical, 9)
            .padding(.leading, 14)
            .padding(.trailing, 16)
            .contentShape(.rect)
            .onTapGesture { app.agentPath = [.group(group.id)] }
            .accessibilityElement(children: .combine)
            .accessibilityAddTraits(.isButton)
            .accessibilityAction { app.agentPath = [.group(group.id)] }
            if expanded {
                VStack(spacing: 0) {
                    ForEach(agents) { agent in GroupAgentRow(agent: agent) }
                }
                .padding(.leading, 42)
                .padding(.bottom, 4)
            }
        }
        .animation(.easeOut(duration: 0.18), value: expanded)
        .contextMenu {
            Button("Open group chat") { app.agentPath = [.group(group.id)] }
            Button("Edit group") { onEdit() }
            Button("Delete group", role: .destructive) {
                app.perform(.agents(.removeGroup(id: group.id)), done: "Group removed")
            }
        }
    }

    private func snippet(chief: Settings.Chief) -> Text {
        let count = Text("\(group.members.count) agents")
        guard let last = group.messages.last else { return count }
        let who: Text =
            switch last.sender {
            case .owner: Text("You")
            case .chief: Text(verbatim: chief.displayName)
            case .agent(_, let name, _, _): Text(verbatim: name)
            }
        let first = last.text.split(separator: "\n").first.map(String.init) ?? ""
        return count + Text(verbatim: " · ") + who + Text(verbatim: ": \(first)")
    }
}

struct GroupAgentRow: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    let agent: Agents.Agent

    var body: some View {
        HStack(spacing: 10) {
            AvatarWithStatus(
                agent: agent, profiles: client.workspace.settings.agents, size: 24)
            VStack(alignment: .leading, spacing: 0) {
                HStack(spacing: 8) {
                    Text(agent.name).type(14.5, .semibold).foregroundStyle(Theme.text)
                    FolderChip(folder: agent.folder)
                    Spacer(minLength: 0)
                    ElapsedText(agent: agent)
                }
                .frame(minHeight: 22)
                Text(agent.task).type(13.5).foregroundStyle(Theme.text2).lineLimit(1)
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

struct GroupEditor: Identifiable {
    let id = UUID()
    var draft: GroupDraft
}
