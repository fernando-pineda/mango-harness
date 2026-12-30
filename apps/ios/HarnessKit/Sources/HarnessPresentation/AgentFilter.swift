import Foundation
import HarnessProtocol

public struct AgentFilter: Equatable, Sendable {
    public enum Status: CaseIterable, Sendable {
        case all, active, done, gate

        func accepts(_ agent: Agents.Agent) -> Bool {
            switch self {
            case .all: true
            case .active: agent.isActive
            case .done: agent.status == .done
            case .gate: agent.status == .gate
            }
        }
    }

    public static let providers = ["anthropic", "google", "openai", "opencode", "zcode"]

    public var status = Status.all
    public var provider: String?
    public var query = ""

    public init() {}

    public var isSet: Bool { status != .all || provider != nil }

    public static func count(_ status: Status, in agents: Agents.State) -> Int {
        agents.ungroupedTopLevel.count { status.accepts($0) }
    }

    public static func count(provider: String, in agents: Agents.State) -> Int {
        agents.ungroupedTopLevel.count { $0.provider == provider }
    }

    public func apply(to agents: Agents.State) -> [Agents.Agent] {
        let query = query.trimmingCharacters(in: .whitespaces)
        return agents.ungroupedTopLevel.filter { agent in
            status.accepts(agent) && (provider == nil || agent.provider == provider)
                && (query.isEmpty || agent.matches(query: query))
        }
    }
}

public enum BotDotState: Equatable, Sendable {
    case active
    case working
    case inactive
}

public struct BotsListIndex: Sendable {
    public let botsByID: [String: Agents.Agent]
    public let groupsByID: [String: Agents.Group]
    public let workingBotIDs: Set<String>
    public let membersByGroupID: [String: [Agents.Agent]]
    public let nextTaskByBotID: [String: Agents.ScheduledTask]

    public init(state: Agents.State) {
        let count = state.agents.count
        var agentsByID: [String: Agents.Agent] = [:]
        agentsByID.reserveCapacity(count)
        var bots: [String: Agents.Agent] = [:]
        var botByLowerName: [String: Agents.Agent] = [:]
        var working = Set<String>()

        for agent in state.agents {
            agentsByID[agent.id] = agent
            if agent.isBot {
                bots[agent.id] = agent
                let lower = agent.name.lowercased()
                if botByLowerName[lower] == nil {
                    botByLowerName[lower] = agent
                }
                if agent.isActive {
                    working.insert(agent.id)
                }
            }
        }

        for agent in state.agents where !agent.isBot && agent.isActiveInPanel && agent.isActive {
            var parent = agent.parent
            var depth = 0
            while let pid = parent {
                depth += 1
                if depth > count { break }
                guard let parentAgent = agentsByID[pid] else { break }
                if parentAgent.isBot {
                    working.insert(parentAgent.id)
                }
                parent = parentAgent.parent
            }
        }

        var groups: [String: Agents.Group] = [:]
        var membersByGroup: [String: [Agents.Agent]] = [:]
        for group in state.groups where group.isBotGroup {
            groups[group.id] = group
            var members: [Agents.Agent] = []
            members.reserveCapacity(group.members.count)
            var seen = Set<String>()
            for ref in group.members {
                let matched = bots[ref] ?? botByLowerName[ref.lowercased()]
                if let bot = matched, seen.insert(bot.id).inserted {
                    members.append(bot)
                }
            }
            membersByGroup[group.id] = members
        }

        var nextTask: [String: Agents.ScheduledTask] = [:]
        for task in state.scheduledTasks where task.enabled {
            let key = task.nextRunAt ?? Int.max
            switch task.target {
            case .bot(let botId):
                if let bot = bots[botId] ?? botByLowerName[botId.lowercased()] {
                    if let prev = nextTask[bot.id] {
                        if key < (prev.nextRunAt ?? Int.max) { nextTask[bot.id] = task }
                    } else {
                        nextTask[bot.id] = task
                    }
                }
            case .group(let groupId, let assignees):
                if let members = membersByGroup[groupId] {
                    for bot in members {
                        let assigned =
                            assignees.isEmpty
                            || assignees.contains {
                                $0 == bot.id
                                    || $0.compare(bot.name, options: .caseInsensitive)
                                        == .orderedSame
                            }
                        guard assigned else { continue }
                        if let prev = nextTask[bot.id] {
                            if key < (prev.nextRunAt ?? Int.max) { nextTask[bot.id] = task }
                        } else {
                            nextTask[bot.id] = task
                        }
                    }
                }
            }
        }

        self.botsByID = bots
        self.groupsByID = groups
        self.workingBotIDs = working
        self.membersByGroupID = membersByGroup
        self.nextTaskByBotID = nextTask
    }

    public func isBotWorking(_ bot: Agents.Agent) -> Bool {
        workingBotIDs.contains(bot.id)
    }

    public func botDotState(for bot: Agents.Agent) -> BotDotState {
        if isBotWorking(bot) { return .working }
        if bot.isBotPaused { return .inactive }
        return .active
    }
}

extension Agents.State {
    public func hasWorkingSubagent(for botId: String) -> Bool {
        let byID = Dictionary(agents.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        return agents.contains { agent in
            guard agent.id != botId, !agent.isBot, agent.isActiveInPanel, agent.isActive else {
                return false
            }
            var parent = agent.parent
            var depth = 0
            while let pid = parent {
                if pid == botId { return true }
                depth += 1
                if depth >= agents.count { break }
                parent = byID[pid]?.parent
            }
            return false
        }
    }

    public func isBotWorking(_ bot: Agents.Agent) -> Bool {
        bot.isActive || hasWorkingSubagent(for: bot.id)
    }

    public func botDotState(for bot: Agents.Agent) -> BotDotState {
        if isBotWorking(bot) {
            return .working
        }
        if bot.isBotPaused {
            return .inactive
        }
        return .active
    }
}

extension Agents.Agent {
    public var isActive: Bool { status == .running || status == .planning }

    public var providerDisplayName: String {
        switch provider.lowercased() {
        case "anthropic", "": "Anthropic"
        case "google": "Google"
        case "openai": "OpenAI"
        case "opencode", "fireworks": "OpenCode"
        case "zcode": "ZCode"
        default: provider
        }
    }

    public func matches(query: String) -> Bool {
        "\(folder) \(name) \(task) \(provider) \(providerDisplayName)"
            .localizedCaseInsensitiveContains(query)
    }

    public func hasLiveBrowser(in browser: Browser.State) -> Bool {
        browser.session(of: id) != nil
    }

    public func elapsed(now: Int) -> String {
        Moment.elapsed(from: startedAt, to: finishedAt ?? now)
    }
}
