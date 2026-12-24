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
            ? Providers.displayLabel(for: providerId)
            : (providerInfo?.displayName(for: currentModel) ?? currentModel)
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
                            Text(effortLabel(currentEffort))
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
                    AreaField(label: "Global instructions", text: chief.instructions)
                    Help(text: "Plain text · applies to every conversation and agent.")
                }
                Hairline().padding(.vertical, 4)
                VStack(alignment: .leading, spacing: 14) {
                    VStack(alignment: .leading, spacing: 7) {
                        ToggleRow(title: "Self-learning", isOn: chief.selfLearning.enabled)
                        Help(
                            text:
                                "Reviews mistakes after each task and improves memories and wiki in the background."
                        )
                    }
                    HStack(alignment: .top, spacing: 12) {
                        ChoiceField(
                            label: "Provider", options: providers.map(\.id),
                            selection: Binding {
                                chief.wrappedValue.selfLearning.provider
                            } set: { id in
                                chief.wrappedValue.selfLearning.provider = id
                                chief.wrappedValue.selfLearning.model =
                                    providers.first { $0.id == id }?.models.first ?? ""
                            })
                        ChoiceField(
                            label: "Model",
                            options: providers.first {
                                $0.id == chief.wrappedValue.selfLearning.provider
                            }?.models ?? [],
                            selection: chief.selfLearning.model)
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
