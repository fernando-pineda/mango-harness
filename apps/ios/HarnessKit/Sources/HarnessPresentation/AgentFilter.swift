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

extension Agents.State {
    public func hasWorkingSubagent(for botId: String) -> Bool {
        agents.contains { agent in
            guard agent.id != botId, !agent.isBot, agent.isActiveInPanel, agent.isActive else {
                return false
            }
            var parent = agent.parent
            var depth = 0
            while let pid = parent {
                if pid == botId { return true }
                depth += 1
                if depth >= agents.count { break }
                parent = agents.first(where: { $0.id == pid })?.parent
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
