import Observation

public struct HistoryPage<Item: Model>: Model {
    @Default public var messages: [Item]
    @Default public var hasMore: Bool
    @Default public var total: Int

    public init(messages: [Item] = [], hasMore: Bool = false, total: Int = 0) {
        self._messages = Default(wrappedValue: messages)
        self._hasMore = Default(wrappedValue: hasMore)
        self._total = Default(wrappedValue: total)
    }
}

public struct AgentDiffResponse: Model {
    @Default public var kind: String
    @Default public var files: [Agents.FileDiff]
    @Default public var truncated: Bool

    public init(kind: String = "", files: [Agents.FileDiff] = [], truncated: Bool = false) {
        self._kind = Default(wrappedValue: kind)
        self._files = Default(wrappedValue: files)
        self._truncated = Default(wrappedValue: truncated)
    }
}

public struct WorkspaceState: Model {
    @Default public var chat: Chat.State
    @Default public var agents: Agents.State
    @Default public var providers: Providers.State
    @Default public var learning: Learning.State
    @Default public var connectors: Connectors.State
    @Default public var browser: Browser.State
    @Default public var settings: Settings.State
    @Default public var journeys: Journeys.State

    public init() {}
}

@MainActor
@Observable
public final class Workspace {
    public private(set) var chat = Chat.State()
    public private(set) var agents = Agents.State()
    public private(set) var providers = Providers.State()
    public private(set) var learning = Learning.State()
    public private(set) var connectors = Connectors.State()
    public private(set) var browser = Browser.State()
    public private(set) var settings = Settings.State()
    public private(set) var journeys = Journeys.State()

    public init() {}

    public var state: WorkspaceState {
        var state = WorkspaceState()
        state.chat = chat
        state.agents = agents
        state.providers = providers
        state.learning = learning
        state.connectors = connectors
        state.browser = browser
        state.settings = settings
        state.journeys = journeys
        return state
    }

    public func replace(with state: WorkspaceState) {
        chat = state.chat
        agents = state.agents
        providers = state.providers
        learning = state.learning
        connectors = state.connectors
        browser = state.browser
        settings = state.settings
        journeys = state.journeys
    }

    public func apply(_ event: Event) {
        switch event {
        case .chat(let event): chat.apply(event)
        case .agents(let event): agents.apply(event)
        case .providers(let event): providers.apply(event)
        case .learning(let event): learning.apply(event)
        case .connectors(let event): connectors.apply(event)
        case .browser(let event): browser.apply(event)
        case .settings(let event): settings.apply(event)
        case .journeys(let event): journeys.apply(event)
        }
    }

    public func prependChatHistory(_ page: HistoryPage<Chat.Message>) {
        chat.prependHistory(page.messages, hasMore: page.hasMore, total: page.total)
    }

    public func prependAgentHistory(agentID: String, page: HistoryPage<Agents.Message>) {
        guard let index = agents.agents.firstIndex(where: { $0.id == agentID }) else { return }
        agents.agents[index].prependHistory(page.messages, hasMore: page.hasMore, total: page.total)
    }

    public func prependGroupHistory(groupID: String, page: HistoryPage<Agents.GroupMessage>) {
        guard let index = agents.groups.firstIndex(where: { $0.id == groupID }) else { return }
        agents.groups[index].prependHistory(page.messages, hasMore: page.hasMore, total: page.total)
    }
}
