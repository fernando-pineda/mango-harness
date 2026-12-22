import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

struct GeneralPage: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client

    var body: some View {
        let general = client.workspace.settings.general
        SettingsScaffold(
            title: Text("General"), subtitle: "Appearance, updates and sync."
        ) {
            VStack(spacing: 0) {
                InfoRow(title: Text("Theme"), note: Text("Dark or light.")) {
                    Segments(
                        label: "Theme",
                        options: [.dark, .light],
                        selection: general.theme,
                        name: { Text($0.label) }
                    ) { theme in
                        var next = general
                        next.theme = theme
                        app.perform(.settings(.setGeneral(next)))
                    }
                }
                InfoRow(
                    title: Text("Auto-update"),
                    note: Text(
                        "Updates the client and the daemon together · no notifications · no version mismatch"
                    )
                ) {
                    HStack(spacing: 7) {
                        Dot(color: Theme.green)
                        Text("Always on")
                    }
                }
                InfoRow(
                    title: Text("Sync"),
                    note: Text("All your devices always see the same state")
                ) { Text("Continuous") }
                InfoRow(
                    title: Text("Language"), note: Text("Interface language."), isLast: true
                ) {
                    Segments(
                        label: "Language",
                        options: ["en", "es"],
                        selection: app.language,
                        name: { Text(verbatim: $0 == "es" ? "Español" : "English") }
                    ) { language in
                        var next = general
                        next.language = language
                        app.perform(.settings(.setGeneral(next)))
                    }
                }
            }
            .padding(.top, 12)
        }
    }
}

private struct Segments<Value: Hashable>: View {
    let label: LocalizedStringKey
    let options: [Value]
    let selection: Value
    let name: (Value) -> Text
    let choose: (Value) -> Void

    var body: some View {
        HStack(spacing: 0) {
            ForEach(options, id: \.self) { option in
                let isOn = option == selection
                Button {
                    choose(option)
                } label: {
                    name(option)
                        .type(14.5, .medium)
                        .foregroundStyle(isOn ? Theme.text : Theme.muted)
                        .padding(.horizontal, 13)
                        .frame(minHeight: 36)
                        .background {
                            if isOn {
                                RoundedRectangle(cornerRadius: 9).fill(Theme.segment)
                                    .shadow(color: .black.opacity(0.14), radius: 1, y: 1)
                            }
                        }
                        .contentShape(.rect.inset(by: -4))
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(isOn ? .isSelected : [])
            }
        }
        .padding(3)
        .background(Theme.search, in: .rect(cornerRadius: 11))
        .accessibilityElement(children: .contain)
        .accessibilityLabel(label)
    }
}

struct ProvidersPage: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client

    var body: some View {
        let providers = client.workspace.providers.providers
        SettingsScaffold(
            title: Text("Providers"), subtitle: "Usage per provider in the current window."
        ) {
            VStack(spacing: 0) {
                ForEach(providers) { provider in
                    Ticking(every: 60) { now in
                        InfoRow(
                            title: Text(provider.id), note: provider.windowNote(now: now),
                            isLast: provider.id == providers.last?.id
                        ) {
                            if let usage = provider.usage { Text("\(usage.usedPct)% used") }
                        }
                    }
                }
            }
            .padding(.top, 12)
        }
        .task { if client.link == .online { app.perform(.providers(.refreshUsage)) } }
    }
}

struct BrowserPage: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.locale) private var locale

    var body: some View {
        let isShared = client.workspace.settings.browser.sharedProfile
        let hosts = Set(client.workspace.browser.sessions.map { Prose.address($0.url).host })
            .subtracting(["about:blank"]).sorted()
        SettingsScaffold(
            title: Text("Browser session"), subtitle: "One session for every agent."
        ) {
            VStack(spacing: 0) {
                InfoRow(
                    title: Text("Shared session"),
                    note: Text("Cookies and logins are kept across agents.")
                ) { Text(isShared ? "On" : "Off") }
                InfoRow(
                    title: Text("Open sites"),
                    note: hosts.isEmpty
                        ? Text("No agent is using the browser now.")
                        : Text(hosts.formatted(.list(type: .and).locale(locale))),
                    isLast: true
                ) { Text("\(hosts.count) sites") }
            }
            .padding(.top, 12)
        }
    }
}
