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
                    BoardSegmentedControl(
                        label: "Theme",
                        options: [Settings.Theme.dark, .light, .system],
                        selection: general.theme,
                        title: { Text($0.label) }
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
                        BoardStatusDot(tone: .green)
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
                    BoardSegmentedControl(
                        label: "Language",
                        options: ["en", "es"],
                        selection: app.language,
                        title: { Text(verbatim: $0 == "es" ? "Español" : "English") }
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
            HStack(spacing: 14) {
                ProviderIconTile(providerId: provider.id)
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: title)
                        .boardFont(.bodyMedium)
                        .foregroundStyle(Board.textPrimary)
                    HStack(spacing: 5) {
                        Text(verbatim: program).mono(12)
                        Text(verbatim: "·")
                        Text(provider.available ? "Available" : "Not available")
                    }
                    .boardFont(.body2Regular)
                    .foregroundStyle(Board.textSecondary)
                    if !modelPreview.isEmpty {
                        Text(verbatim: modelPreview)
                            .boardFont(.caption1Regular)
                            .foregroundStyle(Board.textTertiary)
                            .lineLimit(1)
                    }
                }
                Spacer(minLength: 4)
                HStack(spacing: 6) {
                    BoardStatusDot(tone: provider.available ? .green : .gray)
                    if let usage = provider.usage {
                        Text("\(usage.usedPct)% used")
                            .boardFont(.body2Medium)
                            .foregroundStyle(Board.textSecondary)
                    } else {
                        Text(provider.available ? "Available" : "Not available")
                            .boardFont(.body2Regular)
                            .foregroundStyle(Board.textSecondary)
                    }
                }
            }
            if let usage = provider.usage {
                Ticking(every: 60) { now in
                    UsageWindowBars(providerId: provider.id, usage: usage, now: now)
                }
                .padding(.leading, 46)
            }
        }
        .padding(.vertical, 12)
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
                    BoardSwitch(
                        label: "Shared session",
                        isOn: Binding(
                            get: { browser.sharedProfile },
                            set: { nextValue in
                                var next = browser
                                next.sharedProfile = nextValue
                                app.perform(.settings(.setBrowser(next)))
                            }
                        )
                    )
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
