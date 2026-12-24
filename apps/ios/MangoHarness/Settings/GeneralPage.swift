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
                InfoRow(title: Text("Theme"), note: Text("Dark, light or system.")) {
                    Segments(
                        label: "Theme",
                        options: [.dark, .light, .system],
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
                        .type(14, .medium)
                        .foregroundStyle(isOn ? Theme.text : Theme.muted)
                        .padding(.horizontal, 10)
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
        let providers = client.workspace.providers.deduplicated
        SettingsScaffold(
            title: Text("Providers"), subtitle: "Usage per provider in the current window."
        ) {
            VStack(spacing: 0) {
                ForEach(providers) { provider in
                    Hairline()
                    ProviderDetailRow(provider: provider)
                }
                Hairline()
            }
            .padding(.top, 12)
        }
        .task { if client.link == .online { app.perform(.providers(.refreshUsage)) } }
    }
}

private struct ProviderDetailRow: View {
    let provider: Providers.Provider

    private var modelPreview: String {
        let top = provider.models.prefix(3).map { provider.displayName(for: $0) }
        let extra = max(0, provider.models.count - top.count)
        let joined = top.joined(separator: ", ")
        return extra > 0 ? "\(joined) +\(extra)" : joined
    }

    var body: some View {
        let title =
            provider.label.isEmpty
            ? Providers.displayLabel(for: provider.id)
            : Providers.displayLabel(for: provider.label)
        let program = Providers.programName(for: provider.id)
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 12) {
                ProviderBadge(providerId: provider.id, size: 32)
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: title).type(16, .semibold).foregroundStyle(Theme.text)
                    HStack(spacing: 5) {
                        Text(verbatim: program).mono(12)
                        Text(verbatim: "·")
                        Text(provider.available ? "Available" : "Not available")
                    }
                    .type(13)
                    .foregroundStyle(Theme.muted)
                    if !modelPreview.isEmpty {
                        Text(verbatim: modelPreview)
                            .type(12.5)
                            .foregroundStyle(Theme.text3)
                            .lineLimit(1)
                    }
                }
                Spacer(minLength: 4)
                HStack(spacing: 6) {
                    Dot(color: provider.available ? Theme.green : Theme.muted)
                    if let usage = provider.usage {
                        Text("\(usage.usedPct)% used").mono(13).foregroundStyle(Theme.text2)
                    } else {
                        Text(provider.available ? "Available" : "Not available")
                            .type(13)
                            .foregroundStyle(Theme.muted)
                    }
                }
            }
            if let usage = provider.usage {
                Ticking(every: 60) { now in
                    UsageWindowBars(providerId: provider.id, usage: usage, now: now)
                }
                .padding(.leading, 44)
            }
        }
        .padding(.vertical, 14)
    }
}

struct BrowserPage: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @Environment(\.locale) private var locale

    var body: some View {
        let browser = client.workspace.settings.browser
        let hosts = Set(client.workspace.browser.sessions.map { Prose.address($0.url).host })
            .subtracting(["about:blank"]).sorted()
        SettingsScaffold(
            title: Text("Browser session"), subtitle: "One session for every agent."
        ) {
            VStack(spacing: 0) {
                InfoRow(
                    title: Text("Shared session"),
                    note: Text("Cookies and logins are kept across agents.")
                ) {
                    Toggle(
                        "Shared session",
                        isOn: Binding(
                            get: { browser.sharedProfile },
                            set: { nextValue in
                                var next = browser
                                next.sharedProfile = nextValue
                                app.perform(.settings(.setBrowser(next)))
                            }
                        )
                    )
                    .labelsHidden()
                    .tint(Theme.greenButton)
                }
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
