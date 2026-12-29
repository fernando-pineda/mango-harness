import HarnessProtocol
import HarnessSync
import SwiftUI

struct ChiefPage: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @State private var draft: Settings.Chief?
    @State private var draftModel: String?
    @State private var isProviderPickerOpen = false

    var body: some View {
        let saved = client.workspace.settings.chief
        let chief = Binding {
            draft ?? saved
        } set: {
            draft = $0
        }
        let providers = client.workspace.providers.deduplicated
        let providerId = Providers.canonicalId(chief.wrappedValue.provider)
        let providerInfo = providers.first { Providers.canonicalId($0.id) == providerId }
        let savedConfig = client.workspace.settings.providerConfig(for: providerId)
        let currentModel = draftModel ?? savedConfig?.defaultModel ?? ""
        let modelDisplay =
            currentModel.isEmpty
            ? nil
            : Providers.modelDisplay(for: currentModel, provider: providerInfo)
        let currentEffort = chief.wrappedValue.effort.isEmpty ? "high" : chief.wrappedValue.effort

        SettingsScaffold(title: Text("Main agent")) {
            Button("Save") {
                Task {
                    let chiefOk = await app.attempt(
                        .settings(.setChief(chief.wrappedValue)), done: "Changes saved")
                    if chiefOk {
                        if let chosenModel = draftModel, chosenModel != savedConfig?.defaultModel {
                            var cfg =
                                savedConfig
                                ?? Settings.ProviderConfig(
                                    id: providerId, enabled: true, command: "",
                                    defaultModel: chosenModel, defaultEffort: currentEffort)
                            cfg.defaultModel = chosenModel
                            _ = await app.attempt(.settings(.setProvider(cfg)))
                        }
                        draft = nil
                        draftModel = nil
                    }
                }
            }
            .buttonStyle(SaveButtonStyle())
        } content: {
            AvatarCreatorView(avatar: chief.avatar)
                .padding(.top, 12)
            VStack(alignment: .leading, spacing: 16) {
                LineField(label: "Name", text: chief.name)
                VStack(alignment: .leading, spacing: 6) {
                    FieldLabel(text: "Provider and effort")
                    ProviderTriggerButton(
                        providerId: providerId,
                        modelName: modelDisplay?.name ?? Providers.displayLabel(for: providerId),
                        subProvider: modelDisplay?.subProvider,
                        fullModelName: modelDisplay?.full,
                        effort: currentEffort,
                        style: .field,
                        isOpen: isProviderPickerOpen
                    ) {
                        isProviderPickerOpen = true
                    }
                }
                VStack(alignment: .leading, spacing: 7) {
                    AreaField(label: "Global instructions", text: chief.instructions)
                    Help(text: "Plain text · applies to every conversation and agent.")
                }
                Hairline().padding(.vertical, 4)
                VStack(alignment: .leading, spacing: 14) {
                    VStack(alignment: .leading, spacing: 7) {
                        ToggleRow(title: "Self-learning", isOn: chief.selfLearning.enabled)
                        Help(
                            text:
                                "Applies globally to all bots. Reviews finished tasks and updates memories and wiki in the background."
                        )
                    }
                    HStack(alignment: .top, spacing: 12) {
                        ChoiceField(
                            label: "Provider",
                            options: providers.map(\.id),
                            selection: Binding {
                                chief.wrappedValue.selfLearning.provider
                            } set: { id in
                                chief.wrappedValue.selfLearning.provider = id
                                chief.wrappedValue.selfLearning.model =
                                    providers.first { $0.id == id }?.models.first ?? ""
                            },
                            displayName: { Providers.displayLabel(for: $0) }
                        ) { id in
                            ProviderBadge(providerId: id, size: 14)
                        }
                        let learningProvider = providers.first {
                            Providers.canonicalId($0.id)
                                == Providers.canonicalId(chief.wrappedValue.selfLearning.provider)
                        }
                        ChoiceField(
                            label: "Model",
                            options: learningProvider?.models ?? [],
                            selection: chief.selfLearning.model,
                            displayName: {
                                Providers.modelDisplay(for: $0, provider: learningProvider)
                                    .inlineWithSubProvider
                            })
                    }
                }
            }
            .padding(.top, 22)
        }
        .sheet(isPresented: $isProviderPickerOpen) {
            ProviderPickerSheet(
                providers: providers,
                selectedProvider: providerId,
                selectedModel: currentModel,
                selectedEffort: currentEffort,
                onSelectProvider: { id in
                    chief.wrappedValue.provider = id
                    let nextConfig = client.workspace.settings.providerConfig(for: id)
                    let nextInfo = providers.first { Providers.canonicalId($0.id) == id }
                    draftModel = nextConfig?.defaultModel ?? nextInfo?.models.first ?? ""
                },
                onSelectModel: { _, model in
                    draftModel = model
                },
                onSelectEffort: { effort in
                    chief.wrappedValue.effort = effort
                }
            )
            .preferredColorScheme(client.colorScheme)
        }
    }
}
