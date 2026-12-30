public enum Agents {
    public enum Status: String, Model {
        case planning, running, gate, done, failed
    }

    public struct Avatar: Model, DefaultValue {
        @Default public var shape: String
        @Default public var color: String
        public var expression: String?

        public static let defaultValue = Avatar()

        public init(shape: String = "", color: String = "", expression: String? = nil) {
            self._shape = Default(wrappedValue: shape)
            self._color = Default(wrappedValue: color)
            self.expression = expression
        }

        public static func canonicalFoldShape(_ raw: String) -> String? {
            switch raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
            case "slender", "bean": return "slender"
            case "pocket", "squircle": return "pocket"
            case "petal", "pebble": return "petal"
            case "flower": return "flower"
            case "star": return "star"
            case "heart": return "heart"
            case "cloud": return "cloud"
            case "diamond", "diamante": return "diamond"
            case "shield", "escudo": return "shield"
            default: return nil
            }
        }

        public var foldAvatar: Settings.Avatar? {
            guard let canonical = Self.canonicalFoldShape(shape) else { return nil }
            let trimmed = expression?.trimmingCharacters(in: .whitespacesAndNewlines)
            let expr = (trimmed?.isEmpty == false) ? trimmed! : "neutral"
            return Settings.Avatar(expression: expr, shape: canonical, color: color)
        }
    }

    public enum LineKind: String, Model {
        case context, add, del, hunk
    }

    public struct DiffLine: Model {
        public var kind: LineKind
        public var oldNo: Int?
        public var newNo: Int?
        @Default public var text: String
    }

    public struct FileDiff: Model {
        @Default public var path: String
        @Default public var additions: Int
        @Default public var deletions: Int
        @Default public var lines: [DiffLine]
    }

    public struct PullRequest: Model {
        @Default public var number: Int
        @Default public var title: String
        @Default public var url: String
        @Default public var branch: String
        @Default public var base: String
        @Default public var additions: Int
        @Default public var deletions: Int
        @Default public var checksPassed: Int
        @Default public var checksTotal: Int
        public var mergeable: Bool?
        @Default public var updatedAt: Int
        @Default public var files: [FileDiff]
        @Default public var diffOmitted: Bool
    }

    public struct Shot: Model {
        @Default public var label: String
        @Default public var caption: String
        @Default public var path: String
        @Default public var width: Int
        @Default public var height: Int
    }

    public struct VisualEvidence: Model {
        @Default public var title: String
        @Default public var summary: String
        public var before: Shot?
        public var after: Shot
        @Default public var notes: [String]
        public var pr: PullRequest?
        @Default public var filesChanged: Int
        @Default public var checksPassed: Int
        @Default public var checksTotal: Int
    }

    public struct GateFact: Model {
        @Default public var text: String
        @Default public var warn: Bool
    }

    public struct Gate: Model, Identifiable {
        @Default public var id: String
        @Default public var title: String
        @Default public var summary: String
        @Default public var facts: [GateFact]
        @Default public var files: [FileDiff]
        @Default public var requestedAt: Int
        @Default public var diffOmitted: Bool
    }

    public enum Inspector: Model {
        case pr(PullRequest)
        case visual(VisualEvidence)
        case gate(Gate)
        case task(note: String)

        private enum Key: CodingKey {
            case kind, note
        }

        public init(from decoder: any Decoder) throws {
            let container = try decoder.container(keyedBy: Key.self)
            switch try container.decode(String.self, forKey: .kind) {
            case "pr": self = .pr(try PullRequest(from: decoder))
            case "visual": self = .visual(try VisualEvidence(from: decoder))
            case "gate": self = .gate(try Gate(from: decoder))
            case "task": self = .task(note: try container.decode(String.self, forKey: .note))
            case let kind: throw UnknownVariant(name: kind)
            }
        }

        public func encode(to encoder: any Encoder) throws {
            var container = encoder.container(keyedBy: Key.self)
            switch self {
            case .pr(let request):
                try container.encode("pr", forKey: .kind)
                try request.encode(to: encoder)
            case .visual(let evidence):
                try container.encode("visual", forKey: .kind)
                try evidence.encode(to: encoder)
            case .gate(let gate):
                try container.encode("gate", forKey: .kind)
                try gate.encode(to: encoder)
            case .task(let note):
                try container.encode("task", forKey: .kind)
                try container.encode(note, forKey: .note)
            }
        }
    }

    public enum MessageSender: String, Model {
        case owner, chief, agent
    }

    public enum MemorySource: String, Model, DefaultValue {
        case bot, owner
        public static let defaultValue = Self.bot
    }

    public struct BotMemory: Model, Identifiable {
        @Default public var id: String
        @Default public var text: String
        @Default public var source: MemorySource
        @Default public var category: Learning.Category
        public var fromAgent: String?
        @Default public var createdAt: Int
        @Default public var updatedAt: Int
    }

    public struct BotWikiEntry: Model, Identifiable {
        @Default public var id: String
        @Default public var title: String
        @Default public var content: String
        public var updatedBy: String?
        @Default public var createdAt: Int
        @Default public var updatedAt: Int
    }

    public struct BotConfig: Model {
        @Default public var role: String
        @Default public var soul: String
        @Default public var instructions: String
        @Default public var rules: String
        @Default public var expression: String
        @DefaultTrue public var notifications: Bool
        @Default public var paused: Bool
        @Default public var pinned: Bool
        @DefaultTrue public var selfLearning: Bool
        @DefaultTrue public var overrideLocalSetup: Bool
        @Default public var memories: [BotMemory]
        @Default public var wiki: [BotWikiEntry]
    }

    public enum RunStatus: String, Model, DefaultValue {
        case running, done, failed
        public static let defaultValue = Self.running
    }

    public struct ScheduledRunNotice: Model {
        @Default public var taskId: String
        @Default public var taskName: String
        @Default public var runId: String
        @Default public var at: Int
        @Default public var status: RunStatus
    }

    public struct AgentCompletionNotice: Model {
        @Default public var agentId: String
        @Default public var agentName: String
        @Default public var folder: String
        @Default public var task: String
        @Default public var status: RunStatus
        public var durationMs: Int?
        public var prNumber: Int?
        public var prUrl: String?
        @Default public var summary: String
        @Default public var at: Int
    }

    public enum SchedulePreset: String, Model, DefaultValue {
        case daily, weekdays, weekly, monthly, custom
        public static let defaultValue = Self.daily
    }

    public struct TaskSchedule: Model, DefaultValue {
        @Default public var preset: SchedulePreset
        @Default public var days: [Int]
        @Default public var hour: Int
        @Default public var minute: Int
        public var intervalHours: Int?
        public var windowStartHour: Int?
        public var windowEndHour: Int?
        @Default public var timezone: String

        public static let defaultValue = TaskSchedule()

        public init(
            preset: SchedulePreset = .daily,
            days: [Int] = [0, 1, 2, 3, 4],
            hour: Int = 9,
            minute: Int = 0,
            intervalHours: Int? = nil,
            windowStartHour: Int? = nil,
            windowEndHour: Int? = nil,
            timezone: String = "America/Mexico_City"
        ) {
            self.preset = preset
            self.days = days
            self.hour = hour
            self.minute = minute
            self.intervalHours = intervalHours
            self.windowStartHour = windowStartHour
            self.windowEndHour = windowEndHour
            self.timezone = timezone
        }

        public static func resolveTimezoneOffsetSeconds(_ timezone: String) -> Int {
            let tz = timezone.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
            switch tz {
            case "", "cdmx", "america/mexico_city", "america/merida", "cst", "america/chicago":
                return -6 * 3600
            case "utc", "gmt", "europe/london":
                return 0
            case "america/new_york", "est", "america/bogota", "america/lima":
                return -5 * 3600
            case "america/los_angeles", "pst":
                return -8 * 3600
            case "america/denver", "mst":
                return -7 * 3600
            case "america/sao_paulo", "america/argentina/buenos_aires":
                return -3 * 3600
            case "europe/madrid", "europe/paris", "europe/berlin", "cet":
                return 3600
            case "asia/tokyo":
                return 9 * 3600
            default:
                return parseUtcOffsetSeconds(tz) ?? (-6 * 3600)
            }
        }

        public static func daysInMonth(year: Int, month: Int) -> Int {
            switch month {
            case 1, 3, 5, 7, 8, 10, 12:
                return 31
            case 4, 6, 9, 11:
                return 30
            case 2:
                let leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
                return leap ? 29 : 28
            default:
                return 30
            }
        }

        public var normalizedMonthlyDays: [Int] {
            var unique: [Int] = []
            for d in days {
                let clamped = max(1, min(31, d))
                if !unique.contains(clamped) {
                    unique.append(clamped)
                }
            }
            return unique.sorted()
        }

        public func effectiveMonthlyDays(year: Int, month: Int, fallbackDay: Int) -> [Int] {
            let last = Self.daysInMonth(year: year, month: month)
            let raw: [Int] =
                days.isEmpty
                ? [min(max(1, min(31, fallbackDay)), last)]
                : days.map { min(max(1, min(31, $0)), last) }
            var unique: [Int] = []
            for d in raw where !unique.contains(d) {
                unique.append(d)
            }
            return unique.sorted()
        }

        public static func localDayNumber(atMs: Int, timezone: String) -> Int {
            let offsetMs = resolveTimezoneOffsetSeconds(timezone) * 1000
            let (localMs, overflow) = atMs.addingReportingOverflow(offsetMs)
            let clamped = overflow ? (offsetMs >= 0 ? Int.max : Int.min) : localMs
            return floorDiv(clamped, 86_400_000)
        }

        public static func localParts(
            atMs: Int, timezone: String
        ) -> (year: Int, month: Int, day: Int, hour: Int, minute: Int, weekday: Int) {
            let offsetMs = resolveTimezoneOffsetSeconds(timezone) * 1000
            let (rawLocalMs, overflow) = atMs.addingReportingOverflow(offsetMs)
            let localMs = overflow ? (offsetMs >= 0 ? Int.max : Int.min) : rawLocalMs
            let localDay = floorDiv(localMs, 86_400_000)
            let msOfDay = floorMod(localMs, 86_400_000)
            let (year, month, day) = civilFromDays(localDay)
            let hour = msOfDay / 3_600_000
            let minute = (msOfDay % 3_600_000) / 60_000
            let weekday = floorMod(localDay + 3, 7)
            return (year, month, day, hour, minute, weekday)
        }

        public func nextRunAt(afterMs: Int) -> Int? {
            let offsetMs = Self.resolveTimezoneOffsetSeconds(timezone) * 1000
            let (localMs, localOverflow) = afterMs.addingReportingOverflow(offsetMs)
            if localOverflow { return nil }
            let startDay = Self.floorDiv(localMs, 86_400_000)
            let (startYear, startMonth, startDom) = Self.civilFromDays(startDay)
            let clampedHour = max(0, min(23, hour))
            let clampedMinute = max(0, min(59, minute))

            func tsForDay(_ dayNum: Int, _ h: Int, _ m: Int) -> Int? {
                let (dayMs, mulOverflow) = dayNum.multipliedReportingOverflow(by: 86_400_000)
                if mulOverflow { return nil }
                let (withTime, addOverflow) = dayMs.addingReportingOverflow(
                    (h * 3600 + m * 60) * 1000)
                if addOverflow { return nil }
                let (utcMs, subOverflow) = withTime.subtractingReportingOverflow(offsetMs)
                if subOverflow { return nil }
                return utcMs
            }

            if preset != .monthly, let interval = intervalHours, interval > 0 {
                let step = min(24, interval)
                let startH = max(0, min(23, windowStartHour ?? 0))
                let endH = max(0, min(23, windowEndHour ?? 23))
                let allowedDays = days.isEmpty ? [0, 1, 2, 3, 4, 5, 6] : days
                for dayOffset in 0...8 {
                    let dayNum = startDay + dayOffset
                    let dow = Self.floorMod(dayNum + 3, 7)
                    if !allowedDays.contains(dow) { continue }
                    var h = startH
                    while h <= endH {
                        if let ts = tsForDay(dayNum, h, clampedMinute), ts > afterMs {
                            return ts
                        }
                        if h + step <= 23 {
                            h += step
                        } else {
                            break
                        }
                    }
                }
                return nil
            }

            switch preset {
            case .monthly:
                var year = startYear
                var month = startMonth
                for _ in 0..<14 {
                    for dom in effectiveMonthlyDays(
                        year: year, month: month, fallbackDay: startDom)
                    {
                        let dayNum = Self.daysFromCivil(year: year, month: month, day: dom)
                        if let ts = tsForDay(dayNum, clampedHour, clampedMinute), ts > afterMs {
                            return ts
                        }
                    }
                    if month == 12 {
                        year += 1
                        month = 1
                    } else {
                        month += 1
                    }
                }
                return nil
            case .daily, .weekdays, .weekly, .custom:
                let allowedDays: [Int]
                switch preset {
                case .daily: allowedDays = [0, 1, 2, 3, 4, 5, 6]
                case .weekdays: allowedDays = [0, 1, 2, 3, 4]
                case .weekly, .custom: allowedDays = days.isEmpty ? [0] : days
                case .monthly: allowedDays = []
                }
                for dayOffset in 0...8 {
                    let dayNum = startDay + dayOffset
                    let dow = Self.floorMod(dayNum + 3, 7)
                    if !allowedDays.contains(dow) { continue }
                    if let ts = tsForDay(dayNum, clampedHour, clampedMinute), ts > afterMs {
                        return ts
                    }
                }
                return nil
            }
        }

        private static func parseUtcOffsetSeconds(_ raw: String) -> Int? {
            var stripped = raw
            if stripped.hasPrefix("utc") {
                stripped = String(stripped.dropFirst(3))
            } else if stripped.hasPrefix("gmt") {
                stripped = String(stripped.dropFirst(3))
            }
            stripped = stripped.trimmingCharacters(in: .whitespacesAndNewlines)
            if stripped.isEmpty { return 0 }
            let sign: Int
            let rest: String
            if stripped.hasPrefix("+") {
                sign = 1
                rest = String(stripped.dropFirst())
            } else if stripped.hasPrefix("-") {
                sign = -1
                rest = String(stripped.dropFirst())
            } else {
                return nil
            }
            let h: Int
            let m: Int
            if let colon = rest.firstIndex(of: ":") {
                guard let ph = Int(rest[..<colon]),
                    let pm = Int(rest[rest.index(after: colon)...])
                else { return nil }
                h = ph
                m = pm
            } else {
                guard let ph = Int(rest) else { return nil }
                h = ph
                m = 0
            }
            if h < 0 || m < 0 || h > 14 || m >= 60 || (h == 14 && m > 0) { return nil }
            return sign * (h * 3600 + m * 60)
        }

        private static func floorDiv(_ a: Int, _ b: Int) -> Int {
            let q = a / b
            let r = a % b
            return r < 0 ? q - 1 : q
        }

        private static func floorMod(_ a: Int, _ b: Int) -> Int {
            let r = a % b
            return r < 0 ? r + b : r
        }

        private static func daysFromCivil(year: Int, month: Int, day: Int) -> Int {
            let y = year - (month <= 2 ? 1 : 0)
            let era = floorDiv(y, 400)
            let yoe = y - era * 400
            let doy = (153 * (month > 2 ? month - 3 : month + 9) + 2) / 5 + day - 1
            let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy
            return era * 146_097 + doe - 719_468
        }

        private static func civilFromDays(_ zInput: Int) -> (Int, Int, Int) {
            let z = zInput + 719_468
            let era = floorDiv(z, 146_097)
            let doe = z - era * 146_097
            let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365
            let y = yoe + era * 400
            let doy = doe - (365 * yoe + yoe / 4 - yoe / 100)
            let mp = (5 * doy + 2) / 153
            let d = doy - (153 * mp + 2) / 5 + 1
            let m = mp < 10 ? mp + 3 : mp - 9
            let year = y + (m <= 2 ? 1 : 0)
            return (year, m, d)
        }
    }

    public enum TaskTarget: Model {
        case bot(botId: String)
        case group(groupId: String, assignees: [String] = [])

        private enum Key: CodingKey {
            case kind, botId, groupId, assignees
        }

        public init(from decoder: any Decoder) throws {
            let container = try decoder.container(keyedBy: Key.self)
            switch try container.decode(String.self, forKey: .kind) {
            case "bot":
                self = .bot(botId: try container.decode(String.self, forKey: .botId))
            case "group":
                self = .group(
                    groupId: try container.decode(String.self, forKey: .groupId),
                    assignees: try container.decodeIfPresent([String].self, forKey: .assignees) ?? [])
            case let kind:
                throw UnknownVariant(name: kind)
            }
        }

        public func encode(to encoder: any Encoder) throws {
            var container = encoder.container(keyedBy: Key.self)
            switch self {
            case .bot(let botId):
                try container.encode("bot", forKey: .kind)
                try container.encode(botId, forKey: .botId)
            case .group(let groupId, let assignees):
                try container.encode("group", forKey: .kind)
                try container.encode(groupId, forKey: .groupId)
                if !assignees.isEmpty {
                    try container.encode(assignees, forKey: .assignees)
                }
            }
        }
    }

    public struct TaskRun: Model, Identifiable {
        @Default public var id: String
        @Default public var startedAt: Int
        public var finishedAt: Int?
        public var durationMs: UInt64?
        @Default public var status: RunStatus
        @Default public var excerpt: String
        public var messageId: String?
    }

    public struct ScheduledTask: Model, Identifiable {
        public var id: String
        @Default public var name: String
        @Default public var prompt: String
        public var target: TaskTarget
        public var agentProfile: String?
        @Default public var schedule: TaskSchedule
        @DefaultTrue public var enabled: Bool
        @DefaultTrue public var notify: Bool
        public var nextRunAt: Int?
        public var lastRunAt: Int?
        @Default public var runs: [TaskRun]
        @Default public var createdAt: Int
        @Default public var updatedAt: Int
    }

    public struct BotInput: Encodable, Sendable {
        public var id: String?
        public var name: String
        public var role: String
        public var folder: String
        public var provider: String
        public var model: String?
        public var effort: String?
        public var shape: String
        public var color: String
        public var expression: String
        public var soul: String
        public var instructions: String
        public var rules: String?
        public var notifications: Bool
        public var paused: Bool?
        public var pinned: Bool?
        public var selfLearning: Bool?
        public var overrideLocalSetup: Bool?

        public init(
            id: String? = nil,
            name: String,
            role: String = "",
            folder: String,
            provider: String,
            model: String? = nil,
            effort: String? = nil,
            shape: String = "flower",
            color: String = "#b494f0",
            expression: String = "neutral",
            soul: String = "",
            instructions: String = "",
            rules: String? = nil,
            notifications: Bool = true,
            paused: Bool? = nil,
            pinned: Bool? = nil,
            selfLearning: Bool? = nil,
            overrideLocalSetup: Bool? = nil
        ) {
            self.id = id
            self.name = name
            self.role = role
            self.folder = folder
            self.provider = provider
            self.model = model
            self.effort = effort
            self.shape = shape
            self.color = color
            self.expression = expression
            self.soul = soul
            self.instructions = instructions
            self.rules = rules
            self.notifications = notifications
            self.paused = paused
            self.pinned = pinned
            self.selfLearning = selfLearning
            self.overrideLocalSetup = overrideLocalSetup
        }
    }

    public struct ScheduledTaskInput: Encodable, Sendable {
        public var id: String?
        public var name: String
        public var prompt: String
        public var target: TaskTarget
        public var agentProfile: String?
        public var schedule: TaskSchedule
        public var enabled: Bool
        public var notify: Bool

        public init(
            id: String? = nil,
            name: String,
            prompt: String,
            target: TaskTarget,
            agentProfile: String? = nil,
            schedule: TaskSchedule = TaskSchedule(),
            enabled: Bool = true,
            notify: Bool = true
        ) {
            self.id = id
            self.name = name
            self.prompt = prompt
            self.target = target
            self.agentProfile = agentProfile
            self.schedule = schedule
            self.enabled = enabled
            self.notify = notify
        }
    }

    public struct Message: Model, Identifiable {
        public var id: String
        public var sender: MessageSender
        @Default public var text: String
        @Default public var at: Int
        @Default public var attachments: [Chat.Attachment]
        public var error: String?
        public var scheduledRun: ScheduledRunNotice?
        public var agentCompletion: AgentCompletionNotice?
        public var replyTo: String?
    }

    public enum GroupSender: Model {
        case owner
        case chief
        case agent(id: String, name: String, folder: String, avatar: Avatar)

        private enum Key: CodingKey {
            case kind, id, name, folder, avatar
        }

        public init(from decoder: any Decoder) throws {
            let container = try decoder.container(keyedBy: Key.self)
            switch try container.decode(String.self, forKey: .kind) {
            case "owner": self = .owner
            case "chief": self = .chief
            case "agent":
                self = .agent(
                    id: try container.decode(String.self, forKey: .id),
                    name: try container.decode(String.self, forKey: .name),
                    folder: try container.decode(String.self, forKey: .folder),
                    avatar: try container.decode(Avatar.self, forKey: .avatar))
            case let kind: throw UnknownVariant(name: kind)
            }
        }

        public func encode(to encoder: any Encoder) throws {
            var container = encoder.container(keyedBy: Key.self)
            switch self {
            case .owner: try container.encode("owner", forKey: .kind)
            case .chief: try container.encode("chief", forKey: .kind)
            case .agent(let id, let name, let folder, let avatar):
                try container.encode("agent", forKey: .kind)
                try container.encode(id, forKey: .id)
                try container.encode(name, forKey: .name)
                try container.encode(folder, forKey: .folder)
                try container.encode(avatar, forKey: .avatar)
            }
        }
    }

    public struct GroupMessage: Model, Identifiable {
        public var id: String
        public var sender: GroupSender
        @Default public var text: String
        @Default public var at: Int
        @Default public var attachments: [Chat.Attachment]
        public var error: String?
        public var scheduledRun: ScheduledRunNotice?
        public var replyTo: String?
    }

    public struct Group: Model, Identifiable {
        public var id: String
        @Default public var name: String
        @Default public var rules: String
        public var project: String?
        @Default public var members: [String]
        public var chief: String?
        @Default public var isBotGroup: Bool
        @DefaultTrue public var notifications: Bool
        @Default public var pinned: Bool
        @Default public var createdAt: Int
        @Default public var updatedAt: Int
        @Default public var messages: [GroupMessage]
        @Default public var totalMessages: Int
        @Default public var hasMoreMessages: Bool

        public var ownActivityAt: Int {
            var msgMax = 0
            for msg in messages where msg.at > msgMax {
                msgMax = msg.at
            }
            if msgMax > 0 {
                return msgMax
            }
            return max(updatedAt, createdAt, 0)
        }

        public var lastActivityAt: Int? {
            let ts = ownActivityAt
            return ts > 0 ? ts : nil
        }
    }

    public enum PlanStepStatus: String, Model, DefaultValue {
        case pending
        case inProgress = "in_progress"
        case completed

        public static let defaultValue = Self.pending
    }

    public struct PlanStep: Model {
        @Default public var title: String
        @Default public var status: PlanStepStatus

        public init(title: String = "", status: PlanStepStatus = .pending) {
            self.title = title
            self.status = status
        }
    }

    public struct Agent: Model, Identifiable {
        public var id: String
        @Default public var name: String
        @Default public var folder: String
        @Default public var provider: String
        public var model: String?
        public var effort: String?
        @Default public var task: String
        public var status: Status
        @Default public var startedAt: Int
        public var finishedAt: Int?
        public var progress: Int?
        @Default public var output: String
        @Default public var answer: String
        @Default public var approved: Bool
        public var parent: String?
        @Default public var avatar: Avatar
        public var inspector: Inspector?
        public var profileId: String?
        public var group: String?
        public var activity: Chat.ChiefActivity?
        @Default public var plan: [PlanStep]
        @Default public var messages: [Message]
        @Default public var totalMessages: Int
        @Default public var hasMoreMessages: Bool
        @Default public var toolCount: Int
        @Default public var thinkingCount: Int
        @Default public var activityRev: Int
        @Default public var archived: Bool
        @Default public var recovered: Bool
        public var bot: BotConfig?

        public var isActiveInPanel: Bool { !archived || recovered }
        public var isBot: Bool { bot != nil }
        public var isBotPaused: Bool { bot?.paused ?? false }
        public var isBotPinned: Bool { bot?.pinned ?? false }

        public var ownActivityAt: Int {
            var maxTs = max(startedAt, 0)
            if let fin = finishedAt, fin > maxTs {
                maxTs = fin
            }
            for msg in messages where msg.at > maxTs {
                maxTs = msg.at
            }
            return maxTs
        }

        public var lastActivityAt: Int? {
            let ts = ownActivityAt
            return ts > 0 ? ts : nil
        }

        public var botAvatar: Settings.Avatar {
            let expr = bot?.expression.isEmpty == false ? (bot?.expression ?? "neutral") : "neutral"
            let shape = avatar.shape.isEmpty ? "flower" : avatar.shape
            let color = avatar.color.isEmpty ? "#b494f0" : avatar.color
            return Settings.Avatar(expression: expr, shape: shape, color: color)
        }

        public var gateID: String? {
            guard case .gate(let gate) = inspector else { return nil }
            return gate.id
        }

        public var hasReview: Bool {
            switch inspector {
            case .pr, .visual, .gate: true
            case .task, nil: false
            }
        }

        public var takesMessages: Bool {
            let isWorking = status == .planning || status == .running
            return hasReview || !isWorking && parent == nil
        }
    }

    public struct BotSidebarOrder: Sendable, Equatable {
        public let pinnedBotIds: [String]
        public let pinnedItems: [BotListItem]
        public let unpinnedItems: [BotListItem]
        public let groupMemberIds: [String: [String]]
        public let botActivityById: [String: Int]
        public let groupActivityById: [String: Int]
    }

    public enum BotListItem: Model, Hashable {
        case bot(id: String)
        case group(id: String)

        private enum Key: CodingKey {
            case kind, id
        }

        public init(from decoder: any Decoder) throws {
            let container = try decoder.container(keyedBy: Key.self)
            let id = try container.decode(String.self, forKey: .id)
            switch try container.decode(String.self, forKey: .kind) {
            case "bot": self = .bot(id: id)
            case "group": self = .group(id: id)
            case let kind: throw UnknownVariant(name: kind)
            }
        }

        public func encode(to encoder: any Encoder) throws {
            var container = encoder.container(keyedBy: Key.self)
            switch self {
            case .bot(let id):
                try container.encode("bot", forKey: .kind)
                try container.encode(id, forKey: .id)
            case .group(let id):
                try container.encode("group", forKey: .kind)
                try container.encode(id, forKey: .id)
            }
        }
    }

    public struct BotGroupRoles: Equatable, Sendable {
        public var isSupervisor: Bool
        public var assignedTasks: [String]
        public var soleAssigneeTasks: [String]
        public var lastMemberTasks: [String]

        public var hasAny: Bool {
            isSupervisor || !assignedTasks.isEmpty || !lastMemberTasks.isEmpty
        }

        public init(
            isSupervisor: Bool = false,
            assignedTasks: [String] = [],
            soleAssigneeTasks: [String] = [],
            lastMemberTasks: [String] = []
        ) {
            self.isSupervisor = isSupervisor
            self.assignedTasks = assignedTasks
            self.soleAssigneeTasks = soleAssigneeTasks
            self.lastMemberTasks = lastMemberTasks
        }
    }

    public struct State: Model, DefaultValue {
        @Default public var agents: [Agent]
        @Default public var groups: [Group]
        @Default public var scheduledTasks: [ScheduledTask]
        @Default public var pinnedBotsOrder: [BotListItem]
        @Default public var unpinnedBotsOrder: [BotListItem]

        public static let defaultValue = State()

        public var topLevel: [Agent] { agents.filter { $0.parent == nil && !$0.isBot } }
        public var bots: [Agent] { agents.filter { $0.isBot } }
        public var botGroups: [Group] { groups.filter { $0.isBotGroup } }

        public func botBelongsToGroup(_ group: Group, _ bot: Agent) -> Bool {
            group.isBotGroup && bot.isBot && group.matchesMember(bot)
        }

        public func botBelongsToAnyGroup(_ bot: Agent) -> Bool {
            bot.isBot && botGroups.contains { botBelongsToGroup($0, bot) }
        }

        public var looseBots: [Agent] {
            bots.filter { !botBelongsToAnyGroup($0) }
        }

        public func groupMemberBots(_ group: Group) -> [Agent] {
            var out: [Agent] = []
            var seen = Set<String>()
            func appendRef(_ memberRef: String) {
                if let bot = bots.first(where: {
                    $0.id == memberRef
                        || $0.name.compare(memberRef, options: .caseInsensitive) == .orderedSame
                }), seen.insert(bot.id).inserted {
                    out.append(bot)
                }
            }
            for member in group.members {
                appendRef(member)
            }
            if let chief = group.chief {
                appendRef(chief)
            }
            return out
        }

        public func groupWorkingBots(_ group: Group) -> [Agent] {
            let working = groupMemberBots(group).filter {
                !$0.isBotPaused && ($0.status == .planning || $0.status == .running)
            }
            let chiefs = working.filter { group.matchesChief($0) }
            let others = working.filter { !group.matchesChief($0) }
            return chiefs + others
        }

        private func descendantActivityMap() -> [String: Int] {
            var parentById: [String: String?] = Dictionary(minimumCapacity: agents.count)
            var maxTs: [String: Int] = Dictionary(minimumCapacity: agents.count)
            for agent in agents {
                parentById[agent.id] = agent.parent
                let own = agent.ownActivityAt
                if own > (maxTs[agent.id] ?? 0) {
                    maxTs[agent.id] = own
                }
            }
            let maxDepth = agents.count
            for agent in agents {
                let ts = agent.ownActivityAt
                guard ts > 0 else { continue }
                var cur = agent.parent
                var step = 0
                while let parentId = cur, step < maxDepth {
                    if ts > (maxTs[parentId] ?? 0) {
                        maxTs[parentId] = ts
                    }
                    cur = parentById[parentId] ?? nil
                    step += 1
                }
            }
            return maxTs
        }

        private func groupActivityAt(_ group: Group, activityMap: [String: Int]) -> Int {
            var maxTs = group.ownActivityAt
            for member in groupMemberBots(group) {
                let ts = activityMap[member.id] ?? member.ownActivityAt
                if ts > maxTs {
                    maxTs = ts
                }
            }
            return maxTs
        }

        public func botActivityAt(_ bot: Agent) -> Int {
            let activityMap = descendantActivityMap()
            return activityMap[bot.id] ?? bot.ownActivityAt
        }

        public func groupActivityAt(_ group: Group) -> Int {
            let activityMap = descendantActivityMap()
            return groupActivityAt(group, activityMap: activityMap)
        }

        public func botItemActivityAt(_ item: BotListItem) -> Int {
            switch item {
            case .bot(let id):
                guard let bot = bots.first(where: { $0.id == id }) else { return 0 }
                return botActivityAt(bot)
            case .group(let id):
                guard let group = botGroups.first(where: { $0.id == id }) else { return 0 }
                return groupActivityAt(group)
            }
        }

        private static func asciiLower(_ s: String) -> String {
            var scalars = String.UnicodeScalarView()
            scalars.reserveCapacity(s.unicodeScalars.count)
            for scalar in s.unicodeScalars {
                let v = scalar.value
                if v >= 65 && v <= 90, let lower = UnicodeScalar(v + 32) {
                    scalars.append(lower)
                } else {
                    scalars.append(scalar)
                }
            }
            return String(scalars)
        }

        private static func scalarEqual(_ a: String, _ b: String) -> Bool {
            a.unicodeScalars.elementsEqual(b.unicodeScalars)
        }

        private static func scalarLess(_ a: String, _ b: String) -> Bool {
            a.unicodeScalars.lexicographicallyPrecedes(b.unicodeScalars)
        }

        public func orderedPinnedBots() -> [Agent] {
            let activityMap = descendantActivityMap()
            return orderedPinnedBots(activityMap: activityMap)
        }

        private func orderedPinnedBots(activityMap: [String: Int]) -> [Agent] {
            var savedIdx: [String: Int] = Dictionary(minimumCapacity: pinnedBotsOrder.count)
            for (idx, item) in pinnedBotsOrder.enumerated() {
                if case .bot(let id) = item, savedIdx[id] == nil {
                    savedIdx[id] = idx
                }
            }
            struct Entry {
                let ts: Int
                let orderIdx: Int
                let nameLower: String
                let id: String
                let bot: Agent
            }
            var entries: [Entry] = bots.filter(\.isBotPinned).map { bot in
                Entry(
                    ts: activityMap[bot.id] ?? bot.ownActivityAt,
                    orderIdx: savedIdx[bot.id] ?? Int.max,
                    nameLower: Self.asciiLower(bot.name),
                    id: bot.id,
                    bot: bot
                )
            }
            entries.sort { a, b in
                if a.ts != b.ts { return a.ts > b.ts }
                if a.orderIdx != b.orderIdx { return a.orderIdx < b.orderIdx }
                if !Self.scalarEqual(a.nameLower, b.nameLower) {
                    return Self.scalarLess(a.nameLower, b.nameLower)
                }
                return Self.scalarLess(a.id, b.id)
            }
            return entries.map(\.bot)
        }

        public func orderedGroupMemberBots(_ group: Group) -> [Agent] {
            let activityMap = descendantActivityMap()
            return orderedGroupMemberBots(group, activityMap: activityMap)
        }

        private func orderedGroupMemberBots(_ group: Group, activityMap: [String: Int]) -> [Agent] {
            struct Entry {
                let notChief: Bool
                let ts: Int
                let memberIdx: Int
                let nameLower: String
                let id: String
                let bot: Agent
            }
            var entries: [Entry] = groupMemberBots(group).enumerated().map { memberIdx, bot in
                Entry(
                    notChief: !group.matchesChief(bot),
                    ts: activityMap[bot.id] ?? bot.ownActivityAt,
                    memberIdx: memberIdx,
                    nameLower: Self.asciiLower(bot.name),
                    id: bot.id,
                    bot: bot
                )
            }
            entries.sort { a, b in
                if a.notChief != b.notChief { return !a.notChief }
                if a.ts != b.ts { return a.ts > b.ts }
                if a.memberIdx != b.memberIdx { return a.memberIdx < b.memberIdx }
                if !Self.scalarEqual(a.nameLower, b.nameLower) {
                    return Self.scalarLess(a.nameLower, b.nameLower)
                }
                return Self.scalarLess(a.id, b.id)
            }
            return entries.map(\.bot)
        }

        public func orderedBotItems(pinned: Bool) -> [BotListItem] {
            let activityMap = descendantActivityMap()
            return orderedBotItems(pinned: pinned, activityMap: activityMap)
        }

        private func orderedBotItems(pinned: Bool, activityMap: [String: Int]) -> [BotListItem] {
            let saved = pinned ? pinnedBotsOrder : unpinnedBotsOrder
            var savedIdx: [BotListItem: Int] = Dictionary(minimumCapacity: saved.count)
            for (idx, item) in saved.enumerated() where savedIdx[item] == nil {
                savedIdx[item] = idx
            }

            let allBotGroups = botGroups
            struct Entry {
                let ts: Int
                let orderIdx: Int
                let kindRank: UInt8
                let nameLower: String
                let id: String
                let item: BotListItem
            }
            var entries: [Entry] = []
            entries.reserveCapacity(allBotGroups.count + agents.count)

            for group in allBotGroups where group.pinned == pinned {
                let item = BotListItem.group(id: group.id)
                entries.append(
                    Entry(
                        ts: groupActivityAt(group, activityMap: activityMap),
                        orderIdx: savedIdx[item] ?? Int.max,
                        kindRank: 0,
                        nameLower: Self.asciiLower(group.name),
                        id: group.id,
                        item: item
                    )
                )
            }

            for bot in bots where bot.isBotPinned == pinned
                && !allBotGroups.contains(where: { $0.matchesMember(bot) })
            {
                let item = BotListItem.bot(id: bot.id)
                entries.append(
                    Entry(
                        ts: activityMap[bot.id] ?? bot.ownActivityAt,
                        orderIdx: savedIdx[item] ?? Int.max,
                        kindRank: 1,
                        nameLower: Self.asciiLower(bot.name),
                        id: bot.id,
                        item: item
                    )
                )
            }

            entries.sort { a, b in
                if a.ts != b.ts { return a.ts > b.ts }
                if a.orderIdx != b.orderIdx { return a.orderIdx < b.orderIdx }
                if a.kindRank != b.kindRank { return a.kindRank < b.kindRank }
                if !Self.scalarEqual(a.nameLower, b.nameLower) {
                    return Self.scalarLess(a.nameLower, b.nameLower)
                }
                return Self.scalarLess(a.id, b.id)
            }
            return entries.map(\.item)
        }

        public func botSidebarOrder() -> BotSidebarOrder {
            let activityMap = descendantActivityMap()
            let pinnedBotIds = orderedPinnedBots(activityMap: activityMap).map(\.id)
            let pinnedItems = orderedBotItems(pinned: true, activityMap: activityMap)
            let unpinnedItems = orderedBotItems(pinned: false, activityMap: activityMap)
            var groupMemberIds: [String: [String]] = Dictionary(minimumCapacity: botGroups.count)
            var groupActivityById: [String: Int] = Dictionary(minimumCapacity: botGroups.count)
            for group in botGroups {
                groupMemberIds[group.id] = orderedGroupMemberBots(
                    group, activityMap: activityMap
                ).map(\.id)
                groupActivityById[group.id] = groupActivityAt(group, activityMap: activityMap)
            }
            var botActivityById: [String: Int] = Dictionary(minimumCapacity: bots.count)
            for bot in bots {
                botActivityById[bot.id] = activityMap[bot.id] ?? bot.ownActivityAt
            }
            return BotSidebarOrder(
                pinnedBotIds: pinnedBotIds,
                pinnedItems: pinnedItems,
                unpinnedItems: unpinnedItems,
                groupMemberIds: groupMemberIds,
                botActivityById: botActivityById,
                groupActivityById: groupActivityById
            )
        }

        public func taskAppliesToBot(_ task: ScheduledTask, _ bot: Agent) -> Bool {
            switch task.target {
            case .bot(let botId):
                return bot.id == botId
                    || bot.name.compare(botId, options: .caseInsensitive) == .orderedSame
            case .group(let groupId, let assignees):
                guard let group = botGroups.first(where: { $0.id == groupId }),
                    botBelongsToGroup(group, bot)
                else {
                    return false
                }
                return assignees.isEmpty
                    || assignees.contains {
                        $0 == bot.id
                            || $0.compare(bot.name, options: .caseInsensitive) == .orderedSame
                    }
            }
        }

        public func botGroupRoles(groupId: String, botId: String) -> BotGroupRoles {
            guard let group = botGroups.first(where: { $0.id == groupId }),
                let bot = bots.first(where: {
                    $0.id == botId
                        || $0.name.compare(botId, options: .caseInsensitive) == .orderedSame
                }),
                botBelongsToGroup(group, bot)
            else {
                return BotGroupRoles()
            }
            let isSupervisor = group.matchesChief(bot)
            let members = groupMemberBots(group)
            let isLastMember = members.count == 1 && members[0].id == bot.id
            var assignedTasks: [String] = []
            var soleAssigneeTasks: [String] = []
            var lastMemberTasks: [String] = []
            for task in tasksForGroup(group.id) {
                guard case .group(_, let assignees) = task.target else { continue }
                let assigned = assignees.contains {
                    $0 == bot.id
                        || $0.compare(bot.name, options: .caseInsensitive) == .orderedSame
                }
                if assigned {
                    assignedTasks.append(task.name)
                    let otherAssignees = assignees.contains {
                        $0 != bot.id
                            && $0.compare(bot.name, options: .caseInsensitive) != .orderedSame
                    }
                    if !otherAssignees && task.enabled {
                        soleAssigneeTasks.append(task.name)
                    }
                } else if isLastMember && task.enabled {
                    lastMemberTasks.append(task.name)
                }
            }
            return BotGroupRoles(
                isSupervisor: isSupervisor,
                assignedTasks: assignedTasks,
                soleAssigneeTasks: soleAssigneeTasks,
                lastMemberTasks: lastMemberTasks)
        }

        public func tasksForBot(_ botId: String) -> [ScheduledTask] {
            scheduledTasks.filter {
                if case .bot(let id) = $0.target { id == botId } else { false }
            }
        }

        public func tasksForGroup(_ groupId: String) -> [ScheduledTask] {
            scheduledTasks.filter {
                if case .group(let id, _) = $0.target { id == groupId } else { false }
            }
        }

        public func nextTaskForBot(_ botId: String) -> ScheduledTask? {
            if let bot = bots.first(where: {
                $0.id == botId
                    || $0.name.compare(botId, options: .caseInsensitive) == .orderedSame
            }) {
                return scheduledTasks
                    .filter { $0.enabled && taskAppliesToBot($0, bot) }
                    .min { ($0.nextRunAt ?? Int.max) < ($1.nextRunAt ?? Int.max) }
            }
            return tasksForBot(botId)
                .filter { $0.enabled }
                .min { ($0.nextRunAt ?? Int.max) < ($1.nextRunAt ?? Int.max) }
        }

        public func nextTaskForGroup(_ groupId: String) -> ScheduledTask? {
            tasksForGroup(groupId)
                .filter { $0.enabled }
                .min { ($0.nextRunAt ?? Int.max) < ($1.nextRunAt ?? Int.max) }
        }

        public func subagents(of parent: String) -> [Agent] {
            agents.filter { $0.parent == parent && $0.id != parent }
                .flatMap { [$0] + subagents(of: $0.id) }
        }

        public func memberAgent(_ member: String) -> Agent? {
            agents.first { $0.id == member || $0.profileId == member }
                ?? agents.first {
                    $0.name.compare(member, options: .caseInsensitive) == .orderedSame
                }
        }

        private func botInGroup(_ group: Group, _ agent: Agent) -> Bool {
            guard agent.isBot else { return false }
            if group.isBotGroup {
                return group.matchesMember(agent)
            }
            return group.chief == agent.id || group.members.contains(agent.id)
        }

        public func agentInGroup(_ group: Group, _ agent: Agent) -> Bool {
            guard group.isBotGroup else { return false }
            if agent.group == group.id || botInGroup(group, agent) { return true }
            var parent = agent.parent
            var seen = 0
            while let id = parent, seen <= agents.count {
                seen += 1
                guard let above = agents.first(where: { $0.id == id }) else { return false }
                if above.group == group.id || botInGroup(group, above) { return true }
                parent = above.parent
            }
            return false
        }

        public func groupAgents(_ group: Group) -> [Agent] {
            agents.filter { $0.isActiveInPanel && agentInGroup(group, $0) }
        }

        public func belongsToGroup(_ agent: Agent) -> Bool {
            botGroups.contains { agentInGroup($0, agent) }
        }

        public func agentGroup(_ agent: Agent) -> Group? {
            if let id = agent.group, let group = botGroups.first(where: { $0.id == id }) {
                return group
            }
            if agent.isBot {
                if let group = botGroups.first(where: {
                    botInGroup($0, agent) && $0.matchesChief(agent)
                }) ?? botGroups.first(where: { botInGroup($0, agent) }) {
                    return group
                }
            }
            var parent = agent.parent
            var seen = 0
            while let id = parent, seen <= agents.count {
                seen += 1
                guard let above = agents.first(where: { $0.id == id }) else { return nil }
                if let gid = above.group, let group = botGroups.first(where: { $0.id == gid }) {
                    return group
                }
                if above.isBot {
                    if let group = botGroups.first(where: {
                        botInGroup($0, above) && $0.matchesChief(above)
                    }) ?? botGroups.first(where: { botInGroup($0, above) }) {
                        return group
                    }
                }
                parent = above.parent
            }
            return nil
        }

        public func agentIsGroupChief(_ agent: Agent, _ group: Group) -> Bool {
            agentInGroup(group, agent) && group.matchesChief(agent)
        }

        public func groupChief(for group: Group) -> Agent? {
            guard group.isBotGroup, let chief = group.chief else { return nil }
            let matching = agents.filter { agent in
                (agent.group == group.id || botInGroup(group, agent))
                    && (agent.id == chief || agent.profileId == chief
                        || agent.name.compare(chief, options: .caseInsensitive) == .orderedSame)
            }
            return matching.first { $0.status == .planning || $0.status == .running }
                ?? matching.first
        }

        public var ungroupedTopLevel: [Agent] {
            topLevel.filter(\.isActiveInPanel)
        }
    }

    public enum Command: Encodable, Sendable {
        case setEffort(agent: String, effort: String)
        case sendMessage(
            agent: String, text: String, attachments: [Chat.Attachment] = [],
            replyTo: String? = nil)
        case approveGate(agent: String, gate: String?)
        case requestChanges(agent: String, gate: String?, note: String)
        case requestChangesAudio(
            agent: String, gate: String?, mime: String, dataB64: String, replyTo: String? = nil)
        case stop(agent: String)
        case dismiss(agent: String)
        case resume(agent: String, text: String? = nil)
        case upsertGroup(
            id: String?, name: String, rules: String? = nil, project: String? = nil,
            members: [String], chief: String?, isBotGroup: Bool = false, notifications: Bool? = nil)
        case removeGroup(id: String)
        case sendGroupMessage(
            group: String, text: String, attachments: [Chat.Attachment] = [],
            replyTo: String? = nil)
        case sendGroupAudio(group: String, mime: String, dataB64: String, replyTo: String? = nil)
        case upsertBot(BotInput)
        case removeBot(id: String)
        case setBotPaused(id: String, paused: Bool)
        case setBotNotifications(id: String, notifications: Bool)
        case setBotPinned(id: String, pinned: Bool)
        case setGroupPinned(id: String, pinned: Bool)
        case reorderBots(pinned: Bool, items: [BotListItem])
        case assignBotToGroup(bot: String, group: String, position: Int? = nil)
        case removeBotFromGroup(bot: String, group: String)
        case reorderGroupMembers(group: String, members: [String])
        case setBotProvider(id: String, provider: String, model: String? = nil, effort: String? = nil)
        case upsertBotMemory(
            bot: String, id: String? = nil, text: String, source: MemorySource? = nil,
            category: Learning.Category? = nil, fromAgent: String? = nil)
        case removeBotMemory(bot: String, id: String)
        case upsertBotWiki(
            bot: String, id: String? = nil, title: String, content: String,
            updatedBy: String? = nil)
        case removeBotWiki(bot: String, id: String)
        case setBotRules(id: String, rules: String, overrideLocalSetup: Bool? = nil)
        case setBotSelfLearning(id: String, enabled: Bool)
        case sendBotHandoff(fromBot: String, toBot: String, text: String)
        case upsertScheduledTask(ScheduledTaskInput)
        case removeScheduledTask(id: String)
        case setScheduledTaskEnabled(id: String, enabled: Bool)
        case runScheduledTaskNow(id: String)

        public func encode(to encoder: any Encoder) throws {
            try wire.encode(to: encoder)
        }

        private var wire: TaggedCommand {
            switch self {
            case .setEffort(let agent, let effort):
                return TaggedCommand("set_effort", ["agent": agent, "effort": effort])
            case .sendMessage(let agent, let text, let attachments, let replyTo):
                var fields: [String: any Encodable] = [
                    "agent": agent, "text": text, "attachments": attachments,
                ]
                if let replyTo {
                    fields["replyTo"] = replyTo
                }
                return TaggedCommand("send_message", fields)
            case .approveGate(let agent, let gate):
                return TaggedCommand("approve_gate", ["agent": agent, "gate": gate])
            case .requestChanges(let agent, let gate, let note):
                return TaggedCommand("request_changes", ["agent": agent, "gate": gate, "note": note])
            case .requestChangesAudio(let agent, let gate, let mime, let dataB64, let replyTo):
                var fields: [String: any Encodable] = [
                    "agent": agent, "gate": gate, "mime": mime, "dataB64": dataB64,
                ]
                if let replyTo {
                    fields["replyTo"] = replyTo
                }
                return TaggedCommand("request_changes_audio", fields)
            case .stop(let agent):
                return TaggedCommand("stop", ["agent": agent])
            case .dismiss(let agent):
                return TaggedCommand("dismiss", ["agent": agent])
            case .resume(let agent, let text):
                return TaggedCommand("resume", ["agent": agent, "text": text])
            case .upsertGroup(
                let id, let name, let rules, let project, let members, let chief,
                let isBotGroup, let notifications):
                var fields: [String: any Encodable] = [
                    "id": id, "name": name, "rules": rules, "project": project,
                    "members": members, "chief": chief,
                ]
                if isBotGroup {
                    fields["is_bot_group"] = true
                }
                if let notifications {
                    fields["notifications"] = notifications
                }
                return TaggedCommand("upsert_group", fields)
            case .removeGroup(let id):
                return TaggedCommand("remove_group", ["id": id])
            case .sendGroupMessage(let group, let text, let attachments, let replyTo):
                var fields: [String: any Encodable] = [
                    "group": group, "text": text, "attachments": attachments,
                ]
                if let replyTo {
                    fields["replyTo"] = replyTo
                }
                return TaggedCommand("send_group_message", fields)
            case .sendGroupAudio(let group, let mime, let dataB64, let replyTo):
                var fields: [String: any Encodable] = [
                    "group": group, "mime": mime, "dataB64": dataB64,
                ]
                if let replyTo {
                    fields["replyTo"] = replyTo
                }
                return TaggedCommand("send_group_audio", fields)
            case .upsertBot(let input):
                return TaggedCommand("upsert_bot", value: input)
            case .removeBot(let id):
                return TaggedCommand("remove_bot", ["id": id])
            case .setBotPaused(let id, let paused):
                return TaggedCommand("set_bot_paused", ["id": id, "paused": paused])
            case .setBotNotifications(let id, let notifications):
                return TaggedCommand("set_bot_notifications", ["id": id, "notifications": notifications])
            case .setBotPinned(let id, let pinned):
                return TaggedCommand("set_bot_pinned", ["id": id, "pinned": pinned])
            case .setGroupPinned(let id, let pinned):
                return TaggedCommand("set_group_pinned", ["id": id, "pinned": pinned])
            case .reorderBots(let pinned, let items):
                return TaggedCommand("reorder_bots", ["pinned": pinned, "items": items])
            case .assignBotToGroup(let bot, let group, let position):
                var fields: [String: any Encodable] = ["bot": bot, "group": group]
                if let position {
                    fields["position"] = position
                }
                return TaggedCommand("assign_bot_to_group", fields)
            case .removeBotFromGroup(let bot, let group):
                return TaggedCommand("remove_bot_from_group", ["bot": bot, "group": group])
            case .reorderGroupMembers(let group, let members):
                return TaggedCommand("reorder_group_members", ["group": group, "members": members])
            case .setBotProvider(let id, let provider, let model, let effort):
                return TaggedCommand(
                    "set_bot_provider",
                    ["id": id, "provider": provider, "model": model, "effort": effort])
            case .upsertBotMemory(let bot, let id, let text, let source, let category, let fromAgent):
                var fields: [String: any Encodable] = [
                    "bot": bot, "id": id, "text": text, "source": source,
                ]
                if let category { fields["category"] = category.rawValue }
                if let fromAgent { fields["from_agent"] = fromAgent }
                return TaggedCommand("upsert_bot_memory", fields)
            case .removeBotMemory(let bot, let id):
                return TaggedCommand("remove_bot_memory", ["bot": bot, "id": id])
            case .upsertBotWiki(let bot, let id, let title, let content, let updatedBy):
                var fields: [String: any Encodable] = [
                    "bot": bot, "id": id, "title": title, "content": content,
                ]
                if let updatedBy { fields["updated_by"] = updatedBy }
                return TaggedCommand("upsert_bot_wiki", fields)
            case .removeBotWiki(let bot, let id):
                return TaggedCommand("remove_bot_wiki", ["bot": bot, "id": id])
            case .setBotRules(let id, let rules, let overrideLocalSetup):
                var fields: [String: any Encodable] = ["id": id, "rules": rules]
                if let overrideLocalSetup {
                    fields["override_local_setup"] = overrideLocalSetup
                }
                return TaggedCommand("set_bot_rules", fields)
            case .setBotSelfLearning(let id, let enabled):
                return TaggedCommand("set_bot_self_learning", ["id": id, "enabled": enabled])
            case .sendBotHandoff(let fromBot, let toBot, let text):
                return TaggedCommand(
                    "send_bot_handoff", ["from_bot": fromBot, "to_bot": toBot, "text": text])
            case .upsertScheduledTask(let input):
                return TaggedCommand("upsert_scheduled_task", value: input)
            case .removeScheduledTask(let id):
                return TaggedCommand("remove_scheduled_task", ["id": id])
            case .setScheduledTaskEnabled(let id, let enabled):
                return TaggedCommand("set_scheduled_task_enabled", ["id": id, "enabled": enabled])
            case .runScheduledTaskNow(let id):
                return TaggedCommand("run_scheduled_task_now", ["id": id])
            }
        }
    }

    public struct Progress: Decodable, Sendable {
        public var id: String
        public var status: Status
        public var progress: Int?
        @Default public var output: String
    }

    public struct AgentActivityUpdate: Decodable, Sendable {
        public var id: String
        public var activity: Chat.ChiefActivity?
    }

    public struct AgentActivityCountsUpdate: Decodable, Sendable {
        public var id: String
        @Default public var toolCount: Int
        @Default public var thinkingCount: Int
        @Default public var activityRev: Int
    }

    public struct AgentMessageUpdate: Decodable, Sendable {
        public var agent: String
        public var message: Message
    }

    public struct AgentTextDelta: Decodable, Sendable {
        public var agent: String
        public var id: String
        public var text: String
    }

    public struct GroupMessageUpdate: Decodable, Sendable {
        public var group: String
        public var message: GroupMessage
    }

    public struct GroupTextDelta: Decodable, Sendable {
        public var group: String
        public var id: String
        public var text: String
    }

    public struct BotsOrderUpdate: Decodable, Sendable {
        public var pinned: Bool
        @Default public var items: [BotListItem]
    }

    public enum Event: Decodable, Sendable {
        case agentUpserted(Agent)
        case agentProgress(Progress)
        case agentActivity(AgentActivityUpdate)
        case agentActivityUpdated(AgentActivityCountsUpdate)
        case agentMessageUpserted(AgentMessageUpdate)
        case agentTextAppended(AgentTextDelta)
        case agentRemoved(id: String)
        case groupUpserted(Group)
        case groupRemoved(id: String)
        case groupMessageUpserted(GroupMessageUpdate)
        case groupTextAppended(GroupTextDelta)
        case scheduledTaskUpserted(ScheduledTask)
        case scheduledTaskRemoved(id: String)
        case botsOrderUpdated(BotsOrderUpdate)

        public init(from decoder: any Decoder) throws {
            let tagged = try Tagged(from: decoder)
            switch tagged.type {
            case "agent_upserted": self = .agentUpserted(try tagged.data())
            case "agent_progress": self = .agentProgress(try tagged.data())
            case "agent_activity": self = .agentActivity(try tagged.data())
            case "agent_activity_updated": self = .agentActivityUpdated(try tagged.data())
            case "agent_message_upserted": self = .agentMessageUpserted(try tagged.data())
            case "agent_text_appended": self = .agentTextAppended(try tagged.data())
            case "agent_removed": self = .agentRemoved(id: try tagged.field("id"))
            case "group_upserted": self = .groupUpserted(try tagged.data())
            case "group_removed": self = .groupRemoved(id: try tagged.field("id"))
            case "group_message_upserted": self = .groupMessageUpserted(try tagged.data())
            case "group_text_appended": self = .groupTextAppended(try tagged.data())
            case "scheduled_task_upserted": self = .scheduledTaskUpserted(try tagged.data())
            case "scheduled_task_removed": self = .scheduledTaskRemoved(id: try tagged.field("id"))
            case "bots_order_updated": self = .botsOrderUpdated(try tagged.data())
            default: throw UnknownVariant(name: tagged.type)
            }
        }
    }
}

extension Agents.Group {
    public func matchesMember(_ agent: Agents.Agent) -> Bool {
        matchesChief(agent)
            || members.contains { member in
                agent.id == member || agent.profileId == member
                    || agent.name.compare(member, options: .caseInsensitive) == .orderedSame
            }
    }

    public func matchesChief(_ agent: Agents.Agent) -> Bool {
        guard let chief else { return false }
        return agent.id == chief || agent.profileId == chief
            || agent.name.compare(chief, options: .caseInsensitive) == .orderedSame
    }
}

private func mergeOlderWindow<M: Identifiable>(
    existing: [M],
    incoming: inout [M],
    totalMessages: inout Int,
    hasMoreMessages: inout Bool
) where M.ID == String {
    guard !existing.isEmpty, !incoming.isEmpty else { return }
    let incomingIDs = Set(incoming.map(\.id))
    guard let firstOverlap = existing.firstIndex(where: { incomingIDs.contains($0.id) }),
        firstOverlap > 0
    else { return }
    let prefix = existing[..<firstOverlap].filter { !incomingIDs.contains($0.id) }
    guard !prefix.isEmpty else { return }
    incoming = prefix + incoming
    let total = max(totalMessages, incoming.count)
    hasMoreMessages = total > incoming.count
    totalMessages = hasMoreMessages ? total : 0
}

extension Agents.Agent {
    public mutating func prependHistory(_ older: [Agents.Message], hasMore: Bool, total: Int) {
        if !older.isEmpty {
            let existing = Set(messages.map(\.id))
            let prefix = older.filter { !existing.contains($0.id) }
            if !prefix.isEmpty {
                messages = prefix + messages
            }
        }
        let nextTotal = max(total, messages.count)
        hasMoreMessages = hasMore && nextTotal > messages.count
        totalMessages = hasMoreMessages ? nextTotal : 0
    }
}

extension Agents.Group {
    public mutating func prependHistory(_ older: [Agents.GroupMessage], hasMore: Bool, total: Int) {
        if !older.isEmpty {
            let existing = Set(messages.map(\.id))
            let prefix = older.filter { !existing.contains($0.id) }
            if !prefix.isEmpty {
                messages = prefix + messages
            }
        }
        let nextTotal = max(total, messages.count)
        hasMoreMessages = hasMore && nextTotal > messages.count
        totalMessages = hasMoreMessages ? nextTotal : 0
    }
}

extension Agents.State {
    public mutating func apply(_ event: Agents.Event) {
        switch event {
        case .agentUpserted(let agent):
            if let existing = agents.first(where: { $0.id == agent.id }), agent.hasMoreMessages {
                var merged = agent
                var messages = merged.messages
                var totalMessages = merged.totalMessages
                var hasMoreMessages = merged.hasMoreMessages
                mergeOlderWindow(
                    existing: existing.messages,
                    incoming: &messages,
                    totalMessages: &totalMessages,
                    hasMoreMessages: &hasMoreMessages)
                merged.messages = messages
                merged.totalMessages = totalMessages
                merged.hasMoreMessages = hasMoreMessages
                agents.upsert(merged)
            } else {
                agents.upsert(agent)
            }
        case .agentProgress(let live):
            agents.update(live.id) {
                $0.status = live.status
                $0.progress = live.progress
                $0.output = live.output
                if live.status == .done || live.status == .failed {
                    $0.activity = nil
                }
            }
        case .agentActivity(let update):
            agents.update(update.id) { $0.activity = update.activity }
        case .agentActivityUpdated(let update):
            agents.update(update.id) {
                $0.toolCount = update.toolCount
                $0.thinkingCount = update.thinkingCount
                $0.activityRev = update.activityRev
            }
        case .agentMessageUpserted(let update):
            agents.update(update.agent) {
                let before = $0.messages.count
                $0.messages.upsert(update.message)
                if $0.messages.count > before && ($0.hasMoreMessages || $0.totalMessages > 0) {
                    $0.totalMessages = max($0.totalMessages + 1, $0.messages.count)
                }
            }
        case .agentTextAppended(let delta):
            agents.update(delta.agent) {
                $0.messages.update(delta.id) { $0.text += delta.text }
            }
        case .agentRemoved(let id):
            agents.removeAll { $0.id == id || $0.parent == id }
            pinnedBotsOrder.removeAll { $0 == .bot(id: id) }
            unpinnedBotsOrder.removeAll { $0 == .bot(id: id) }
        case .groupUpserted(let group):
            if let existing = groups.first(where: { $0.id == group.id }), group.hasMoreMessages {
                var merged = group
                var messages = merged.messages
                var totalMessages = merged.totalMessages
                var hasMoreMessages = merged.hasMoreMessages
                mergeOlderWindow(
                    existing: existing.messages,
                    incoming: &messages,
                    totalMessages: &totalMessages,
                    hasMoreMessages: &hasMoreMessages)
                merged.messages = messages
                merged.totalMessages = totalMessages
                merged.hasMoreMessages = hasMoreMessages
                groups.upsert(merged)
            } else {
                groups.upsert(group)
            }
        case .groupRemoved(let id):
            groups.remove(id)
            pinnedBotsOrder.removeAll { $0 == .group(id: id) }
            unpinnedBotsOrder.removeAll { $0 == .group(id: id) }
        case .groupMessageUpserted(let update):
            groups.update(update.group) {
                $0.updatedAt = max($0.updatedAt, update.message.at)
                let before = $0.messages.count
                $0.messages.upsert(update.message)
                if $0.messages.count > before && ($0.hasMoreMessages || $0.totalMessages > 0) {
                    $0.totalMessages = max($0.totalMessages + 1, $0.messages.count)
                }
            }
        case .groupTextAppended(let delta):
            groups.update(delta.group) {
                $0.messages.update(delta.id) { $0.text += delta.text }
            }
        case .scheduledTaskUpserted(let task):
            scheduledTasks.upsert(task)
        case .scheduledTaskRemoved(let id):
            scheduledTasks.remove(id)
        case .botsOrderUpdated(let update):
            if update.pinned {
                pinnedBotsOrder = update.items
            } else {
                unpinnedBotsOrder = update.items
            }
        }
    }
}
