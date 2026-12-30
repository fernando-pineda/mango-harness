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
    @Environment(\.frozenNow) private var frozenNow
    let group: Agents.Group
    let size: CGFloat
    var overlapRatio: CGFloat = 0.28
    var listIndex: BotsListIndex? = nil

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
        let index = listIndex ?? BotsListIndex(state: state)
        let profiles = client.workspace.settings.agents
        var ordered: [String] = []
        if let chief = group.chief { ordered.append(chief) }
        for member in group.members
        where !ordered.contains(where: { $0.caseInsensitiveCompare(member) == .orderedSame }) {
            ordered.append(member)
        }
        // Surface currently working members (Group Chief first) in the visible 3-avatar stack.
        let groupBots = index.membersByGroupID[group.id] ?? state.groupMemberBots(group)
        let workingMembers = groupBots.filter { index.isBotWorking($0) }
        let workingOrder =
            (workingMembers.filter { group.matchesChief($0) }
                + workingMembers.filter { !group.matchesChief($0) })
            .map(\.id)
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
            if let agent = index.botsByID[member]
                ?? state.agents.first(where: {
                    $0.id == member || $0.profileId == member
                        || $0.name.compare(member, options: .caseInsensitive) == .orderedSame
                })
            {
                let isWorking = agent.isBot ? index.isBotWorking(agent) : agent.isActive
                let view: AnyView =
                    if agent.isBot {
                        AnyView(
                            BotAvatar(
                                avatar: agent.botAvatar,
                                size: size,
                                isAnimated: isWorking && frozenNow == nil,
                                isSleeping: !isWorking
                            )
                            .frame(width: size, height: size))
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
