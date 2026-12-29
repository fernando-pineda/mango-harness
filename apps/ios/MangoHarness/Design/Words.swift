import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

extension Moment {
    static func ago(_ at: Int, now: Int, isShort: Bool = false) -> Text {
        switch age(at, now: now) {
        case .now: Text("just now")
        case .minutes(let count): Text(isShort ? "\(count)m ago" : "\(count) min ago")
        case .hours(let count): Text(isShort ? "\(count)h ago" : "\(count) h ago")
        case .days(let count): Text(isShort ? "\(count)d ago" : "\(count) d ago")
        }
    }

    static func left(until at: Int, now: Int) -> Text? {
        switch remaining(until: at, now: now) {
        case nil: nil
        case .days(let days, let hours): Text("\(days)d \(hours)h")
        case .hours(let hours, let minutes):
            Text("\(hours)h \(minutes, format: .number.precision(.integerLength(2)))m")
        case .minutes(let minutes): Text("\(minutes)m")
        }
    }

    static func marker(_ at: Int, now: Int, calendar: Calendar, locale: Locale) -> Text {
        let time = time(at, calendar: calendar)
        switch day(at, now: now, calendar: calendar) {
        case .today: return Text("Today · \(time)")
        case .yesterday: return Text("Yesterday · \(time)")
        case .earlier:
            var style = Date.FormatStyle.dateTime.day().month(.abbreviated).locale(locale)
            style.calendar = calendar
            style.timeZone = calendar.timeZone
            return Text(verbatim: "\(Date(milliseconds: at).formatted(style)) · \(time)")
        }
    }
}

extension Agents.Status {
    var label: LocalizedStringKey {
        switch self {
        case .planning: "Planning"
        case .running: "Running"
        case .gate: "Gate"
        case .done: "Done"
        case .failed: "Failed"
        }
    }
}

extension ChangeRequest.Hold {
    var reason: LocalizedStringResource {
        switch self {
        case .working: "It is working again. Send this when it finishes."
        case .closedGate: "That gate closed, so this can no longer answer it."
        case .changedGate: "The gate changed. Cancel and review it before you answer."
        }
    }
}

extension Learning.Category {
    var label: LocalizedStringKey {
        switch self {
        case .decision: "Decision"
        case .avoidedMistake: "Avoided mistake"
        case .lesson: "Lesson"
        }
    }
}

extension AgentFilter.Status {
    var label: LocalizedStringKey {
        switch self {
        case .all: "All"
        case .active: "Active"
        case .done: "Done"
        case .gate: "Gate"
        }
    }
}

func workingLabel(name: String, activity: Chat.ChiefActivity?) -> LocalizedStringKey {
    guard let activity else { return "\(name) is working" }
    let target = activity.target?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    switch activity.kind {
    case .thinking: return "\(name) is thinking"
    case .reading:
        if target.isEmpty { return "\(name) is reading files" }
        return "\(name) is reading \(target)"
    case .editing:
        if target.isEmpty { return "\(name) is editing files" }
        return "\(name) is editing \(target)"
    case .searching:
        if target.isEmpty { return "\(name) is searching files" }
        return "\(name) is searching for \(target)"
    case .running:
        if target.isEmpty { return "\(name) is running a command" }
        return "\(name) is running \(target)"
    case .browsing:
        if target.isEmpty { return "\(name) is browsing the web" }
        return "\(name) is checking \(target)"
    case .delegating:
        if target.isEmpty { return "\(name) is delegating a task" }
        return "\(name) is delegating to \(target)"
    case .replying: return "\(name) is replying"
    }
}

func shortActivityLabel(_ activity: Chat.ChiefActivity) -> LocalizedStringKey {
    let target = activity.target?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    switch activity.kind {
    case .thinking: return "Thinking"
    case .reading:
        return target.isEmpty ? "Reading files" : "Reading \(target)"
    case .editing:
        return target.isEmpty ? "Editing files" : "Editing \(target)"
    case .searching:
        return target.isEmpty ? "Searching files" : "Searching \(target)"
    case .running:
        return target.isEmpty ? "Running command" : "Running \(target)"
    case .browsing:
        return target.isEmpty ? "Browsing web" : "Checking \(target)"
    case .delegating:
        return target.isEmpty ? "Delegating task" : "Delegating to \(target)"
    case .replying: return "Replying"
    }
}

func toolCallLabel(_ call: Agents.ToolCall) -> LocalizedStringKey {
    let running = call.status == .running
    let target = call.target?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    let title = call.title.trimmingCharacters(in: .whitespacesAndNewlines)
    switch call.kind {
    case .reading:
        if target.isEmpty { return running ? "Reading files" : "Read files" }
        return running ? "Reading \(target)" : "Read \(target)"
    case .editing:
        if target.isEmpty { return running ? "Editing files" : "Edited files" }
        return running ? "Editing \(target)" : "Edited \(target)"
    case .searching:
        if target.isEmpty { return running ? "Searching files" : "Searched files" }
        return running ? "Searching \(target)" : "Searched \(target)"
    case .running:
        if !target.isEmpty { return running ? "Running \(target)" : "Ran \(target)" }
        if !title.isEmpty { return running ? "Running \(title)" : "\(title)" }
        return running ? "Running tool" : "Ran tool"
    case .browsing:
        if target.isEmpty { return running ? "Browsing web" : "Checked web" }
        return running ? "Checking \(target)" : "Checked \(target)"
    case .delegating:
        if target.isEmpty { return running ? "Delegating task" : "Delegated task" }
        return running ? "Delegating to \(target)" : "Delegated to \(target)"
    case .thinking, .replying:
        if !target.isEmpty { return "\(target)" }
        if !title.isEmpty { return "\(title)" }
        return running ? "Running tool" : "Ran tool"
    }
}

func effortLabel(_ raw: String) -> LocalizedStringKey {
    switch raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
    case "minimal": "Minimal"
    case "low": "Low"
    case "medium": "Medium"
    case "high": "High"
    case "xhigh": "Extra high"
    case "max": "Max"
    default: "High"
    }
}

func localizedWindowLabel(_ raw: String, fallback: String) -> Text {
    let source = raw.trimmingCharacters(in: .whitespacesAndNewlines)
    let value = source.isEmpty ? fallback : source
    switch value.lowercased() {
    case "month", "monthly", "monthly window": return Text("Monthly window")
    case "week", "weekly", "weekly window", "7d", "7 d", "7 days": return Text("Weekly window")
    case "5h", "5 h", "5 hours", "5-hour": return Text("5 h window")
    case "day", "daily", "24h", "24 h": return Text("Daily window")
    default:
        if source.isEmpty { return Text("\(fallback) window") }
        return Text(verbatim: source)
    }
}

extension Connectors.WatcherSource {
    var label: LocalizedStringKey {
        switch self {
        case .webhook: "Webhook"
        case .github: "GitHub"
        case .sentry: "Sentry"
        case .slack: "Slack"
        }
    }
}

extension Connectors.WatcherRouting {
    var label: LocalizedStringKey {
        switch self {
        case .notifyChiefIfActionable: "Notify Chief if actionable"
        case .alwaysNotifyChief: "Always notify Chief"
        case .dispatchToProject: "Dispatch to project"
        case .notifyBot: "Notify bot directly"
        }
    }
}

extension Connectors.Watcher {
    var statusLabel: LocalizedStringKey {
        if !enabled { return "Paused" }
        switch status {
        case .idle: return "Active"
        case .debouncing: return "Debouncing · \(Int(clamping: groupedEvents)) grouped"
        case .evaluating: return "Evaluating"
        case .dismissed: return "Dismissed"
        case .escalated: return "Escalated"
        case .error: return "Error"
        }
    }

    var statusColor: Color {
        if !enabled { return Theme.muted }
        switch status {
        case .idle: return Theme.green
        case .debouncing: return Theme.amber
        case .evaluating: return Theme.blue
        case .dismissed: return Theme.muted
        case .escalated: return Theme.green
        case .error: return Theme.red
        }
    }
}
