import HarnessProtocol
import HarnessSync
import SwiftUI

struct ProviderBadge: View {
    let providerId: String
    var size: CGFloat = 14

    var body: some View {
        let canonical = Providers.canonicalId(providerId)
        ZStack {
            Circle()
                .fill(Theme.provider(canonical).opacity(0.18))
            Text(verbatim: String(Providers.displayLabel(for: canonical).prefix(1)))
                .font(.geist(fixed: max(size * 0.62, 8), .bold))
                .foregroundStyle(Theme.provider(canonical))
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}

struct ProviderTriggerButton: View {
    let providerId: String
    let modelName: String
    let effort: String
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 5) {
                ProviderBadge(providerId: providerId, size: 16)
                Text(verbatim: modelName.isEmpty ? Providers.displayLabel(for: providerId) : modelName)
                    .type(12.5, .medium)
                    .foregroundStyle(Theme.text2)
                    .lineLimit(1)
                if !effort.isEmpty {
                    Text(verbatim: "·").type(12).foregroundStyle(Theme.muted)
                    Text(effortLabel(effort))
                        .type(12, .medium)
                        .foregroundStyle(Theme.muted)
                        .lineLimit(1)
                }
                Icon("chevron-down", 10).foregroundStyle(Theme.muted)
            }
            .padding(.horizontal, 9)
            .frame(minHeight: 32)
            .background(Theme.hover, in: .capsule)
            .contentShape(.capsule.inset(by: -4))
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Provider and effort")
    }
}

struct ProviderPickerSheet: View {
    @Environment(\.dismiss) private var dismiss
    let providers: [Providers.Provider]
    let selectedProvider: String
    let selectedModel: String
    let selectedEffort: String
    var allowProviderChange: Bool = true
    var allowModelChange: Bool = true
    let onSelectProvider: (String) -> Void
    let onSelectModel: (String, String) -> Void
    let onSelectEffort: (String) -> Void

    @State private var query = ""
    @State private var activeProvider: String

    private static let defaultEfforts = ["low", "medium", "high", "max"]

    init(
        providers: [Providers.Provider],
        selectedProvider: String,
        selectedModel: String,
        selectedEffort: String,
        allowProviderChange: Bool = true,
        allowModelChange: Bool = true,
        onSelectProvider: @escaping (String) -> Void,
        onSelectModel: @escaping (String, String) -> Void,
        onSelectEffort: @escaping (String) -> Void
    ) {
        self.providers = providers
        self.selectedProvider = selectedProvider
        self.selectedModel = selectedModel
        self.selectedEffort = selectedEffort
        self.allowProviderChange = allowProviderChange
        self.allowModelChange = allowModelChange
        self.onSelectProvider = onSelectProvider
        self.onSelectModel = onSelectModel
        self.onSelectEffort = onSelectEffort
        _activeProvider = State(initialValue: Providers.canonicalId(selectedProvider))
    }

    private var currentInfo: Providers.Provider? {
        providers.first { Providers.canonicalId($0.id) == activeProvider }
    }

    private var efforts: [String] {
        let list = currentInfo?.efforts ?? []
        return list.isEmpty ? Self.defaultEfforts : list
    }

    private var filteredModels: [String] {
        let all = currentInfo?.models ?? []
        let needle = query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !needle.isEmpty else { return all }
        return all.filter { model in
            let display = currentInfo?.displayName(for: model) ?? model
            return model.lowercased().contains(needle) || display.lowercased().contains(needle)
        }
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text("Provider and effort").type(18, .bold).foregroundStyle(Theme.text)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                IconButton(icon: "close", label: "Close", size: 18) { dismiss() }
            }
            .padding(.top, 16)
            .padding(.horizontal, 16)
            .frame(minHeight: 54)

            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    if allowProviderChange && !providers.isEmpty {
                        VStack(alignment: .leading, spacing: 8) {
                            Text("Provider").type(13.5, .semibold).foregroundStyle(Theme.text3)
                            Flow(spacing: 8) {
                                ForEach(providers) { provider in
                                    let canonical = Providers.canonicalId(provider.id)
                                    let isOn = canonical == activeProvider
                                    Button {
                                        activeProvider = canonical
                                        onSelectProvider(canonical)
                                    } label: {
                                        HStack(spacing: 6) {
                                            ProviderBadge(providerId: canonical, size: 16)
                                            Text(
                                                verbatim: provider.label.isEmpty
                                                    ? Providers.displayLabel(for: canonical)
                                                    : Providers.displayLabel(for: provider.label)
                                            )
                                            .type(14, isOn ? .semibold : .medium)
                                            .foregroundStyle(isOn ? Theme.text : Theme.text2)
                                        }
                                        .padding(.horizontal, 12)
                                        .frame(minHeight: 38)
                                        .background(
                                            isOn ? Theme.selected : .clear,
                                            in: .rect(cornerRadius: 11)
                                        )
                                        .overlay {
                                            RoundedRectangle(cornerRadius: 11)
                                                .strokeBorder(
                                                    isOn ? Theme.lineStrong : Theme.line)
                                        }
                                    }
                                    .buttonStyle(.plain)
                                    .accessibilityAddTraits(isOn ? .isSelected : [])
                                }
                            }
                        }
                    }

                    VStack(alignment: .leading, spacing: 8) {
                        Text("Effort").type(13.5, .semibold).foregroundStyle(Theme.text3)
                        HStack(spacing: 7) {
                            ForEach(efforts, id: \.self) { level in
                                let isOn = level.lowercased() == selectedEffort.lowercased()
                                Button {
                                    onSelectEffort(level)
                                } label: {
                                    Text(effortLabel(level))
                                        .type(14, isOn ? .semibold : .medium)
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
                                .accessibilityAddTraits(isOn ? .isSelected : [])
                            }
                        }
                    }

                    if allowModelChange, let info = currentInfo, !info.models.isEmpty {
                        VStack(alignment: .leading, spacing: 8) {
                            Text("Model").type(13.5, .semibold).foregroundStyle(Theme.text3)
                            if info.models.count > 6 {
                                SearchField(prompt: "Search models...", text: $query)
                            }
                            if filteredModels.isEmpty {
                                Text("No matching models")
                                    .type(14.5)
                                    .foregroundStyle(Theme.muted)
                                    .padding(.vertical, 10)
                            } else {
                                VStack(spacing: 2) {
                                    ForEach(filteredModels, id: \.self) { model in
                                        let isOn = model == selectedModel
                                        Button {
                                            onSelectModel(activeProvider, model)
                                            dismiss()
                                        } label: {
                                            HStack(spacing: 10) {
                                                VStack(alignment: .leading, spacing: 1) {
                                                    Text(verbatim: info.displayName(for: model))
                                                        .type(15, isOn ? .semibold : .regular)
                                                        .foregroundStyle(Theme.text)
                                                    if info.displayName(for: model) != model {
                                                        Text(verbatim: model)
                                                            .mono(11.5)
                                                            .foregroundStyle(Theme.muted)
                                                    }
                                                }
                                                Spacer(minLength: 0)
                                                if isOn {
                                                    Icon("check", 15).foregroundStyle(Theme.blue)
                                                }
                                            }
                                            .padding(.horizontal, 12)
                                            .padding(.vertical, 8)
                                            .frame(minHeight: 44)
                                            .background(
                                                isOn ? Theme.selected : .clear,
                                                in: .rect(cornerRadius: 11)
                                            )
                                            .contentShape(.rect)
                                        }
                                        .buttonStyle(.plain)
                                        .accessibilityAddTraits(isOn ? .isSelected : [])
                                    }
                                }
                            }
                        }
                    }
                }
                .padding(.horizontal, 16)
                .padding(.top, 4)
                .padding(.bottom, 24)
            }
            .scrollIndicators(.hidden)
        }
        .background(Theme.canvas)
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
        .presentationCornerRadius(22)
        .presentationBackground(Theme.canvas)
    }
}
