import Foundation
import HarnessPresentation
import HarnessProtocol
import HarnessSync
import Observation

@Observable
final class AppModel {
    enum Sheet: String, Identifiable {
        case agents, settings

        var id: String { rawValue }
    }

    enum Page: Hashable {
        case journeys
        case journey(String)
    }

    enum AgentRoute: Hashable {
        case agent(String)
        case group(String)
        case bot(String)
        case botGroup(String)
    }

    enum AgentsTab: Hashable {
        case bots
        case deployed
    }

    private(set) var client: SyncClient?
    private(set) var language: String
    private(set) var toast: String?
    private(set) var toastStatus: BoardToastStatus = .neutral
    private(set) var toastRun: Int = 0
    private(set) var failure: LocalizedStringResource?
    var pages: [Page] = []
    var sheet: Sheet?
    var agentsTab: AgentsTab = .deployed
    var agentPath: [AgentRoute] = []
    var settingsPath: [SettingsPage] = []
    var browser: String?
    var agentFilter = AgentFilter()
    var isFilterOpen = false
    var expandedGroups: Set<String> = []
    var connectorsTab: Int = 0
    var viewingFile: FileTarget?
    var isPaletteOpen: Bool = false
    var pushToken: String?
    let chat = ChatModel()

    private static let languages = ["en", "es"]
    private static let languageKey = "language"

    private let vault = TokenVault(service: "app.mango.harness.ios")
    private let storage: URL
    private var toastTimer: Task<Void, any Error>?

    init(storage: URL = .applicationSupportDirectory.appending(path: "Workspace")) {
        self.storage = storage
        language = UserDefaults.standard.string(forKey: Self.languageKey) ?? Self.languages[0]
    }

    var locale: Locale { Locale(identifier: language == "es" ? "es_MX" : "en_US") }

    func speak(_ language: String) {
        self.language = Self.languages.contains(language) ? language : Self.languages[0]
        UserDefaults.standard.set(self.language, forKey: Self.languageKey)
    }

    func restore() {
        guard client == nil else { return }
        do {
            guard let endpoint = try vault.load() else { return }
            try open(endpoint).start()
        } catch {
            failure = "Could not open the saved session."
        }
    }

    func pair(_ text: String, as name: String) async -> LocalizedStringResource? {
        guard let link = PairingLink(text) else {
            return "That link is not from Mango Harness."
        }
        return await pair(link, as: name)
    }

    func pair(_ link: PairingLink, as name: String) async -> LocalizedStringResource? {
        do {
            let endpoint = try await link.redeem(as: name)
            if let client {
                await stopNotifying(from: client)
                client.stop()
            }
            try LocalStore(directory: storage).clear()
            try vault.save(endpoint)
            try open(endpoint).start()
            return nil
        } catch PairingError.refused {
            return "The code expired. Create another one on your desktop."
        } catch PairingError.unreachable {
            return "Your desktop was not found. Check that the phone is on the same network."
        } catch {
            return "Could not save the session on this phone."
        }
    }

    func forget() {
        client?.stop()
        client = nil
        (pages, sheet, agentPath, settingsPath, browser) = ([], nil, [], [], nil)
        expandedGroups = []
        viewingFile = nil
        isPaletteOpen = false
        do {
            try vault.clear()
            try LocalStore(directory: storage).clear()
            URLCache.shared.removeAllCachedResponses()
        } catch {
            failure = "Could not delete the previous session."
        }
    }

    @discardableResult
    func open(_ endpoint: Endpoint) throws -> SyncClient {
        let client = try SyncClient(
            endpoint: endpoint, build: Bundle.main.version, store: LocalStore(directory: storage))
        self.client = client
        failure = nil
        return client
    }

    func perform(_ command: Command, done: LocalizedStringResource? = nil) {
        Task { await attempt(command, done: done) }
    }

    @discardableResult
    func attempt(_ command: Command, done: LocalizedStringResource? = nil) async -> Bool {
        do {
            guard let client else { throw CommandError.offline }
            try await client.perform(command)
            if let done { notify(done, status: .success) }
            return true
        } catch {
            show(words(for: error), status: .error)
            return false
        }
    }

    func requestChanges(from agent: Agents.Agent) async {
        guard let client else { return }
        do {
            guard try await client.requestChanges(from: agent.id) else { return }
            notify(
                agent.hasReview
                    ? "Changes sent to \(agent.name)" : "Message sent to \(agent.name)")
            leave(agent: agent.id)
        } catch {
            let isExplained =
                sheet == .agents && agentPath.last == .agent(agent.id)
                && client.requests[agent.id]?.problem != nil
            if !isExplained { show(words(for: error), status: .error) }
        }
    }

    func save(_ change: () throws -> Void) {
        do { try change() } catch { show(words(for: error), status: .error) }
    }

    func say(
        _ content: QueuedMessage.Content, attachments: [Chat.Attachment] = [],
        replyTo: String? = nil
    ) {
        do {
            try client?.say(content, attachments: attachments, replyTo: replyTo)
        } catch {
            notify("Could not save the message on this phone.")
        }
    }

    func notify(_ text: LocalizedStringResource, status: BoardToastStatus = .neutral) {
        show(words(text), status: status)
    }

    func dismissToast() {
        toastTimer?.cancel()
        toast = nil
    }

    func words(for error: any Error) -> String {
        switch error as? CommandError {
        case .rejected(let reason): reason
        case .offline: words("Offline. It was not sent.")
        case .unconfirmed:
            words("The connection dropped. Check the state before you repeat it.")
        case nil: words("Could not save on this phone.")
        }
    }

    func words(_ text: LocalizedStringResource) -> String {
        var text = text
        text.locale = locale
        return String(localized: text)
    }

    private func show(_ text: String, status: BoardToastStatus = .neutral) {
        toastStatus = status
        toastRun += 1
        toast = text
        toastTimer?.cancel()
        toastTimer = Task {
            try await Task.sleep(for: .seconds(BoardMotion.toastLifetimeSeconds))
            toast = nil
        }
    }

    func show(agent: String) {
        agentsTab = .deployed
        agentPath = [.agent(agent)]
        sheet = .agents
    }

    func show(group: String) {
        agentsTab = .deployed
        agentPath = [.group(group)]
        sheet = .agents
    }

    func show(bot: String) {
        agentsTab = .bots
        agentPath = [.bot(bot)]
        sheet = .agents
    }

    func show(botGroup: String) {
        agentsTab = .bots
        agentPath = [.botGroup(botGroup)]
        sheet = .agents
    }

    func leave(agent: String) {
        if agentPath.last == .agent(agent) { agentPath = [] }
    }

    func leave(_ page: SettingsPage) {
        if settingsPath.last == page { settingsPath.removeLast() }
    }
}

extension URL {
    static func web(_ text: String?) -> URL? {
        guard let url = text.flatMap(URL.init(string:)), ["http", "https"].contains(url.scheme)
        else { return nil }
        return url
    }
}

extension Bundle {
    var version: String {
        object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0"
    }
}
