#if DEBUG
    import Foundation
    import HarnessProtocol
    import HarnessSync
    import UIKit

    struct DemoScene {
        let app: AppModel
        let now: Int

        init?(arguments: [String]) {
            func value(_ name: String) -> String? {
                arguments.firstIndex(of: name).flatMap { index in
                    arguments.indices.contains(index + 1) ? arguments[index + 1] : nil
                }
            }
            guard let scene = value("-scene"), let folder = value("-demo") else { return nil }
            let demo = URL(filePath: folder, directoryHint: .isDirectory)
            let isEmpty = ["empty-idle", "agents-empty"].contains(scene)
            let data = try! Data(
                contentsOf: demo.appending(path: isEmpty ? "empty.json" : "demo.json"))
            var state = try! Wire.decoder().decode(WorkspaceState.self, from: data)
            if value("-theme") == "light" { state.settings.general.theme = .light }
            state.settings.general.language = value("-lang") ?? "es"
            if scene.hasPrefix("chief-") { state.learning.activeTasks = ["tito", "nori"] }
            if scene == "browser-control" { state.browser.sessions[0].controller = .owner }

            let storage = URL.temporaryDirectory.appending(path: "demo-\(UUID().uuidString)")
            app = AppModel(storage: storage)
            app.speak(state.settings.general.language)
            now = 1_798_368_360_000
            guard scene != "connect" else { return }
            let journal = try! LocalStore(directory: storage).loadJournal()
            let saved = SavedWorkspace(clientID: journal.clientID, seq: 1, state: state)
            try! JSONEncoder().encode(saved)
                .write(to: storage.appending(path: "workspace.json"))
            let daemon = scene == "offline" ? nil : value("-daemon").flatMap(URL.init)
            let endpoint = Endpoint(
                url: daemon ?? URL(string: "http://127.0.0.1:1")!, token: "demo")
            let client = try! app.open(endpoint)
            app.pose(scene, client: client)
        }
    }

    extension AppModel {
        fileprivate func pose(_ scene: String, client: SyncClient) {
            switch scene {
            case "offline":
                client.start()
                say(.text("Sí, aterrízalo en tres pantallas."))
            case "message-actions": settled { self.chat.focused = "m6" }
            case "voice-recording":
                chat.recorder.pose(
                    seconds: 4,
                    levels: (0..<38).map { Float(3 + $0 * 7 % 17) / 20 })
            case "usage-popover": chat.isUsageOpen = true
            case "watchers-popover": chat.isWatchersOpen = true
            case "command-palette": isPaletteOpen = true
            case "chief-memory-wiki": chat.isLearningOpen = true
            case "composer-dispatch":
                chat.draft = "#kinal-web "
                chat.isPickerOpen = true
                settled {
                    self.shown(UIView.self).first { $0 is any UITextInput }?.becomeFirstResponder()
                }
            case "agents-sheet", "agents-empty": sheet = .agents
            case "bots-home":
                agentsTab = .bots
                sheet = .agents
            case "bot-chat": show(bot: "bot-sol")
            case "bot-group-chat": show(botGroup: "bot-group-growth")
            case "filter-open": (sheet, isFilterOpen) = (.agents, true)
            case "filtered-active":
                agentFilter.status = .active
                sheet = .agents
            case "agent-pr": show(agent: "brisa")
            case "agent-visual": show(agent: "tito")
            case "agent-gate": show(agent: "nori")
            case "agent-request-changes":
                show(agent: "nori")
                try! client.requests.open("nori", gate: "gate-rls-audit")
                try! client.requests.write(
                    .text(
                        "Falta política explícita de DELETE solo para admin y validar que service_role siga leyendo audit_exports."
                    ), for: "nori")
            case "browser-live", "browser-control": (sheet, browser) = (.agents, "nico")
            case "journeys-list": pages = [.journeys]
            case "journey-viewer": pages = [.journeys, .journey("kinal-onboarding")]
            case _ where scene.hasPrefix("settings-"):
                sheet = .settings
                if scene == "settings-chief-learning" {
                    settled {
                        guard
                            let page = self.shown(UIScrollView.self)
                                .last(where: { $0.contentSize.height > $0.bounds.height + 300 })
                        else { return }
                        page.contentOffset.y =
                            page.contentSize.height - page.bounds.height
                            + page.adjustedContentInset.bottom
                    }
                }
                if scene == "settings-watchers" { connectorsTab = 1 }
                settingsPath =
                    switch scene.dropFirst("settings-".count) {
                    case "general": [.general]
                    case "chief", "chief-learning": [.chief]
                    case "agents": [.agents]
                    case "projects": [.projects]
                    case "project-edit": [.projects, .project("kinal-web")]
                    case "rules-skill": [.rules]
                    case "providers": [.providers]
                    case "browser": [.browser]
                    case "connectors", "watchers": [.connectors]
                    case "connector-tools": [.connectors, .connector("slack")]
                    case "machines": [.machines]
                    default: []
                    }
            default: break
            }
        }

        private func settled(_ action: @escaping () -> Void) {
            Task {
                try? await Task.sleep(for: .seconds(1))
                action()
            }
        }

        private func shown<Kind: UIView>(_ kind: Kind.Type) -> [Kind] {
            func search(_ view: UIView) -> [Kind] {
                [view as? Kind].compactMap(\.self) + view.subviews.flatMap(search)
            }
            return UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
                .flatMap(\.windows).flatMap(search)
        }
    }
#endif
