import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

struct GeneralPage: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var isProviderPickerOpen = false

    var body: some View {
        let settings = client.workspace.settings
        let general = settings.general
        let rules = settings.rules
        let chief = settings.chief
        let providers = client.workspace.providers.deduplicated
        let providerId = Providers.canonicalId(chief.provider.isEmpty ? "anthropic" : chief.provider)
        let providerInfo = providers.first { Providers.canonicalId($0.id) == providerId }
        let savedConfig = settings.providerConfig(for: providerId)
        let configuredModel = savedConfig?.defaultModel ?? ""
        let currentModel =
            configuredModel.isEmpty ? (providerInfo?.models.first ?? "") : configuredModel
        let modelDisplay =
            currentModel.isEmpty
            ? Providers.displayLabel(for: providerId)
            : (providerInfo?.displayName(for: currentModel) ?? currentModel)
        let currentEffort =
            chief.effort.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            ? ""
            : (Providers.reconcileEffort(chief.effort, for: currentModel, provider: providerInfo)
                ?? "")

        let learning = chief.selfLearning
        let learningProviderId = Providers.canonicalId(learning.provider)
        let learningProviders = SettingsDefaults.learningProviderIds(
            providers: providers, settings: settings)
        let learningProviderInfo = providers.first {
            Providers.canonicalId($0.id) == learningProviderId
        }
        let learningModels = SettingsDefaults.models(
            for: learningProviderId, providers: providers, settings: settings)
        let learningPickerLayout =
            typeSize.isAccessibilitySize
            ? AnyLayout(VStackLayout(alignment: .leading, spacing: 12))
            : AnyLayout(HStackLayout(alignment: .top, spacing: 12))

        SettingsScaffold(
            title: Text("General"),
            subtitle: "Appearance, defaults, learning, auto-compaction, updates and sync."
        ) {
            VStack(alignment: .leading, spacing: 0) {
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
                    Text("Always on")
                }
                InfoRow(
                    title: Text("Sync"),
                    note: Text("All your devices always see the same state")
                ) { Text("Continuous") }
                InfoRow(
                    title: Text("Language"), note: Text("Interface language.")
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
                InfoRow(
                    title: Text("Auto-compaction"),
                    note: Text("Compacts the context when it reaches the threshold.")
                ) {
                    BoardSwitch(
                        label: "Auto-compaction",
                        isOn: Binding(
                            get: { rules.autoCompact },
                            set: { nextValue in
                                var next = rules
                                next.autoCompact = nextValue
                                app.perform(.settings(.setRules(next)))
                            }
                        )
                    )
                }
                VStack(spacing: 0) {
                    Hairline()
                    VStack(alignment: .leading, spacing: 10) {
                        Text("Context threshold")
                            .type(16)
                            .foregroundStyle(Theme.text)
                        BoardSegmentedControl(
                            label: "Auto-compaction threshold",
                            options: [70, 75, 80, 85, 90],
                            selection: rules.compactThresholdPct,
                            title: { Text(verbatim: "\($0)%") }
                        ) { pct in
                            var next = rules
                            next.compactThresholdPct = pct
                            app.perform(.settings(.setRules(next)))
                        }
                        .disabled(!rules.autoCompact)
                        .opacity(rules.autoCompact ? 1 : 0.45)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.vertical, 12)
                    Hairline()
                }
                .accessibilityElement(children: .contain)

                Hairline()
                VStack(alignment: .leading, spacing: 8) {
                    FieldLabel(text: "Default provider").accessibilityHidden(true)
                    ProviderTriggerButton(
                        providerId: providerId,
                        modelName: modelDisplay,
                        effort: currentEffort,
                        style: .field,
                        isOpen: isProviderPickerOpen,
                        accessibilityTitle: "Default provider"
                    ) {
                        isProviderPickerOpen = true
                    }
                    Help(text: "Starting provider, model and effort for new bots.")
                }
                .padding(.vertical, 16)

                Hairline()
                VStack(alignment: .leading, spacing: 14) {
                    ToggleRow(
                        title: "Self-learning",
                        isOn: Binding(
                            get: { learning.enabled },
                            set: { nextOn in
                                let next = SettingsDefaults.togglingLearning(
                                    chief, enabled: nextOn, providers: providers, settings: settings)
                                app.perform(.settings(.setChief(next)))
                            }
                        )
                    )
                    learningPickerLayout {
                        ChoiceField(
                            label: "Provider",
                            options: learningProviders,
                            selection: Binding {
                                learningProviderId
                            } set: { id in
                                let next = SettingsDefaults.selectingLearningProvider(
                                    chief, providerId: id, providers: providers, settings: settings)
                                app.perform(.settings(.setChief(next)))
                            },
                            displayName: { Providers.displayLabel(for: $0) }
                        ) { id in
                            ProviderBadge(providerId: id, size: 14)
                        }
                        ChoiceField(
                            label: "Model",
                            options: learningModels,
                            selection: Binding {
                                learning.model
                            } set: { model in
                                var next = chief
                                next.selfLearning.model = model
                                app.perform(.settings(.setChief(next)))
                            },
                            displayName: { learningProviderInfo?.displayName(for: $0) ?? $0 }
                        )
                    }
                    .disabled(!learning.enabled)
                    .opacity(learning.enabled ? 1 : 0.5)
                    Help(
                        text:
                            "Reviews mistakes after each task and improves memories and wiki in the background."
                    )
                    .opacity(learning.enabled ? 1 : 0.5)
                }
                .padding(.vertical, 16)
                Hairline()
            }
            .padding(.top, 12)
        }
        .sheet(isPresented: $isProviderPickerOpen) {
            ProviderPickerSheet(
                providers: providers,
                selectedProvider: providerId,
                selectedModel: currentModel,
                selectedEffort: currentEffort,
                defaultModels: ProviderPickerSheet.defaultModels(from: settings.providers),
                onSelectProvider: { id in
                    let canonical = Providers.canonicalId(id)
                    let currentSettings = client.workspace.settings
                    let nextModel = currentSettings.providerConfig(for: canonical)?.defaultModel ?? ""
                    let nextInfo = client.workspace.providers.deduplicated.first {
                        Providers.canonicalId($0.id) == canonical
                    }
                    var next = currentSettings.chief
                    next.provider = canonical
                    next.effort =
                        next.effort.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                        ? ""
                        : (Providers.reconcileEffort(
                            next.effort, for: nextModel, provider: nextInfo
                        ) ?? "")
                    app.perform(.settings(.setChief(next)))
                },
                onSelectModel: { chosenProvider, model in
                    let canonical = Providers.canonicalId(chosenProvider)
                    let currentSettings = client.workspace.settings
                    let nextInfo = client.workspace.providers.deduplicated.first {
                        Providers.canonicalId($0.id) == canonical
                    }
                    let existing = currentSettings.providerConfig(for: canonical)
                    let rawCfgEffort = existing?.defaultEffort ?? currentEffort
                    let reconciledCfgEffort =
                        rawCfgEffort.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                        ? ""
                        : (Providers.reconcileEffort(
                            rawCfgEffort, for: model, provider: nextInfo
                        ) ?? "")
                    var cfg =
                        existing
                        ?? Settings.ProviderConfig(
                            id: canonical, enabled: true, command: "",
                            defaultModel: model, defaultEffort: reconciledCfgEffort)
                    cfg.defaultModel = model
                    cfg.defaultEffort = reconciledCfgEffort
                    app.perform(.settings(.setProvider(cfg)))
                    let currentChief = currentSettings.chief
                    let reconciledChiefEffort =
                        currentChief.effort.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                        ? ""
                        : (Providers.reconcileEffort(
                            currentChief.effort, for: model, provider: nextInfo
                        ) ?? "")
                    if Providers.canonicalId(currentChief.provider) != canonical
                        || reconciledChiefEffort != currentChief.effort
                    {
                        var next = currentChief
                        next.provider = canonical
                        next.effort = reconciledChiefEffort
                        app.perform(.settings(.setChief(next)))
                    }
                },
                onSelectEffort: { effort in
                    var next = client.workspace.settings.chief
                    next.effort = effort
                    app.perform(.settings(.setChief(next)))
                    let activeProvider = Providers.canonicalId(
                        next.provider.isEmpty ? "anthropic" : next.provider)
                    let existing = client.workspace.settings.providerConfig(for: activeProvider)
                    var cfg =
                        existing
                        ?? Settings.ProviderConfig(
                            id: activeProvider, enabled: true, command: "",
                            defaultModel: "", defaultEffort: effort)
                    cfg.defaultEffort = effort
                    app.perform(.settings(.setProvider(cfg)))
                }
            )
            .preferredColorScheme(client.colorScheme)
        }
    }
}

struct ProvidersPage: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @State private var registryQuery = ""

    var body: some View {
        let providers = client.workspace.providers.deduplicated
        let q = registryQuery.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let registry = client.workspace.providers.registry.filter { entry in
            q.isEmpty
                || entry.name.lowercased().contains(q)
                || entry.id.lowercased().contains(q)
                || entry.description.lowercased().contains(q)
        }
        let rules = client.workspace.settings.rules
        SettingsScaffold(
            title: Text("Providers"), subtitle: "Usage per provider in the current window."
        ) {
            VStack(alignment: .leading, spacing: 0) {
                ForEach(providers) { provider in
                    Hairline()
                    ProviderDetailRow(provider: provider)
                }
                Hairline()

                HStack(alignment: .center, spacing: 10) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Provider Registry")
                            .boardFont(.bodyMedium)
                            .foregroundStyle(Board.textPrimary)
                        Text("Install, launch and update providers from the remote catalog automatically.")
                            .boardFont(.caption1Regular)
                            .foregroundStyle(Board.textTertiary)
                    }
                    Spacer(minLength: 8)
                    Button("Sync catalog") {
                        app.perform(.providers(.syncRegistry))
                    }
                    .buttonStyle(BoardButtonStyle(kind: .secondary, size: .small))
                }
                .padding(.top, 20)
                .padding(.bottom, 10)

                InfoRow(
                    title: Text("Auto-update providers"),
                    note: Text("Keep installed registry providers up to date automatically."),
                    isLast: true
                ) {
                    BoardSwitch(
                        label: "Auto-update providers",
                        isOn: Binding(
                            get: { rules.autoUpdateProviders },
                            set: { nextValue in
                                var next = rules
                                next.autoUpdateProviders = nextValue
                                app.perform(.settings(.setRules(next)))
                            }
                        )
                    )
                }

                SearchField(prompt: "Search providers...", text: $registryQuery, size: .small)
                    .padding(.vertical, 8)

                if registry.isEmpty {
                    Text("No registry providers match your search.")
                        .boardFont(.body2Regular)
                        .foregroundStyle(Board.textTertiary)
                        .padding(.vertical, 14)
                } else {
                    ForEach(registry) { entry in
                        Hairline()
                        HStack(spacing: 12) {
                            VStack(alignment: .leading, spacing: 2) {
                                Text(verbatim: entry.name)
                                    .boardFont(.bodyMedium)
                                    .foregroundStyle(Board.textPrimary)
                                Text(
                                    verbatim: entry.version.isEmpty
                                        ? entry.description
                                        : "v\(entry.version) · \(entry.description)"
                                )
                                .boardFont(.caption1Regular)
                                .foregroundStyle(Board.textTertiary)
                                .lineLimit(2)
                            }
                            Spacer(minLength: 8)
                            if entry.updateAvailable != nil {
                                Button("Update") {
                                    app.perform(.providers(.updateRegistryProvider(id: entry.id)))
                                }
                                .buttonStyle(BoardButtonStyle(kind: .primary, size: .small))
                            } else if entry.installed {
                                Text("Installed")
                                    .boardFont(.body2Regular)
                                    .foregroundStyle(Board.textSecondary)
                            } else {
                                Button("Install") {
                                    app.perform(.providers(.installRegistryProvider(id: entry.id)))
                                }
                                .buttonStyle(BoardButtonStyle(kind: .secondary, size: .small))
                            }
                        }
                        .padding(.vertical, 10)
                    }
                    Hairline()
                }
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

    private func unavailableStatusLabel(for provider: Providers.Provider) -> LocalizedStringKey {
        switch provider.unavailableReason?.code {
        case .disabled: return "Disabled"
        case .notInstalled: return "Not installed"
        default: return "Unavailable"
        }
    }

    private func unavailableReasonText(for reason: Providers.UnavailableReason) -> Text {
        switch reason.code {
        case .disabled:
            return Text("Turned off in Settings")
        case .notSupported:
            return Text("Not yet supported: its CLI cannot apply session rules yet")
        case .notInstalled:
            return Text("CLI is not installed on the daemon machine")
        case .invalidCommand:
            return Text("Configured command has an unclosed quote")
        case .customCommand:
            return Text("Only starts with its default command because of session rules")
        case .oldCli:
            if let reported = reason.reported, !reported.isEmpty,
                let needed = reason.needed, !needed.isEmpty
            {
                return Text("CLI v\(reported) is too old; needs v\(needed) or newer")
            }
            return Text("CLI version is too old for session rules")
        case .signInRequired:
            return Text("Sign in with its CLI to use this provider")
        case .timedOut:
            return Text("Did not respond in time; check that its CLI is signed in")
        case .noModels:
            return Text("No models available; check its API key or CLI login")
        case .startFailed:
            return Text("CLI could not be started")
        case .rulesFailed:
            return Text("Session rules could not be applied; check the daemon log")
        case .refused:
            if let msg = reason.safeMessage {
                return Text("Provider refused the request: \(msg)")
            }
            return Text("Provider refused the request")
        case .failed:
            if let msg = reason.safeMessage {
                return Text(verbatim: msg)
            }
            return Text("Provider failed to respond; check the daemon log")
        case .unknown:
            if let msg = reason.safeMessage {
                return Text(verbatim: msg)
            }
            return Text("Provider is currently unavailable; check the daemon log")
        }
    }

    var body: some View {
        let title =
            provider.label.isEmpty
            ? Providers.displayLabel(for: provider.id)
            : Providers.displayLabel(for: provider.label)
        let program = Providers.programName(for: provider.id)
        let statusLabel: LocalizedStringKey =
            provider.available ? "Available" : unavailableStatusLabel(for: provider)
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
                        Text(statusLabel)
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
                if let usage = provider.usage {
                    Text("\(usage.usedPct)% used")
                        .boardFont(.body2Medium)
                        .foregroundStyle(Board.textSecondary)
                } else {
                    Text(statusLabel)
                        .boardFont(.body2Regular)
                        .foregroundStyle(Board.textSecondary)
                }
            }
            if !provider.available, let reason = provider.unavailableReason {
                unavailableReasonText(for: reason)
                    .boardFont(.caption1Regular)
                    .foregroundStyle(reason.code == .disabled ? Board.textTertiary : Theme.amber)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.leading, 46)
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
