import Foundation
import HarnessProtocol

public enum AgentNoticePresentation: Sendable {
    public enum Kind: Sendable, Equatable {
        case done, failed, running, message
    }

    private static let defaultColor = "#f8c48d"

    public static func kind(for status: Agents.RunStatus) -> Kind {
        switch status {
        case .done: return .done
        case .failed: return .failed
        case .running: return .running
        }
    }

    public static func displayName(for notice: Agents.AgentCompletionNotice) -> String {
        let trimmed = notice.agentName.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmed.isEmpty {
            return trimmed
        }
        return notice.task
            .split(whereSeparator: \.isNewline)
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .first(where: { !$0.isEmpty }) ?? ""
    }

    public static func sentence(kind: Kind, name: String, lang: String) -> String {
        let clean = name.trimmingCharacters(in: .whitespacesAndNewlines)
        let isEs = lang.lowercased().hasPrefix("es")
        switch kind {
        case .done:
            if isEs {
                return clean.isEmpty ? "La tarea está lista" : "La tarea \(clean) está lista"
            }
            return clean.isEmpty ? "Task is done" : "Task \(clean) is done"
        case .failed:
            if isEs {
                return clean.isEmpty ? "La tarea falló" : "La tarea \(clean) falló"
            }
            return clean.isEmpty ? "Task failed" : "Task \(clean) failed"
        case .running:
            if isEs {
                return clean.isEmpty ? "La tarea está en curso" : "La tarea \(clean) está en curso"
            }
            return clean.isEmpty ? "Task is running" : "Task \(clean) is running"
        case .message:
            if isEs {
                return clean.isEmpty
                    ? "La tarea envió un mensaje"
                    : "La tarea \(clean) envió un mensaje"
            }
            return clean.isEmpty ? "Task sent a message" : "Task \(clean) sent a message"
        }
    }

    public static func sentence(for notice: Agents.AgentCompletionNotice, lang: String) -> String {
        sentence(kind: kind(for: notice.status), name: displayName(for: notice), lang: lang)
    }

    public static func foldAvatar(
        for notice: Agents.AgentCompletionNotice,
        agents: [Agents.Agent],
        profiles: [Settings.AgentProfile]
    ) -> Settings.Avatar {
        if let agent = agents.first(where: { $0.id == notice.agentId }) {
            if agent.avatar.expression != nil, let fold = agent.avatar.foldAvatar {
                return withDefaultColor(fold)
            }
            if let profileId = agent.profileId,
                let found = profiles.first(where: { $0.id == profileId })
            {
                return found.avatar
            }
            if let fold = agent.avatar.foldAvatar {
                return withDefaultColor(fold)
            }
            if let found = profiles.first(where: {
                $0.name.compare(agent.name, options: .caseInsensitive) == .orderedSame
            }) {
                return found.avatar
            }
            let trimmedExpression = agent.avatar.expression?.trimmingCharacters(
                in: .whitespacesAndNewlines)
            let exprOrNeutral =
                (trimmedExpression?.isEmpty == false) ? trimmedExpression! : "neutral"
            let canonicalShape = Agents.Avatar.canonicalFoldShape(agent.avatar.shape)
            let colorOrDefault = resolvedColor(agent.avatar.color)
            return Settings.Avatar(
                expression: exprOrNeutral,
                shape: canonicalShape ?? "pocket",
                color: colorOrDefault
            )
        }
        let trimmedNoticeName = notice.agentName.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmedNoticeName.isEmpty,
            let found = profiles.first(where: {
                $0.name.compare(trimmedNoticeName, options: .caseInsensitive) == .orderedSame
            })
        {
            return found.avatar
        }
        return Settings.Avatar(expression: "neutral", shape: "pocket", color: defaultColor)
    }

    private static func resolvedColor(_ raw: String) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? defaultColor : trimmed
    }

    private static func withDefaultColor(_ avatar: Settings.Avatar) -> Settings.Avatar {
        Settings.Avatar(
            expression: avatar.expression,
            shape: avatar.shape,
            color: resolvedColor(avatar.color)
        )
    }
}
