import Foundation

public enum Moment {
    public enum Age: Equatable, Sendable {
        case now
        case minutes(Int)
        case hours(Int)
        case days(Int)
    }

    public enum Left: Equatable, Sendable {
        case days(Int, hours: Int)
        case hours(Int, minutes: Int)
        case minutes(Int)
    }

    public enum Day: Equatable, Sendable {
        case today, yesterday, earlier
    }

    public enum ListBucket: Equatable, Sendable {
        case today, yesterday, withinWeek, earlier
    }

    public static func elapsed(from start: Int, to end: Int) -> String {
        let seconds = max(end - start, 0) / 1000
        return switch seconds {
        case ..<60: "\(seconds)s"
        case ..<3600: "\(seconds / 60)m \(padded(seconds % 60))s"
        default: "\(seconds / 3600)h \(padded(seconds % 3600 / 60))m"
        }
    }

    public static func age(_ at: Int, now: Int) -> Age {
        let minutes = max(now - at, 0) / 60_000
        return switch minutes {
        case 0: .now
        case ..<60: .minutes(minutes)
        case ..<1440: .hours(minutes / 60)
        default: .days(minutes / 1440)
        }
    }

    public static func remaining(until at: Int, now: Int) -> Left? {
        let minutes = (at - now) / 60_000
        return switch minutes {
        case ..<1: nil
        case ..<60: .minutes(minutes)
        case ..<1440: .hours(minutes / 60, minutes: minutes % 60)
        default: .days(minutes / 1440, hours: minutes % 1440 / 60)
        }
    }

    public static func day(_ at: Int, now: Int, calendar: Calendar) -> Day {
        let days =
            calendar.dateComponents(
                [.day], from: calendar.startOfDay(for: Date(milliseconds: at)),
                to: calendar.startOfDay(for: Date(milliseconds: now))
            ).day ?? 0
        return switch days {
        case 0: .today
        case 1: .yesterday
        default: .earlier
        }
    }

    public static func listBucket(_ at: Int, now: Int, calendar: Calendar) -> ListBucket {
        let days =
            calendar.dateComponents(
                [.day], from: calendar.startOfDay(for: Date(milliseconds: at)),
                to: calendar.startOfDay(for: Date(milliseconds: now))
            ).day ?? 0
        return switch days {
        case ..<1: .today
        case 1: .yesterday
        case 2...6: .withinWeek
        default: .earlier
        }
    }

    public static func time(_ at: Int, calendar: Calendar) -> String {
        let parts = calendar.dateComponents([.hour, .minute], from: Date(milliseconds: at))
        return "\(parts.hour ?? 0):\(padded(parts.minute ?? 0))"
    }

    public static func localizedTime(_ at: Int, calendar: Calendar, locale: Locale) -> String {
        var style = Date.FormatStyle.dateTime.hour().minute().locale(locale)
        style.calendar = calendar
        style.timeZone = calendar.timeZone
        return Date(milliseconds: at).formatted(style)
    }

    public static func weekdayName(_ at: Int, calendar: Calendar, locale: Locale) -> String {
        var style = Date.FormatStyle.dateTime.weekday(.wide).locale(locale)
        style.calendar = calendar
        style.timeZone = calendar.timeZone
        return Date(milliseconds: at).formatted(style)
    }

    public static func shortDate(_ at: Int, calendar: Calendar, locale: Locale) -> String {
        var style = Date.FormatStyle.dateTime.month(.abbreviated).day().locale(locale)
        style.calendar = calendar
        style.timeZone = calendar.timeZone
        return Date(milliseconds: at).formatted(style)
    }

    public static func stopwatch(_ seconds: Int) -> String {
        "\(seconds / 60):\(padded(seconds % 60))"
    }

    private static func padded(_ value: Int) -> String {
        value < 10 ? "0\(value)" : "\(value)"
    }
}

extension Date {
    public init(milliseconds: Int) {
        self.init(timeIntervalSince1970: Double(milliseconds) / 1000)
    }

    public var milliseconds: Int { Int(timeIntervalSince1970 * 1000) }
}
