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
            let isEmpty = ["empty-idle", "bots-empty"].contains(scene)
            let data = try! Data(
                contentsOf: demo.appending(path: isEmpty ? "empty.json" : "demo.json"))
            var state = try! Wire.decoder().decode(WorkspaceState.self, from: data)
            if value("-theme") == "light" {
                state.settings.general.theme = .light
            } else if value("-theme") == "dark" {
                state.settings.general.theme = .dark
            }
            state.settings.general.language = value("-lang") ?? "es"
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
            case "usage-popover":
                chat.isUsageOpen = true
            case "bots-home", "bots-empty", "empty-idle":
                pages = []
            case "create-bot":
                pages = []
                isCreateBotOpen = true
            case "bot-chat":
                show(bot: "bot-sol")
            case "bot-group-chat":
                show(botGroup: "bot-group-growth")
            case "browser-live", "browser-control":
                browser = "bot-sol"
            case "journeys-list":
                pages = [.journeys]
            case "journey-viewer":
                pages = [.journeys, .journey("kinal-onboarding")]
            case _ where scene.hasPrefix("settings-"):
                sheet = .settings
                settingsPath =
                    switch scene.dropFirst("settings-".count) {
                    case "general": [.general]
                    case "projects": [.projects]
                    case "project-edit": [.projects, .project("kinal-web")]
                    case "providers": [.providers]
                    case "browser": [.browser]
                    case "connectors": [.connectors]
                    case "connector-tools": [.connectors, .connector("slack")]
                    case "machines": [.machines]
                    default: []
                    }
            default: break
            }
        }
    }
#endif
