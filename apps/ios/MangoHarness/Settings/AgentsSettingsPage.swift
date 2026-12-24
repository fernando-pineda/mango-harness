import HarnessProtocol
import HarnessSync
import SwiftUI

struct AgentsSettingsPage: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @State private var deleting: Settings.AgentProfile?

    var body: some View {
        let profiles = client.workspace.settings.agents
        let providers = client.workspace.providers.deduplicated
        SettingsScaffold(
            title: Text("Agents"),
            subtitle: "Reusable agent profiles with custom avatar, provider and instructions."
        ) {
            Button("+ Add") { app.settingsPath.append(.agent(nil)) }
                .buttonStyle(SaveButtonStyle())
                .accessibilityLabel("Add agent")
        } content: {
            if profiles.isEmpty {
                VStack(spacing: 10) {
                    Text("No saved agents yet.")
                        .type(16, .semibold)
                        .foregroundStyle(Theme.text)
                    Text("Create reusable profiles to mention with @ or assign to groups.")
                        .type(14.5)
                        .foregroundStyle(Theme.text3)
                        .multilineTextAlignment(.center)
                }
                .frame(maxWidth: .infinity)
                .padding(.vertical, 48)
            } else {
                VStack(spacing: 0) {
                    ForEach(profiles) { profile in
                        Hairline()
                        profileRow(profile, providers: providers)
                    }
                    Hairline()
                }
                .padding(.top, 12)
            }
        }
        .confirmationDialog(
            "Delete \(deleting?.name ?? "")?",
            isPresented: Binding(
                get: { deleting != nil }, set: { if !$0 { deleting = nil } }),
            titleVisibility: .visible
        ) {
            if let target = deleting {
                Button("Delete", role: .destructive) {
                    app.perform(.settings(.removeAgent(id: target.id)), done: "Agent removed")
                    deleting = nil
                }
            }
        } message: {
            Text("This removes the saved agent profile.")
        }
    }

    private func profileRow(
        _ profile: Settings.AgentProfile, providers: [Providers.Provider]
    ) -> some View {
        let info = providers.first {
            Providers.canonicalId($0.id) == Providers.canonicalId(profile.provider)
        }
        var meta: [String] = [Providers.displayLabel(for: profile.provider)]
        if !profile.model.isEmpty {
            meta.append(info?.displayName(for: profile.model) ?? profile.model)
        }
        if !profile.effort.isEmpty {
            meta.append(profile.effort)
        }
        return Button {
            app.settingsPath.append(.agent(profile.id))
        } label: {
            HStack(alignment: .top, spacing: 12) {
                ChiefAvatar(avatar: profile.avatar, size: 38)
                VStack(alignment: .leading, spacing: 3) {
                    HStack(spacing: 6) {
                        Text(verbatim: profile.name)
                            .type(16, .semibold)
                            .foregroundStyle(Theme.text)
                        ProviderBadge(providerId: profile.provider, size: 14)
                    }
                    Text(verbatim: meta.joined(separator: " · "))
                        .type(13)
                        .foregroundStyle(Theme.text3)
                        .lineLimit(1)
                    if !profile.instructions.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                    {
                        Text(verbatim: profile.instructions)
                            .type(13.5)
                            .foregroundStyle(Theme.muted)
                            .lineLimit(2)
                    }
                }
                Spacer(minLength: 4)
                Icon("chevron-right", 13).foregroundStyle(Theme.muted.opacity(0.8))
                    .padding(.top, 4)
            }
            .padding(.vertical, 12)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .contextMenu {
            Button("Edit") { app.settingsPath.append(.agent(profile.id)) }
            Button("Duplicate") { duplicate(profile) }
            Button("Delete", role: .destructive) { deleting = profile }
        }
    }

    private func duplicate(_ profile: Settings.AgentProfile) {
        let taken = Set(client.workspace.settings.agents.map(\.id))
        let base = "\(profile.id)-copy"
        let slug =
            taken.contains(base)
            ? ((2...).lazy.map { "\(base)-\($0)" }.first { !taken.contains($0) } ?? base)
            : base
        let copy = Settings.AgentProfile(
            id: slug,
            name: "\(profile.name) (2)",
            avatar: profile.avatar,
            provider: profile.provider,
            model: profile.model,
            effort: profile.effort,
            instructions: profile.instructions,
            defaultProject: profile.defaultProject)
        app.perform(.settings(.upsertAgent(copy)), done: "Changes saved")
    }
}

struct AgentProfilePage: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    let id: String?

    @State private var draft: Settings.AgentProfile?
    @State private var isProviderPickerOpen = false
    @State private var isDeleting = false

    private var defaultProfile: Settings.AgentProfile {
        let chief = client.workspace.settings.chief
        let providerId = Providers.canonicalId(chief.provider.isEmpty ? "anthropic" : chief.provider)
        let model = client.workspace.settings.providerConfig(for: providerId)?.defaultModel ?? ""
        return Settings.AgentProfile(
            id: "",
            name: "",
            avatar: Settings.Avatar(expression: "neutral", shape: "slender", color: "#a3e0df"),
            provider: providerId,
            model: model,
            effort: chief.effort.isEmpty ? "high" : chief.effort,
            instructions: "",
            defaultProject: nil)
    }

    var body: some View {
        let saved = client.workspace.settings.agents.first { $0.id == id }
        let profile = Binding {
            draft ?? saved ?? defaultProfile
        } set: {
            draft = $0
        }
        let providers = client.workspace.providers.deduplicated
        let providerId = Providers.canonicalId(profile.wrappedValue.provider)
        let providerInfo = providers.first { Providers.canonicalId($0.id) == providerId }
        let modelDisplay =
            profile.wrappedValue.model.isEmpty
            ? Providers.displayLabel(for: providerId)
            : (providerInfo?.displayName(for: profile.wrappedValue.model)
                ?? profile.wrappedValue.model)
        let effort = profile.wrappedValue.effort.isEmpty ? "high" : profile.wrappedValue.effort

        SettingsScaffold(
            title: saved.map { Text(verbatim: $0.name) } ?? Text("New agent"), back: "Agents"
        ) {
            Button("Save") { save(profile.wrappedValue) }.buttonStyle(SaveButtonStyle())
        } content: {
            AvatarCreatorView(avatar: profile.avatar)
                .padding(.top, 12)
            VStack(alignment: .leading, spacing: 16) {
                LineField(label: "Name", text: profile.name)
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
                if !client.workspace.settings.projects.isEmpty {
                    ChoiceField(
                        label: "Default project",
                        options: [""] + client.workspace.settings.projects.map(\.id),
                        selection: Binding(
                            get: { profile.wrappedValue.defaultProject ?? "" },
                            set: { profile.wrappedValue.defaultProject = $0.isEmpty ? nil : $0 }
                        ))
                }
                VStack(alignment: .leading, spacing: 7) {
                    AreaField(label: "Instructions", text: profile.instructions)
                    Help(text: "Plain text · guides how this agent works when deployed.")
                }
                if saved != nil {
                    Button("Delete agent") { isDeleting = true }
                        .buttonStyle(.plain)
                        .type(15, .medium)
                        .foregroundStyle(Theme.red)
                        .frame(minHeight: 44)
                }
            }
            .padding(.top, 22)
        }
        .confirmationDialog(
            "Delete \(saved?.name ?? "")?", isPresented: $isDeleting,
            titleVisibility: .visible
        ) {
            if let saved {
                Button("Delete agent", role: .destructive) { remove(saved.id) }
            }
        } message: {
            Text("This removes the saved agent profile.")
        }
        .sheet(isPresented: $isProviderPickerOpen) {
            ProviderPickerSheet(
                providers: providers,
                selectedProvider: providerId,
                selectedModel: profile.wrappedValue.model,
                selectedEffort: effort,
                onSelectProvider: { nextProvider in
                    profile.wrappedValue.provider = nextProvider
                    let info = providers.first { Providers.canonicalId($0.id) == nextProvider }
                    profile.wrappedValue.model = info?.models.first ?? ""
                },
                onSelectModel: { _, model in
                    profile.wrappedValue.model = model
                },
                onSelectEffort: { nextEffort in
                    profile.wrappedValue.effort = nextEffort
                }
            )
            .preferredColorScheme(client.colorScheme)
        }
    }

    private func save(_ value: Settings.AgentProfile) {
        var next = value
        next.name = next.name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !next.name.isEmpty else {
            app.notify("Enter an agent name.")
            return
        }
        if next.id.isEmpty {
            let slug = next.name.lowercased()
                .map { $0.isLetter || $0.isNumber ? String($0) : "-" }
                .joined()
                .split(separator: "-")
                .joined(separator: "-")
            let taken = Set(client.workspace.settings.agents.map(\.id))
            let base = slug.isEmpty ? "agent" : slug
            next.id =
                taken.contains(base)
                ? ((2...).lazy.map { "\(base)-\($0)" }.first { !taken.contains($0) } ?? base)
                : base
        }
        Task {
            if await app.attempt(.settings(.upsertAgent(next)), done: "Changes saved") {
                draft = nil
                if id == nil { app.leave(.agent(nil)) }
            }
        }
    }

    private func remove(_ id: String) {
        Task {
            if await app.attempt(.settings(.removeAgent(id: id)), done: "Agent removed") {
                app.leave(.agent(id))
            }
        }
    }
}
