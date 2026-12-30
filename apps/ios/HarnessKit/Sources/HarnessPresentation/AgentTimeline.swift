import Foundation
import HarnessProtocol

public struct AgentChatLine: Sendable, Equatable, Identifiable {
    public let id: String
    public let sender: Agents.MessageSender
    public let text: String
    public let attachments: [Chat.Attachment]
    public let error: String?
    public let scheduledRun: Agents.ScheduledRunNotice?
    public let agentCompletion: Agents.AgentCompletionNotice?

    public init(
        id: String,
        sender: Agents.MessageSender,
        text: String,
        attachments: [Chat.Attachment] = [],
        error: String? = nil,
        scheduledRun: Agents.ScheduledRunNotice? = nil,
        agentCompletion: Agents.AgentCompletionNotice? = nil
    ) {
        self.id = id
        self.sender = sender
        self.text = text
        self.attachments = attachments
        self.error = error
        self.scheduledRun = scheduledRun
        self.agentCompletion = agentCompletion
    }

    public var copyText: String {
        if !text.isEmpty { return text }
        if let error, !error.isEmpty { return error }
        return attachments.map(\.name).joined(separator: ", ")
    }
}

public enum EffectiveToolStatus: Sendable, Equatable {
    case running
    case done
    case failed
}

public enum AgentActivityItem: Sendable, Equatable, Identifiable {
    case thinking(AgentThinkingSegment)
    case toolCall(AgentToolCall)

    public var id: String {
        switch self {
        case .thinking(let segment): "thinking-\(segment.id)"
        case .toolCall(let toolCall): "tool-\(toolCall.id)"
        }
    }

    public var rawID: String {
        switch self {
        case .thinking(let segment): segment.id
        case .toolCall(let toolCall): toolCall.id
        }
    }

    public var rawAnchor: String? {
        switch self {
        case .thinking(let segment): segment.afterMessage
        case .toolCall(let toolCall): toolCall.afterMessage
        }
    }

    public var startedAt: Int {
        switch self {
        case .thinking(let segment): segment.startedAt
        case .toolCall(let toolCall): toolCall.startedAt
        }
    }

    public var finishedAt: Int? {
        switch self {
        case .thinking(let segment): segment.finishedAt
        case .toolCall(let toolCall): toolCall.finishedAt
        }
    }

    public func isLive(agentStatus: Agents.Status) -> Bool {
        switch self {
        case .thinking(let segment):
            AgentTimeline.effectiveThinkingActive(segment.active, agentStatus: agentStatus)
        case .toolCall(let toolCall):
            AgentTimeline.effectiveToolStatus(toolCall.status, agentStatus: agentStatus) == .running
        }
    }
}

public enum ActivityGroupGlyph: Sendable, Equatable {
    case running
    case activeThinking
    case failed
    case done
    case settledThinking
}

public struct AgentActivityGroup: Sendable, Equatable, Identifiable {
    public let id: String
    public let items: [AgentActivityItem]
    public let toolCount: Int
    public let thinkingCount: Int
    public let runningToolCount: Int
    public let failedToolCount: Int
    public let doneToolCount: Int
    public let activeThinkingCount: Int

    public init(
        id: String,
        items: [AgentActivityItem],
        toolCount: Int,
        thinkingCount: Int,
        runningToolCount: Int,
        failedToolCount: Int,
        doneToolCount: Int,
        activeThinkingCount: Int
    ) {
        self.id = id
        self.items = items
        self.toolCount = toolCount
        self.thinkingCount = thinkingCount
        self.runningToolCount = runningToolCount
        self.failedToolCount = failedToolCount
        self.doneToolCount = doneToolCount
        self.activeThinkingCount = activeThinkingCount
    }

    public var liveCount: Int { runningToolCount + activeThinkingCount }
    public var settledCount: Int { max(0, items.count - liveCount) }
    public var isActive: Bool { liveCount > 0 }

    public var glyph: ActivityGroupGlyph {
        if runningToolCount > 0 { return .running }
        if activeThinkingCount > 0 { return .activeThinking }
        if failedToolCount > 0 { return .failed }
        if toolCount > 0 { return .done }
        return .settledThinking
    }

    public var allToolsRunningWithoutFailure: Bool {
        toolCount > 0 && runningToolCount == toolCount && failedToolCount == 0
    }

    public func effectiveExpanded(override: Bool?) -> Bool {
        override ?? (isActive && settledCount == 0)
    }

    public func showsPinnedLive(effectiveExpanded: Bool) -> Bool {
        !effectiveExpanded && isActive && settledCount > 0
    }

    public func liveItems(agentStatus: Agents.Status) -> [AgentActivityItem] {
        items.filter { $0.isLive(agentStatus: agentStatus) }
    }

    public func durationMs(nowMs: Int, agentStatus: Agents.Status) -> Int? {
        var intervals: [(start: Int, end: Int)] = []
        intervals.reserveCapacity(items.count)
        for item in items {
            let start = item.startedAt
            guard start > 0 else { continue }
            if item.isLive(agentStatus: agentStatus) {
                intervals.append((start: start, end: max(start, nowMs)))
            } else if let fin = item.finishedAt, fin > start {
                intervals.append((start: start, end: fin))
            }
        }
        guard !intervals.isEmpty else { return nil }
        intervals.sort { lhs, rhs in
            if lhs.start != rhs.start { return lhs.start < rhs.start }
            return lhs.end < rhs.end
        }
        var curStart = intervals[0].start
        var curEnd = intervals[0].end
        var total = 0
        for interval in intervals.dropFirst() {
            if interval.start <= curEnd {
                curEnd = max(curEnd, interval.end)
            } else {
                total += curEnd - curStart
                curStart = interval.start
                curEnd = interval.end
            }
        }
        total += curEnd - curStart
        if !isActive && total == 0 { return nil }
        return total
    }
}

public enum AgentTimelineEntry: Sendable, Equatable, Identifiable {
    case message(AgentChatLine)
    case thinking(AgentThinkingSegment)
    case toolCall(AgentToolCall)
    case activityGroup(AgentActivityGroup)

    public var isMessage: Bool {
        if case .message = self { true } else { false }
    }

    public var id: String {
        switch self {
        case .message(let line): line.id
        case .thinking(let segment): "thinking-\(segment.id)"
        case .toolCall(let toolCall): "tool-\(toolCall.id)"
        case .activityGroup(let group): "group-\(group.id)"
        }
    }
}

public enum AgentTimeline {
    private static let posixLocale = Locale(identifier: "en_US_POSIX")

    private struct PendingItem {
        let startedAt: Int
        let kindOrder: Int
        let index: Int
        let item: AgentActivityItem
    }

    public static func effectiveToolStatus(
        _ status: ToolCallStatus, agentStatus: Agents.Status
    ) -> EffectiveToolStatus {
        let isAgentActive = agentStatus == .planning || agentStatus == .running
        if status == .running && isAgentActive { return .running }
        if status == .failed || (status == .running && agentStatus == .failed) { return .failed }
        return .done
    }

    public static func effectiveThinkingActive(_ active: Bool, agentStatus: Agents.Status) -> Bool {
        active && (agentStatus == .planning || agentStatus == .running)
    }

    public static func noteRepeatsAnswer(_ note: String, in answer: String) -> Bool {
        let trimmedNote = note.trimmingCharacters(in: .whitespacesAndNewlines)
        let trimmedAnswer = answer.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedNote.isEmpty, !trimmedAnswer.isEmpty else { return false }
        var clean = trimmedNote
        while true {
            let trimmed = clean.trimmingCharacters(in: .whitespacesAndNewlines)
            if trimmed.hasSuffix("...") {
                clean = String(trimmed.dropLast(3))
            } else if trimmed.hasSuffix("\u{2026}") {
                clean = String(trimmed.dropLast(1))
            } else {
                clean = trimmed
                break
            }
        }
        return !clean.isEmpty && trimmedAnswer.hasPrefix(clean)
    }

    public static func buildLines(
        for agent: Agents.Agent, showTaskFallback: Bool
    ) -> [AgentChatLine] {
        var lines: [AgentChatLine] = []
        if showTaskFallback {
            let taskInMessages: Bool = {
                guard let first = agent.messages.first else { return false }
                let isLeader = first.sender == .chief || first.sender == .owner
                let nearStart = abs(first.at - agent.startedAt) <= 1000
                return isLeader && (nearStart || noteRepeatsAnswer(agent.task, in: first.text))
            }()
            if !agent.task.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
                !taskInMessages
            {
                lines.append(
                    AgentChatLine(
                        id: "task-0",
                        sender: .chief,
                        text: agent.task,
                        attachments: [],
                        error: nil,
                        scheduledRun: nil,
                        agentCompletion: nil))
            }
        }
        for message in agent.messages {
            lines.append(
                AgentChatLine(
                    id: message.id,
                    sender: message.sender,
                    text: message.text,
                    attachments: message.attachments,
                    error: message.error,
                    scheduledRun: message.scheduledRun,
                    agentCompletion: message.agentCompletion))
        }
        if showTaskFallback {
            let hasAgentMessage = agent.messages.contains { $0.sender == .agent }
            if !agent.answer.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
                !hasAgentMessage
            {
                lines.append(
                    AgentChatLine(
                        id: "task-1",
                        sender: .agent,
                        text: agent.answer,
                        attachments: [],
                        error: nil,
                        scheduledRun: nil,
                        agentCompletion: nil))
            }
            if agent.messages.isEmpty, case .task(let note) = agent.inspector {
                let trimmed = note.trimmingCharacters(in: .whitespacesAndNewlines)
                if !trimmed.isEmpty, !noteRepeatsAnswer(trimmed, in: agent.answer) {
                    lines.append(
                        AgentChatLine(
                            id: "task-note",
                            sender: .agent,
                            text: agent.status == .failed ? "" : trimmed,
                            attachments: [],
                            error: agent.status == .failed ? trimmed : nil,
                            scheduledRun: nil,
                            agentCompletion: nil))
                }
            }
        }
        return lines
    }

    public static func build(
        lines: [AgentChatLine],
        messageIDs: Set<String>,
        activity: AgentActivityResponse?,
        agentStatus: Agents.Status
    ) -> [AgentTimelineEntry] {
        guard let activity, !activity.thinking.isEmpty || !activity.toolCalls.isEmpty else {
            return lines.map { .message($0) }
        }

        var head: [PendingItem] = []
        var byMessage: [String: [PendingItem]] = [:]

        for (idx, segment) in activity.thinking.enumerated() {
            let pending = PendingItem(
                startedAt: segment.startedAt,
                kindOrder: 0,
                index: idx,
                item: .thinking(segment))
            if let mid = segment.afterMessage, messageIDs.contains(mid) {
                byMessage[mid, default: []].append(pending)
            } else {
                head.append(pending)
            }
        }
        for (idx, toolCall) in activity.toolCalls.enumerated() {
            let pending = PendingItem(
                startedAt: toolCall.startedAt,
                kindOrder: 1,
                index: idx,
                item: .toolCall(toolCall))
            if let mid = toolCall.afterMessage, messageIDs.contains(mid) {
                byMessage[mid, default: []].append(pending)
            } else {
                head.append(pending)
            }
        }

        let sortPending: (PendingItem, PendingItem) -> Bool = { lhs, rhs in
            if lhs.startedAt != rhs.startedAt { return lhs.startedAt < rhs.startedAt }
            if lhs.kindOrder != rhs.kindOrder { return lhs.kindOrder < rhs.kindOrder }
            return lhs.index < rhs.index
        }
        head.sort(by: sortPending)

        var out: [AgentTimelineEntry] = []
        out.reserveCapacity(lines.count + activity.thinking.count + activity.toolCalls.count)
        let firstIsTask = lines.first?.id == "task-0"
        if firstIsTask, let first = lines.first {
            out.append(.message(first))
        }
        appendActivityRuns(head, agentStatus: agentStatus, into: &out)
        for (idx, line) in lines.enumerated() {
            if idx == 0 && firstIsTask { continue }
            out.append(.message(line))
            if var attached = byMessage[line.id] {
                attached.sort(by: sortPending)
                appendActivityRuns(attached, agentStatus: agentStatus, into: &out)
            }
        }
        return out
    }

    public static func formatDuration(_ ms: Int) -> String {
        let clamped = max(0, ms)
        if clamped < 10_000 {
            return String(format: "%.1fs", locale: posixLocale, Double(clamped) / 1000.0)
        }
        let secs = clamped / 1000
        if secs < 60 {
            return "\(secs)s"
        }
        return String(format: "%dm %02ds", locale: posixLocale, secs / 60, secs % 60)
    }

    private static func appendActivityRuns(
        _ pending: [PendingItem],
        agentStatus: Agents.Status,
        into out: inout [AgentTimelineEntry]
    ) {
        var idx = 0
        while idx < pending.count {
            let anchor = pending[idx].item.rawAnchor
            var end = idx + 1
            while end < pending.count && pending[end].item.rawAnchor == anchor {
                end += 1
            }
            if end - idx == 1 {
                switch pending[idx].item {
                case .thinking(let segment):
                    out.append(.thinking(segment))
                case .toolCall(let toolCall):
                    out.append(.toolCall(toolCall))
                }
            } else {
                let items = pending[idx..<end].map(\.item)
                let first = items[0]
                let firstKind: String
                switch first {
                case .thinking: firstKind = "t"
                case .toolCall: firstKind = "c"
                }
                let groupID: String
                if let anchor {
                    groupID = "grp:\(anchor.utf8.count):\(anchor):\(firstKind):\(first.rawID)"
                } else {
                    groupID = "grp:-:\(firstKind):\(first.rawID)"
                }
                var toolCount = 0
                var thinkingCount = 0
                var runningToolCount = 0
                var failedToolCount = 0
                var doneToolCount = 0
                var activeThinkingCount = 0
                for item in items {
                    switch item {
                    case .thinking(let segment):
                        thinkingCount += 1
                        if effectiveThinkingActive(segment.active, agentStatus: agentStatus) {
                            activeThinkingCount += 1
                        }
                    case .toolCall(let toolCall):
                        toolCount += 1
                        switch effectiveToolStatus(toolCall.status, agentStatus: agentStatus) {
                        case .running: runningToolCount += 1
                        case .failed: failedToolCount += 1
                        case .done: doneToolCount += 1
                        }
                    }
                }
                out.append(
                    .activityGroup(
                        AgentActivityGroup(
                            id: groupID,
                            items: items,
                            toolCount: toolCount,
                            thinkingCount: thinkingCount,
                            runningToolCount: runningToolCount,
                            failedToolCount: failedToolCount,
                            doneToolCount: doneToolCount,
                            activeThinkingCount: activeThinkingCount)))
            }
            idx = end
        }
    }
}
