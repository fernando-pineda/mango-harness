import HarnessProtocol
import HarnessSync
import SwiftUI

struct WatchersTabContent: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @State private var editing: WatcherEditorTarget?

    var body: some View {
        let watchers = client.workspace.connectors.watchers
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 12) {
                Help(
                    text:
                        "Listen to external events, debounce bursts, and triage with a lightweight model."
                )
                Spacer(minLength: 8)
                Button("+ New watcher") { editing = WatcherEditorTarget(watcher: nil) }
                    .buttonStyle(SaveButtonStyle())
            }
            .padding(.top, 8)

            if watchers.isEmpty {
                Text("No watchers configured yet.")
                    .type(15)
                    .foregroundStyle(Theme.text3)
                    .padding(.vertical, 24)
            } else {
                VStack(spacing: 0) {
                    ForEach(watchers) { watcher in
                        Hairline()
                        WatcherRow(watcher: watcher) {
                            editing = WatcherEditorTarget(watcher: watcher)
                        }
                    }
                    Hairline()
                }
            }
        }
        .sheet(item: $editing) { target in
            WatcherEditorSheet(existing: target.watcher)
                .preferredColorScheme(client.colorScheme)
        }
    }
}

private struct WatcherEditorTarget: Identifiable {
    let id = UUID()
    let watcher: Connectors.Watcher?
}

private struct WatcherRow: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    let watcher: Connectors.Watcher
    let onEdit: () -> Void

    var body: some View {
        let info = client.workspace.providers.providers.first {
            Providers.canonicalId($0.id) == Providers.canonicalId(watcher.provider)
        }
        let modelLabel =
            watcher.model.isEmpty
            ? Providers.displayLabel(for: watcher.provider)
            : (info?.displayName(for: watcher.model) ?? watcher.model)

        HStack(alignment: .top, spacing: 12) {
            watcherSourceIcon(watcher.source)
            Button(action: onEdit) {
                VStack(alignment: .leading, spacing: 3) {
                    Text(verbatim: watcher.name)
                        .type(16, .semibold)
                        .foregroundStyle(Theme.text)
                        .lineLimit(1)
                    HStack(spacing: 6) {
                        Dot(color: watcher.statusColor, size: 6)
                        statusLabelView
                            .type(13, .medium)
                            .foregroundStyle(Theme.text2)
                            .layoutPriority(1)
                        Text(verbatim: "·").type(13).foregroundStyle(Theme.muted)
                        Text(verbatim: modelLabel)
                            .type(13)
                            .foregroundStyle(Theme.muted)
                    }
                    .lineLimit(1)
                    if let summary = watcher.lastSummary, !summary.isEmpty {
                        Text(verbatim: summary)
                            .type(13)
                            .foregroundStyle(Theme.text3)
                            .lineLimit(2)
                    } else if !watcher.filter.isEmpty {
                        Text(verbatim: watcher.filter)
                            .mono(11.5)
                            .foregroundStyle(Theme.muted)
                            .lineLimit(1)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            Toggle(
                "Enable \(watcher.name)",
                isOn: Binding(
                    get: { watcher.enabled },
                    set: { enabled in
                        app.perform(
                            .connectors(.setWatcherEnabled(id: watcher.id, enabled: enabled)))
                    }
                )
            )
            .labelsHidden()
            .tint(Theme.greenButton)
        }
        .padding(.vertical, 12)
    }

    @ViewBuilder
    private var statusLabelView: some View {
        if watcher.enabled, watcher.status == .escalated,
            let agentId = watcher.routedAgent, !agentId.isEmpty
        {
            let agentName =
                client.workspace.agents.agents.first(where: { $0.id == agentId })?.name ?? agentId
            Text("Updated agent") + Text(verbatim: " · \(agentName)")
        } else {
            Text(watcher.statusLabel)
        }
    }

    @ViewBuilder
    private func watcherSourceIcon(_ source: Connectors.WatcherSource) -> some View {
        switch source {
        case .github: ConnectorIcon(id: "github")
        case .slack: ConnectorIcon(id: "slack")
        case .sentry: ConnectorIcon(id: "sentry")
        case .webhook:
            Image(systemName: "globe")
                .font(.system(size: 16, weight: .medium))
                .foregroundStyle(Theme.text2)
                .frame(width: 38, height: 38)
                .background(Theme.search, in: .rect(cornerRadius: 11))
                .accessibilityHidden(true)
        }
    }
}

private struct WatcherEditorSheet: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    let existing: Connectors.Watcher?

    @State private var name = ""
    @State private var enabled = true
    @State private var source: Connectors.WatcherSource = .webhook
    @State private var connector = ""
    @State private var filter = ""
    @State private var events: [String] = []
    @State private var webhookEvents = ""
    @State private var channels = ""
    @State private var debounceSecs: UInt64 = 30
    @State private var pollSecs: UInt64 = 30
    @State private var provider = "anthropic"
    @State private var model = ""
    @State private var effort = "low"
    @State private var routing: Connectors.WatcherRouting = .notifyChiefIfActionable
    @State private var updateActiveAgents = true
    @State private var targetProject = ""
    @State private var instructions = ""
    @State private var secret = ""
    @State private var isProviderPickerOpen = false
    @State private var isDeleting = false

    private static let debounceChoices: [UInt64] = [5, 15, 30, 45, 60, 120]
    private static let pollChoices: [UInt64] = [0, 15, 30, 60, 120, 300]

    private var availablePollChoices: [UInt64] {
        Self.pollChoices.contains(pollSecs)
            ? Self.pollChoices
            : (Self.pollChoices + [pollSecs]).sorted()
    }

    var body: some View {
        let providers = client.workspace.providers.deduplicated
        let providerId = Providers.canonicalId(provider)
        let providerInfo = providers.first { Providers.canonicalId($0.id) == providerId }
        let modelDisplay =
            model.isEmpty
            ? Providers.displayLabel(for: providerId)
            : (providerInfo?.displayName(for: model) ?? model)

        VStack(spacing: 0) {
            HStack {
                Text(existing == nil ? "New watcher" : "Edit watcher")
                    .type(20, .bold)
                    .foregroundStyle(Theme.text)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                Button("Save", action: save).buttonStyle(SaveButtonStyle())
                IconButton(icon: "close", label: "Close", size: 18, width: 34) { dismiss() }
            }
            .padding(.top, 16)
            .padding(.horizontal, 16)
            .frame(minHeight: 54)

            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    LineField(label: "Name", text: $name)
                    VStack(alignment: .leading, spacing: 7) {
                        FieldLabel(text: "Source")
                        HStack(spacing: 6) {
                            ForEach(
                                [
                                    Connectors.WatcherSource.webhook, .github, .sentry, .slack,
                                ], id: \.self
                            ) { item in
                                let isOn = source == item
                                Button {
                                    if source != item {
                                        source = item
                                        events = item == .slack ? ["dm", "mention"] : []
                                        webhookEvents = ""
                                        channels = ""
                                    }
                                } label: {
                                    Text(item.label)
                                        .type(13.5, isOn ? .semibold : .medium)
                                        .foregroundStyle(isOn ? Theme.text : Theme.text2)
                                        .frame(maxWidth: .infinity, minHeight: 38)
                                        .background(
                                            isOn ? Theme.selected : .clear,
                                            in: .rect(cornerRadius: 10)
                                        )
                                        .overlay {
                                            RoundedRectangle(cornerRadius: 10)
                                                .strokeBorder(
                                                    isOn ? Theme.lineStrong : Theme.line)
                                        }
                                }
                                .buttonStyle(.plain)
                            }
                        }
                    }

                    LineField(label: "Connector", text: $connector)
                    eventsEditorSection
                    LineField(label: "Filter", text: $filter, isCode: true)

                    VStack(alignment: .leading, spacing: 7) {
                        FieldLabel(text: "Debounce")
                        HStack(spacing: 6) {
                            ForEach(Self.debounceChoices, id: \.self) { secs in
                                let isOn = debounceSecs == secs
                                Button {
                                    debounceSecs = secs
                                } label: {
                                    Text(verbatim: "\(secs)s")
                                        .mono(12.5, isOn ? .semibold : .regular)
                                        .foregroundStyle(isOn ? Theme.text : Theme.text2)
                                        .frame(maxWidth: .infinity, minHeight: 36)
                                        .background(
                                            isOn ? Theme.selected : .clear,
                                            in: .rect(cornerRadius: 9)
                                        )
                                        .overlay {
                                            RoundedRectangle(cornerRadius: 9)
                                                .strokeBorder(
                                                    isOn ? Theme.lineStrong : Theme.line)
                                        }
                                }
                                .buttonStyle(.plain)
                            }
                        }
                    }

                    VStack(alignment: .leading, spacing: 7) {
                        FieldLabel(text: "Poll interval")
                        HStack(spacing: 6) {
                            ForEach(availablePollChoices, id: \.self) { secs in
                                let isOn = pollSecs == secs
                                Button {
                                    pollSecs = secs
                                } label: {
                                    Group {
                                        if secs == 0 {
                                            Text("Manual")
                                                .type(12.5, isOn ? .semibold : .regular)
                                        } else {
                                            Text(verbatim: "\(secs)s")
                                                .mono(12.5, isOn ? .semibold : .regular)
                                        }
                                    }
                                    .foregroundStyle(isOn ? Theme.text : Theme.text2)
                                    .frame(maxWidth: .infinity, minHeight: 36)
                                    .background(
                                        isOn ? Theme.selected : .clear,
                                        in: .rect(cornerRadius: 9)
                                    )
                                    .overlay {
                                        RoundedRectangle(cornerRadius: 9)
                                            .strokeBorder(
                                                isOn ? Theme.lineStrong : Theme.line)
                                    }
                                }
                                .buttonStyle(.plain)
                            }
                        }
                    }

                    VStack(alignment: .leading, spacing: 7) {
                        FieldLabel(text: "Provider and effort")
                        Button {
                            isProviderPickerOpen = true
                        } label: {
                            HStack(spacing: 8) {
                                ProviderBadge(providerId: providerId, size: 18)
                                Text(verbatim: modelDisplay)
                                    .type(15.5, .medium)
                                    .foregroundStyle(Theme.text)
                                    .lineLimit(1)
                                Text(verbatim: "·").type(14).foregroundStyle(Theme.muted)
                                Text(effortLabel(effort))
                                    .type(14.5)
                                    .foregroundStyle(Theme.text2)
                                Spacer(minLength: 0)
                                Icon("chevron-down", 12).foregroundStyle(Theme.muted)
                            }
                            .padding(.horizontal, 13)
                            .frame(minHeight: 46)
                            .modifier(FieldBox(radius: 12))
                            .contentShape(.rect)
                        }
                        .buttonStyle(.plain)
                    }

                    VStack(alignment: .leading, spacing: 7) {
                        FieldLabel(text: "Routing")
                        VStack(spacing: 6) {
                            ForEach(
                                [
                                    Connectors.WatcherRouting.notifyChiefIfActionable,
                                    .alwaysNotifyChief,
                                    .dispatchToProject,
                                ], id: \.self
                            ) { option in
                                let isOn = routing == option
                                Button {
                                    routing = option
                                } label: {
                                    HStack {
                                        Text(option.label)
                                            .type(14.5, isOn ? .semibold : .regular)
                                            .foregroundStyle(Theme.text)
                                        Spacer()
                                        if isOn { Icon("check", 14).foregroundStyle(Theme.blue) }
                                    }
                                    .padding(.horizontal, 12)
                                    .frame(minHeight: 42)
                                    .background(
                                        isOn ? Theme.selected : .clear,
                                        in: .rect(cornerRadius: 10)
                                    )
                                    .overlay {
                                        RoundedRectangle(cornerRadius: 10)
                                            .strokeBorder(isOn ? Theme.lineStrong : Theme.line)
                                    }
                                }
                                .buttonStyle(.plain)
                            }
                        }
                    }

                    VStack(alignment: .leading, spacing: 6) {
                        ToggleRow(title: "Update running agents", isOn: $updateActiveAgents)
                        Help(
                            text:
                                "Send matching follow-ups as live notes to running agents instead of starting a new one."
                        )
                    }

                    if !client.workspace.settings.projects.isEmpty {
                        ChoiceField(
                            label: "Target project",
                            options: [""] + client.workspace.settings.projects.map(\.id),
                            selection: $targetProject)
                    }

                    VStack(alignment: .leading, spacing: 7) {
                        AreaField(label: "Instructions", text: $instructions)
                        Help(text: "Guides how the watcher triages incoming events.")
                    }

                    LineField(
                        label: existing?.hasSecret == true
                            ? "Webhook secret (saved)" : "Webhook secret",
                        text: $secret, isCode: true, isSecret: true)

                    if existing != nil {
                        Button("Delete watcher") { isDeleting = true }
                            .buttonStyle(.plain)
                            .type(15, .medium)
                            .foregroundStyle(Theme.red)
                            .frame(minHeight: 44)
                    }
                }
                .padding(.horizontal, 16)
                .padding(.top, 8)
                .padding(.bottom, 24)
            }
            .scrollIndicators(.hidden)
            .scrollDismissesKeyboard(.interactively)
        }
        .background(Theme.canvas)
        .toast()
        .confirmationDialog(
            "Delete \(existing?.name ?? "")?", isPresented: $isDeleting,
            titleVisibility: .visible
        ) {
            if let existing {
                Button("Delete watcher", role: .destructive) {
                    Task {
                        if await app.attempt(
                            .connectors(.removeWatcher(id: existing.id)),
                            done: "Watcher removed")
                        {
                            dismiss()
                        }
                    }
                }
            }
        }
        .presentationDetents([.large])
        .presentationDragIndicator(.visible)
        .presentationCornerRadius(22)
        .presentationBackground(Theme.canvas)
        .onAppear { loadInitial() }
        .sheet(isPresented: $isProviderPickerOpen) {
            ProviderPickerSheet(
                providers: providers,
                selectedProvider: providerId,
                selectedModel: model,
                selectedEffort: effort,
                onSelectProvider: { next in
                    provider = next
                    let info = providers.first { Providers.canonicalId($0.id) == next }
                    model = info?.models.first ?? ""
                },
                onSelectModel: { _, chosen in model = chosen },
                onSelectEffort: { effort = $0 }
            )
            .preferredColorScheme(client.colorScheme)
        }
    }

    @ViewBuilder
    private var eventsEditorSection: some View {
        switch source {
        case .slack:
            VStack(alignment: .leading, spacing: 10) {
                VStack(alignment: .leading, spacing: 7) {
                    FieldLabel(text: "Events to listen")
                    VStack(spacing: 6) {
                        eventToggleRow(id: "dm", label: "DMs")
                        eventToggleRow(id: "mention", label: "@mentions")
                        eventToggleRow(id: "channel_messages", label: "Channel messages")
                    }
                }
                if events.contains("channel_messages")
                    || !channels.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                {
                    VStack(alignment: .leading, spacing: 7) {
                        LineField(label: "Channels", text: $channels, isCode: true)
                        Help(
                            text:
                                "Leave empty to monitor all accessible public and private channels, or enter channel names or IDs separated by commas. Includes your own messages; ignores bots."
                        )
                    }
                }
            }
        case .github:
            VStack(alignment: .leading, spacing: 7) {
                FieldLabel(text: "Events to listen")
                VStack(spacing: 6) {
                    eventToggleRow(id: "pull_request", label: "Pull requests")
                    eventToggleRow(id: "issues", label: "Issues")
                    eventToggleRow(id: "check_run", label: "CI checks")
                    eventToggleRow(id: "push", label: "Pushes")
                    eventToggleRow(id: "release", label: "Releases")
                }
                Help(text: "Leave empty to listen to all events.")
            }
        case .sentry:
            VStack(alignment: .leading, spacing: 7) {
                FieldLabel(text: "Events to listen")
                VStack(spacing: 6) {
                    eventToggleRow(id: "error", label: "Errors")
                    eventToggleRow(id: "issue", label: "Issues")
                    eventToggleRow(id: "metric_alert", label: "Metric alerts")
                }
                Help(text: "Leave empty to listen to all events.")
            }
        case .webhook:
            VStack(alignment: .leading, spacing: 7) {
                LineField(label: "Events to listen", text: $webhookEvents, isCode: true)
                Help(text: "Leave empty to listen to all events.")
            }
        }
    }

    private func eventToggleRow(id: String, label: LocalizedStringKey) -> some View {
        let isOn = events.contains(id)
        return Button {
            if let idx = events.firstIndex(of: id) {
                events.remove(at: idx)
            } else {
                events.append(id)
            }
        } label: {
            HStack {
                Text(label)
                    .type(14.5, isOn ? .semibold : .regular)
                    .foregroundStyle(Theme.text)
                Spacer()
                if isOn { Icon("check", 14).foregroundStyle(Theme.blue) }
            }
            .padding(.horizontal, 12)
            .frame(minHeight: 40)
            .background(isOn ? Theme.selected : .clear, in: .rect(cornerRadius: 10))
            .overlay {
                RoundedRectangle(cornerRadius: 10)
                    .strokeBorder(isOn ? Theme.lineStrong : Theme.line)
            }
        }
        .buttonStyle(.plain)
    }

    private func loadInitial() {
        if let existing {
            name = existing.name
            enabled = existing.enabled
            source = existing.source
            connector = existing.connector
            filter = existing.filter
            if existing.source == .slack {
                if existing.events.isEmpty {
                    let hasChannels =
                        !existing.channels.isEmpty || filterHasChannelSelector(existing.filter)
                    events =
                        hasChannels
                        ? ["dm", "mention", "channel_messages"]
                        : ["dm", "mention"]
                } else {
                    events = existing.events
                }
                channels = existing.channels.joined(separator: ", ")
                webhookEvents = ""
            } else if existing.source == .webhook {
                events = []
                channels = ""
                webhookEvents = existing.events.joined(separator: ", ")
            } else {
                events = existing.events
                channels = ""
                webhookEvents = ""
            }
            debounceSecs = existing.debounceSecs == 0 ? 30 : existing.debounceSecs
            pollSecs = existing.pollSecs
            provider = existing.provider
            model = existing.model
            effort = existing.effort.isEmpty ? "low" : existing.effort
            routing = existing.routing
            updateActiveAgents = existing.updateActiveAgents
            targetProject = existing.targetProject ?? ""
            instructions = existing.instructions
        } else {
            let chief = client.workspace.settings.chief
            provider = Providers.canonicalId(chief.provider.isEmpty ? "anthropic" : chief.provider)
            model = client.workspace.settings.providerConfig(for: provider)?.defaultModel ?? ""
            effort = "low"
        }
    }

    private func filterHasChannelSelector(_ filter: String) -> Bool {
        let lower = filter.lowercased()
        let keys = [
            "event.channel:", "event.channel_name:", "channel:", "channel_name:",
            "event.channel==", "event.channel_name==", "channel==", "channel_name==",
            "event.channel ==", "event.channel_name ==", "channel ==", "channel_name ==",
        ]
        return keys.contains { lower.contains($0) }
    }

    private func save() {
        let trimmedName = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedName.isEmpty else {
            app.notify("Enter a watcher name.")
            return
        }
        let id: String
        if let existing {
            id = existing.id
        } else {
            let slug = trimmedName.lowercased()
                .map { $0.isLetter || $0.isNumber ? String($0) : "-" }
                .joined()
                .split(separator: "-")
                .joined(separator: "-")
            let taken = Set(client.workspace.connectors.watchers.map(\.id))
            let base = slug.isEmpty ? "watcher" : slug
            id =
                taken.contains(base)
                ? ((2...).lazy.map { "\(base)-\($0)" }.first { !taken.contains($0) } ?? base)
                : base
        }
        let trimmedFilter = filter.trimmingCharacters(in: .whitespacesAndNewlines)
        let parsedChannels =
            source == .slack
            ? channels
                .split(separator: ",")
                .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
                .filter { !$0.isEmpty }
            : []
        let finalEvents: [String]
        switch source {
        case .slack:
            guard !events.isEmpty else {
                app.notify("Select at least one event to listen to.")
                return
            }
            finalEvents = events
        case .webhook:
            finalEvents = webhookEvents
                .split(separator: ",")
                .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
                .filter { !$0.isEmpty }
        case .github, .sentry:
            finalEvents = events
        }
        let trimmedProject = targetProject.trimmingCharacters(in: .whitespacesAndNewlines)
        let trimmedInstructions = instructions.trimmingCharacters(in: .whitespacesAndNewlines)
        let trimmedSecret = secret.trimmingCharacters(in: .whitespacesAndNewlines)
        let config = Connectors.WatcherConfig(
            id: id,
            name: trimmedName,
            enabled: enabled,
            source: source,
            connector: connector.trimmingCharacters(in: .whitespacesAndNewlines),
            filter: trimmedFilter,
            events: finalEvents,
            channels: parsedChannels,
            debounceSecs: debounceSecs,
            pollSecs: pollSecs,
            provider: provider,
            model: model,
            effort: effort,
            routing: routing,
            updateActiveAgents: updateActiveAgents,
            targetProject: trimmedProject.isEmpty ? nil : trimmedProject,
            instructions: trimmedInstructions,
            secret: trimmedSecret.isEmpty ? nil : trimmedSecret)
        Task {
            if await app.attempt(.connectors(.upsertWatcher(config)), done: "Watcher saved") {
                dismiss()
            }
        }
    }
}
