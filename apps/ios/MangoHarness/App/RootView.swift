import HarnessPresentation
import HarnessSync
import SwiftUI
import UserNotifications

struct RootView: View {
    private struct Registration: Equatable {
        let token: String?
        let isOnline: Bool
    }

    @Environment(AppModel.self) private var app
    @Environment(\.scenePhase) private var phase
    @Environment(\.frozenNow) private var frozenNow

    var body: some View {
        @Bindable var app = app
        Group {
            if let client = app.client {
                NavigationStack(path: $app.pages) {
                    BotsHomeView()
                        .navigationDestination(for: AppModel.Page.self) { page in
                            switch page {
                            case .bot(let id): BotDetailView(id: id)
                            case .botGroup(let id): BotGroupDetailView(id: id)
                            case .journeys: JourneysView()
                            case .journey(let id): JourneyView(id: id)
                            }
                        }
                }
                .sheet(item: $app.sheet) { sheet in
                    Group {
                        switch sheet {
                        case .settings: SettingsSheet()
                        }
                    }
                    .toast(isEnabled: app.browser == nil)
                    .preferredColorScheme(client.colorScheme)
                    .sheet(item: $app.viewingFile) { target in
                        FileViewerSheet(target: target)
                            .preferredColorScheme(client.colorScheme)
                    }
                }
                .sheet(
                    item: Binding(
                        get: { app.sheet == nil ? app.viewingFile : nil },
                        set: { if $0 == nil { app.viewingFile = nil } }
                    )
                ) { target in
                    FileViewerSheet(target: target)
                        .preferredColorScheme(client.colorScheme)
                }
                .fullScreenCover(
                    isPresented: Binding(
                        get: { app.browser != nil },
                        set: { if !$0 { app.browser = nil } }
                    )
                ) {
                    if let agent = app.browser {
                        BrowserView(agent: agent)
                            .preferredColorScheme(client.colorScheme)
                    }
                }
                .environment(client)
                .preferredColorScheme(client.colorScheme)
                .onChange(of: client.link) { _, link in
                    if link == .unauthorized { app.forget() }
                }
                .task(id: client.link) {
                    if client.link == .online, frozenNow == nil { await app.askToNotify() }
                }
                .task(id: Registration(token: app.pushToken, isOnline: client.link == .online)) {
                    if client.link == .online { await app.registerToNotify() }
                }
                .task(id: openGateSignature(for: client)) {
                    if client.hasState, frozenNow == nil {
                        await app.pruneResolvedGateNotifications(in: client.workspace.agents)
                    }
                }
            } else {
                ConnectView()
            }
        }
        .toast(isEnabled: app.sheet == nil && app.browser == nil)
        .tint(Theme.blue)
        .environment(\.locale, app.locale)
        .onChange(of: app.client?.language, initial: true) { _, language in
            if let language { app.speak(language) }
        }
        .task { app.restore() }
        .onChange(of: phase) { _, phase in
            guard let client = app.client, frozenNow == nil else { return }
            Task {
                switch phase {
                case .active:
                    UNUserNotificationCenter.current().removeAllDeliveredNotifications()
                    await client.enterForeground()
                case .background: await app.rest(client)
                default: break
                }
            }
        }
        .onOpenURL { url in
            if let link = PairingLink(url.absoluteString) {
                app.confirm(link)
            } else {
                app.notify("That link is not from Mango Harness.")
            }
        }
    }

    private func openGateSignature(for client: SyncClient) -> [String] {
        guard client.hasState else { return [] }
        return client.workspace.agents.agents
            .compactMap { agent -> String? in
                guard agent.status == .gate, let gateID = agent.gateID else { return nil }
                return "\(agent.id)/\(gateID)"
            }
            .sorted()
    }
}

extension AppModel {
    func rest(_ client: SyncClient) async {
        do {
            try await client.enterBackground()
        } catch {
            notify("Could not save the state.")
        }
    }

    func pair(_ text: String) async -> LocalizedStringResource? {
        await pair(text, as: UIDevice.current.name)
    }

    func confirm(_ link: PairingLink) {
        let message: LocalizedStringResource =
            client == nil
            ? "Continue only if you made this link on your own desktop."
            : "This phone will leave the daemon it uses now and lose its queued messages. Continue only if you made this link on your own desktop."
        let alert = UIAlertController(
            title: words("Connect to \(link.daemon.host() ?? "")?"), message: words(message),
            preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: words("Cancel"), style: .cancel))
        alert.addAction(
            UIAlertAction(title: words("Connect"), style: .default) { _ in
                Task {
                    if let problem = await self.pair(link, as: UIDevice.current.name) {
                        self.notify(problem)
                    }
                }
            })
        UIApplication.shared.topController?.present(alert, animated: true)
    }
}

extension UIApplication {
    fileprivate var topController: UIViewController? {
        let windows = connectedScenes.compactMap { $0 as? UIWindowScene }.flatMap(\.windows)
        var top = (windows.first(where: \.isKeyWindow) ?? windows.first)?.rootViewController
        while let next = top?.presentedViewController { top = next }
        return top
    }
}

extension SyncClient {
    var language: String? { hasState ? workspace.settings.general.language : nil }

    var colorScheme: ColorScheme? {
        guard hasState else { return nil }
        return switch workspace.settings.general.theme {
        case .dark: .dark
        case .light: .light
        case .system: nil
        }
    }
}

extension EnvironmentValues {
    @Entry var frozenNow: Int?
}

struct Ticking<Content: View>: View {
    @Environment(\.frozenNow) private var frozenNow
    var every: TimeInterval = 1
    @ViewBuilder let content: (Int) -> Content

    var body: some View {
        if let frozenNow {
            content(frozenNow)
        } else {
            TimelineView(.periodic(from: .now, by: every)) { content($0.date.milliseconds) }
        }
    }
}
