import Foundation
import HarnessProtocol

public struct AgentFilter: Equatable, Sendable {
    public enum Status: CaseIterable, Sendable {
        case all, active, done, gate

        func accepts(_ agent: Agents.Agent, in agents: Agents.State) -> Bool {
            accepts(agent)
                || self == .gate && agents.subagents(of: agent.id).contains(where: accepts)
        }

        private func accepts(_ agent: Agents.Agent) -> Bool {
            switch self {
            case .all: true
            case .active: agent.isActive
            case .done: agent.status == .done
            case .gate: agent.status == .gate
            }
        }
    }

    public static let providers = ["anthropic", "google", "openai", "opencode"]

    public var status = Status.all
    public var provider: String?
    public var query = ""

    public init() {}

    public var isSet: Bool { status != .all || provider != nil }

    public static func count(_ status: Status, in agents: Agents.State) -> Int {
        agents.ungroupedTopLevel.count { status.accepts($0, in: agents) }
    }

    public static func count(provider: String, in agents: Agents.State) -> Int {
        agents.ungroupedTopLevel.count { $0.provider == provider }
    }

    public func apply(to agents: Agents.State) -> [Agents.Agent] {
        let query = query.trimmingCharacters(in: .whitespaces)
        return agents.ungroupedTopLevel.filter { agent in
            status.accepts(agent, in: agents) && (provider == nil || agent.provider == provider)
                && (query.isEmpty
                    || agent.matches(query: query)
                    || agents.subagents(of: agent.id).contains { $0.matches(query: query) })
        }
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
