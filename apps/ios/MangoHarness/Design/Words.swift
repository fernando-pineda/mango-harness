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
