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
        // Surface currently working members (Group Chief first) in the visible 3-avatar stack.
        let workingOrder = state.groupWorkingBots(group).map(\.id)
        for id in workingOrder.reversed() {
            if let idx = ordered.firstIndex(where: { $0.caseInsensitiveCompare(id) == .orderedSame }) {
                ordered.remove(at: idx)
            }
            ordered.insert(id, at: 0)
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
                let isWorking = agent.isActive
                let view: AnyView =
                    if agent.isBot {
                        if isWorking {
                            AnyView(
                                ZStack {
                                    Circle().fill(Theme.panel)
                                    OrangeSpinnerGlyph(size: size, lineWidth: 1.6)
                                    ChiefAvatar(
                                        avatar: agent.botAvatar, size: max(12, size * 0.72),
                                        isAnimated: true)
                                }
                                .frame(width: size, height: size))
                        } else {
                            AnyView(ChiefAvatar(avatar: agent.botAvatar, size: size))
                        }
                    } else {
                        AnyView(
                            DeployedAvatar(
                                agent: agent, profiles: profiles, size: size,
                                isAnimated: isWorking))
                    }
                add("agent-\(agent.id)", view)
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
