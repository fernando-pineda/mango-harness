import Foundation
import HarnessProtocol

public enum GroupDraftProblem: Equatable, Sendable {
    case name, chief
}

public struct GroupDraft: Equatable, Sendable {
    public var id: String?
    public var name: String
    public var rules: String
    public var project: String?
    public var members: Set<String>
    public var chief: String?

    public init(
        id: String? = nil, name: String = "", rules: String = "", project: String? = nil,
        members: Set<String> = [], chief: String? = nil
    ) {
        self.id = id
        self.name = name
        self.rules = rules
        self.project = project
        self.members = members
        self.chief = chief
    }

    public init(group: Agents.Group) {
        self.init(
            id: group.id, name: group.name, rules: group.rules, project: group.project,
            members: Set(group.members),
            chief: group.chief.flatMap { group.members.contains($0) ? $0 : nil })
    }

    public mutating func toggleMember(_ id: String) {
        if members.contains(id) {
            members.remove(id)
            if chief == id { chief = nil }
        } else {
            members.insert(id)
        }
    }

    public mutating func setChief(_ id: String) {
        if members.contains(id) { chief = id }
    }

    public var trimmedName: String {
        name.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    public var hasValidChief: Bool {
        chief.map { members.contains($0) } ?? false
    }

    public var problem: GroupDraftProblem? {
        if trimmedName.isEmpty { return .name }
        if !hasValidChief { return .chief }
        return nil
    }

    public var trimmedRules: String {
        rules.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    public var command: Agents.Command? {
        guard problem == nil, let chief else { return nil }
        return .upsertGroup(
            id: id, name: trimmedName, rules: trimmedRules, project: project,
            members: members.sorted(), chief: chief)
    }
}

public struct GroupCandidate: Identifiable, Equatable, Sendable {
    public let id: String
    public let name: String
    public let detail: String
    public let isProfile: Bool
}

public enum GroupRoster {
    public static func memberName(
        _ id: String, state: Agents.State, profiles: [Settings.AgentProfile]
    ) -> String {
        if let agent = state.agents.first(where: {
            $0.id == id || $0.profileId == id
                || $0.name.compare(id, options: .caseInsensitive) == .orderedSame
        }) {
            return agent.name
        }
        if let profile = profiles.first(where: {
            $0.id == id || $0.name.compare(id, options: .caseInsensitive) == .orderedSame
        }) {
            return profile.name
        }
        return id
    }

    public static func chiefName(
        for group: Agents.Group, state: Agents.State, profiles: [Settings.AgentProfile]
    ) -> String? {
        group.chief.map { memberName($0, state: state, profiles: profiles) }
    }

    public static func agents(in group: Agents.Group, of state: Agents.State) -> [Agents.Agent] {
        let found = state.groupAgents(group).filter { $0.parent == nil }
        var ordered: [Agents.Agent] = []
        if let chief = state.groupChief(for: group),
            found.contains(where: { $0.id == chief.id })
        {
            ordered.append(chief)
        }
        for agent in found where !ordered.contains(where: { $0.id == agent.id }) {
            ordered.append(agent)
        }
        return ordered
    }

    public static func liveAgent(
        in group: Agents.Group, of state: Agents.State
    ) -> Agents.Agent? {
        let found = agents(in: group, of: state)
        return found.first { state.agentIsGroupChief($0, group) && $0.isActive }
            ?? found.first(where: \.isActive)
    }

    public static func matches(
        query: String, group: Agents.Group, state: Agents.State,
        profiles: [Settings.AgentProfile]
    ) -> Bool {
        let q = query.trimmingCharacters(in: .whitespacesAndNewlines)
        if q.isEmpty { return true }
        if group.name.localizedCaseInsensitiveContains(q) { return true }
        if group.chief.map({
            memberName($0, state: state, profiles: profiles)
                .localizedCaseInsensitiveContains(q)
        }) == true { return true }
        if group.members.contains(where: { member in
            member.localizedCaseInsensitiveContains(q)
                || memberName(member, state: state, profiles: profiles)
                    .localizedCaseInsensitiveContains(q)
        }) { return true }
        return state.groupAgents(group).contains { agent in
            agent.parent == nil
                && "\(agent.name) \(agent.folder) \(agent.task)".localizedCaseInsensitiveContains(q)
        }
    }

    public static func groups(
        _ groups: [Agents.Group], query: String, state: Agents.State,
        profiles: [Settings.AgentProfile]
    ) -> [Agents.Group] {
        groups.filter { matches(query: query, group: $0, state: state, profiles: profiles) }
    }

    public static func candidates(
        state: Agents.State, profiles: [Settings.AgentProfile]
    ) -> [GroupCandidate] {
        _ = state
        var seen = Set<String>()
        var list: [GroupCandidate] = []
        for profile in profiles where seen.insert(profile.id).inserted {
            list.append(
                GroupCandidate(
                    id: profile.id, name: profile.name, detail: profile.provider,
                    isProfile: true))
        }
        return list
    }
}

public enum GroupAvatarStackMetrics {
    public static let maxVisible = 3

    public static func totalWidth(
        memberCount: Int, itemSize: Double, overlapRatio: Double
    ) -> Double {
        let count = max(1, min(memberCount, maxVisible))
        let step = itemSize * (1.0 - overlapRatio)
        return itemSize + step * Double(count - 1)
    }
}

public enum ChatScrollStickiness {
    public static func distanceFromBottom(
        contentHeight: Double,
        contentInsetBottom: Double,
        offsetY: Double,
        containerHeight: Double
    ) -> Double {
        guard
            contentHeight.isFinite,
            contentInsetBottom.isFinite,
            offsetY.isFinite,
            containerHeight.isFinite,
            containerHeight > 0,
            contentHeight >= 0
        else { return .infinity }
        let maxY = contentHeight + contentInsetBottom
        if maxY <= containerHeight { return 0 }
        let visibleBottom = offsetY + containerHeight
        return max(0, maxY - visibleBottom)
    }

    public static func isNearBottom(
        contentHeight: Double,
        contentInsetBottom: Double,
        offsetY: Double,
        containerHeight: Double,
        threshold: Double = 64
    ) -> Bool {
        guard
            contentHeight.isFinite,
            contentInsetBottom.isFinite,
            offsetY.isFinite,
            containerHeight.isFinite,
            containerHeight > 0,
            contentHeight >= 0
        else { return false }
        let maxY = contentHeight + contentInsetBottom
        if maxY <= containerHeight + 16 { return true }
        let visibleBottom = offsetY + containerHeight
        return (maxY - visibleBottom) <= threshold
    }

    public static func shouldReanchor(
        previousContainerHeight: Double,
        containerHeight: Double,
        previousContentHeight: Double,
        contentHeight: Double,
        isPinnedToBottom: Bool,
        isUserScrolling: Bool
    ) -> Bool {
        guard
            isPinnedToBottom,
            !isUserScrolling,
            containerHeight.isFinite,
            contentHeight.isFinite,
            containerHeight > 0,
            contentHeight > 0
        else { return false }
        let containerChanged =
            previousContainerHeight > 0 && abs(containerHeight - previousContainerHeight) > 1
        let grew = previousContentHeight > 0 && contentHeight > previousContentHeight + 2
        return containerChanged || grew
    }

    public static func shouldReanchor(
        previousContainerHeight: Double,
        containerHeight: Double,
        previousContentHeight: Double,
        contentHeight: Double,
        distanceFromBottom: Double,
        isPinnedToBottom: Bool,
        isUserScrolling: Bool,
        isLoadingOlder: Bool = false
    ) -> Bool {
        guard
            isPinnedToBottom,
            !isUserScrolling,
            !isLoadingOlder,
            distanceFromBottom.isFinite,
            containerHeight.isFinite,
            contentHeight.isFinite,
            containerHeight > 0,
            contentHeight > 0
        else { return false }
        // Already settled at the bottom edge: avoid redundant geometry-feedback scrolls.
        if distanceFromBottom <= 2 { return false }
        // Any unexpected drift away from bottom while pinned (including jump-to-top) must reanchor.
        if distanceFromBottom > 4 { return true }
        return shouldReanchor(
            previousContainerHeight: previousContainerHeight,
            containerHeight: containerHeight,
            previousContentHeight: previousContentHeight,
            contentHeight: contentHeight,
            isPinnedToBottom: isPinnedToBottom,
            isUserScrolling: isUserScrolling)
    }
}

public enum BotFormatting {
    public static func folderTag(_ raw: String) -> String? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        let stripped =
            trimmed.hasPrefix("#")
            ? String(trimmed.dropFirst()).trimmingCharacters(in: .whitespacesAndNewlines)
            : trimmed
        guard !stripped.isEmpty else { return nil }
        return "#\(stripped)"
    }

    public static func memberSubtitle(role: String?, folder: String) -> String {
        let cleanRole = (role ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        let tag = folderTag(folder) ?? ""
        return [cleanRole, tag].filter { !$0.isEmpty }.joined(separator: " · ")
    }
}
