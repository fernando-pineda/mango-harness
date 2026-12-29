import Foundation
import HarnessProtocol

public enum ComposerPicker {
    public enum Kind: Equatable, Sendable {
        case project
        case mention
        case command
    }

    public struct Trigger: Equatable, Sendable {
        public let kind: Kind
        public let query: String
        public let tokenStart: String.Index
    }

    public struct MentionCandidate: Equatable, Sendable, Identifiable {
        public enum Face: Equatable, Sendable {
            case profile(Settings.Avatar)
            case deployed(Agents.Avatar)
        }

        public let id: String
        public let name: String
        public let detail: String
        public let face: Face

        public init(id: String, name: String, detail: String, face: Face) {
            self.id = id
            self.name = name
            self.detail = detail
            self.face = face
        }
    }

    public static func botGroupMentions(
        members: [Agents.Agent], query: String, search: String
    ) -> [MentionCandidate] {
        let q = query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let s = search.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return members.compactMap { bot -> MentionCandidate? in
            let role = bot.bot?.role.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            let detail = role.isEmpty ? "#\(bot.folder)" : "\(role) · #\(bot.folder)"
            let lowerName = bot.name.lowercased()
            let lowerId = bot.id.lowercased()
            let lowerDetail = detail.lowercased()
            if !q.isEmpty, !lowerName.contains(q), !lowerId.contains(q) {
                return nil
            }
            if !s.isEmpty, !lowerName.contains(s), !lowerId.contains(s), !lowerDetail.contains(s) {
                return nil
            }
            return MentionCandidate(
                id: bot.id,
                name: bot.name,
                detail: detail,
                face: .profile(bot.botAvatar)
            )
        }
    }

    private static let openers: Set<Character> = ["(", "[", "{", "\"", "'"]

    public static func trigger(in draft: String) -> Trigger? {
        if let cmd = commandTrigger(in: draft) { return cmd }
        return tagTrigger(in: draft)
    }

    private static func commandTrigger(in draft: String) -> Trigger? {
        let trimmedLead = draft.drop(while: \.isWhitespace)
        guard trimmedLead.first == "/" else { return nil }
        let rest = trimmedLead.dropFirst()
        guard rest.allSatisfy(isCommandChar) else { return nil }
        return Trigger(
            kind: .command,
            query: String(rest).lowercased(),
            tokenStart: trimmedLead.startIndex)
    }

    private static func tagTrigger(in draft: String) -> Trigger? {
        guard !draft.isEmpty else { return nil }
        var cursor = draft.endIndex
        while cursor > draft.startIndex {
            let prev = draft.index(before: cursor)
            if isWordChar(draft[prev]) {
                cursor = prev
            } else {
                break
            }
        }
        guard cursor > draft.startIndex else { return nil }
        let prefixIndex = draft.index(before: cursor)
        let prefix = draft[prefixIndex]
        let kind: Kind
        switch prefix {
        case "#": kind = .project
        case "@": kind = .mention
        default: return nil
        }
        if prefixIndex > draft.startIndex {
            let before = draft[draft.index(before: prefixIndex)]
            guard before.isWhitespace || openers.contains(before) else { return nil }
        }
        let query = String(draft[cursor...])
        guard !query.hasSuffix(".") else { return nil }
        return Trigger(kind: kind, query: query.lowercased(), tokenStart: prefixIndex)
    }

    public static func insertProject(_ folder: String, in draft: String) -> String {
        guard let trig = trigger(in: draft), trig.kind == .project else {
            return ProjectTag.choose(folder, in: draft)
        }
        return "\(draft[..<trig.tokenStart])#\(folder) "
    }

    public static func insertMention(_ name: String, in draft: String) -> String {
        guard let trig = trigger(in: draft), trig.kind == .mention else {
            return draft.isEmpty ? "@\(name) " : "\(draft) @\(name) "
        }
        return "\(draft[..<trig.tokenStart])@\(name) "
    }

    public static func insertCommand(_ command: String, in draft: String) -> String {
        guard let trig = trigger(in: draft), trig.kind == .command else {
            return "/\(command) "
        }
        return "\(draft[..<trig.tokenStart])/\(command) "
    }

    public static func mentions(
        for query: String, search: String = "", in workspace: WorkspaceState
    ) -> [MentionCandidate] {
        var candidates: [MentionCandidate] = []
        var seen = Set<String>()
        for profile in workspace.settings.agents {
            let key = profile.name.lowercased()
            if seen.insert(key).inserted {
                let provider = Providers.displayLabel(for: profile.provider)
                candidates.append(
                    MentionCandidate(
                        id: "profile-\(profile.id)",
                        name: profile.name,
                        detail: provider,
                        face: .profile(profile.avatar)))
            }
        }
        for agent in workspace.agents.agents where agent.isActiveInPanel {
            let key = agent.name.lowercased()
            if seen.insert(key).inserted {
                let face: MentionCandidate.Face
                if agent.avatar.expression != nil, let fold = agent.avatar.foldAvatar {
                    face = .profile(fold)
                } else if let profileId = agent.profileId,
                    let profile = workspace.settings.agents.first(where: { $0.id == profileId })
                {
                    face = .profile(profile.avatar)
                } else if let fold = agent.avatar.foldAvatar {
                    face = .profile(fold)
                } else {
                    face = .deployed(agent.avatar)
                }
                candidates.append(
                    MentionCandidate(
                        id: "agent-\(agent.id)",
                        name: agent.name,
                        detail: agent.folder,
                        face: face))
            }
        }
        let needle = search.trimmingCharacters(in: .whitespaces).lowercased()
        let q = query.trimmingCharacters(in: .whitespaces).lowercased()
        return candidates
            .compactMap { item -> (Int, String, MentionCandidate)? in
                let lower = item.name.lowercased()
                let detail = item.detail.lowercased()
                if !needle.isEmpty, !lower.contains(needle), !detail.contains(needle) {
                    return nil
                }
                if q.isEmpty { return (0, lower, item) }
                if lower == q { return (0, lower, item) }
                if lower.hasPrefix(q) { return (1, lower, item) }
                if lower.contains(q) { return (2, lower, item) }
                if detail.contains(q) { return (3, lower, item) }
                return nil
            }
            .sorted { ($0.0, $0.1) < ($1.0, $1.1) }
            .map(\.2)
    }

    public static func commands(
        for providerId: String, query: String, search: String = "", in workspace: WorkspaceState
    ) -> [Providers.ProviderCommand] {
        let canonical = Providers.canonicalId(providerId)
        guard
            let provider = workspace.providers.providers.first(where: {
                Providers.canonicalId($0.id) == canonical
            })
        else { return [] }
        let q = query.trimmingCharacters(in: .whitespaces).lowercased()
        let needle = search.trimmingCharacters(in: .whitespaces).lowercased()
        return provider.commands
            .compactMap { cmd -> (Int, String, Providers.ProviderCommand)? in
                let lowerName = cmd.name.lowercased()
                let lowerDesc = cmd.description.lowercased()
                if !needle.isEmpty, !lowerName.contains(needle), !lowerDesc.contains(needle) {
                    return nil
                }
                if q.isEmpty { return (0, lowerName, cmd) }
                if lowerName == q { return (0, lowerName, cmd) }
                if lowerName.hasPrefix(q) { return (1, lowerName, cmd) }
                if lowerName.contains(q) { return (2, lowerName, cmd) }
                if lowerDesc.contains(q) { return (3, lowerName, cmd) }
                return nil
            }
            .sorted { ($0.0, $0.1) < ($1.0, $1.1) }
            .map(\.2)
    }

    private static func isWordChar(_ c: Character) -> Bool {
        c.isLetter || c.isNumber || c == "-" || c == "_" || c == "."
    }

    private static func isCommandChar(_ c: Character) -> Bool {
        isWordChar(c) || c == ":"
    }
}
