import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

/// Vector provider logo matching `provider_icon` in `apps/desktop/src/ui/usage.rs`.
/// Google renders in multicolor; Anthropic, OpenAI, OpenCode, ZCode and the generic fallback tint with
/// the desktop provider brand token.
struct ProviderBadge: View {
    let providerId: String
    var size: CGFloat = 14

    var body: some View {
        let logo = ProviderLogo(providerId: providerId)
        Group {
            if logo.isMulticolor {
                Image(decorative: logo.assetName)
                    .resizable()
                    .scaledToFit()
            } else {
                Image(decorative: logo.assetName)
                    .renderingMode(.template)
                    .resizable()
                    .scaledToFit()
                    .foregroundStyle(Theme.provider(providerId))
            }
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}

/// 32×32 rounded-8 tile matching `apps/desktop/src/settings/general.rs` for Settings > Providers.
struct ProviderIconTile: View {
    let providerId: String
    var tileSize: CGFloat = 32
    var iconSize: CGFloat = 18

    var body: some View {
        ProviderBadge(providerId: providerId, size: iconSize)
            .frame(width: tileSize, height: tileSize)
            .background(Theme.search, in: .rect(cornerRadius: 8))
            .accessibilityHidden(true)
    }
}

struct ProviderTriggerButton: View {
    enum Style {
        case compact
        case field
    }

    let providerId: String
    let modelName: String
    let effort: String
    var style: Style = .compact
    var isOpen: Bool = false
    let action: () -> Void

    var body: some View {
        let title = modelName.isEmpty ? Providers.displayLabel(for: providerId) : modelName
        Button(action: action) {
            switch style {
            case .compact:
                HStack(spacing: 5) {
                    ProviderBadge(providerId: providerId, size: 14)
                    Text(verbatim: title)
                        .boardFont(.bodyMedium)
                        .foregroundStyle(Board.textSecondary)
                        .lineLimit(1)
                    if !effort.isEmpty {
                        Text(verbatim: "·")
                            .boardFont(.bodyMedium)
                            .foregroundStyle(Board.textTertiary)
                        Text(effortLabel(effort))
                            .boardFont(.bodyMedium)
                            .foregroundStyle(Board.textSecondary)
                            .lineLimit(1)
                    }
                    Icon("chevron-down", 12)
                        .foregroundStyle(Board.foregroundIconSecondary)
                        .rotationEffect(.degrees(isOpen ? 180 : 0))
                }
                .padding(.leading, 8)
                .padding(.trailing, 6)
                .frame(minHeight: 32)
                .background(
                    isOpen ? Board.backgroundPrimaryHover : Theme.hover,
                    in: .rect(cornerRadius: 12)
                )
                .contentShape(.rect.inset(by: -6))

            case .field:
                HStack(spacing: 7) {
                    ProviderBadge(providerId: providerId, size: 14)
                    HStack(spacing: 5) {
                        Text(verbatim: title)
                            .boardFont(.bodyRegular)
                            .foregroundStyle(Board.textPrimary)
                            .lineLimit(1)
                        if !effort.isEmpty {
                            Text(verbatim: "·")
                                .boardFont(.bodyRegular)
                                .foregroundStyle(Board.textTertiary)
                            Text(effortLabel(effort))
                                .boardFont(.bodyRegular)
                                .foregroundStyle(Board.textSecondary)
                                .lineLimit(1)
                        }
                    }
                    Spacer(minLength: 4)
                    Icon("chevron-down", 12)
                        .foregroundStyle(Board.foregroundIconSecondary)
                        .rotationEffect(.degrees(isOpen ? 180 : 0))
                }
                .padding(.horizontal, 12)
                .frame(minHeight: 42)
                .modifier(BoardFieldBox(radius: 10, isFocused: isOpen))
                .contentShape(.rect)
            }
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

    private static let defaultEfforts = ["low", "medium", "high", "xhigh"]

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
                Text("Provider and effort")
                    .boardFont(.title3Medium)
                    .foregroundStyle(Board.textPrimary)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                BoardCloseButton(size: .sm, label: "Close") { dismiss() }
            }
            .padding(.top, 18)
            .padding(.horizontal, 16)
            .padding(.bottom, 10)

            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    if allowProviderChange && !providers.isEmpty {
                        VStack(alignment: .leading, spacing: 4) {
                            BoardMenuLabel(title: "Provider")
                            VStack(spacing: 2) {
                                ForEach(providers) { provider in
                                    let canonical = Providers.canonicalId(provider.id)
                                    let isOn = canonical == activeProvider
                                    let title =
                                        provider.label.isEmpty
                                        ? Providers.displayLabel(for: canonical)
                                        : Providers.displayLabel(for: provider.label)
                                    BoardMenuItem(
                                        label: Text(verbatim: title),
                                        isSelected: isOn,
                                        selectionStyle: .radio,
                                        leading: {
                                            ProviderBadge(providerId: canonical, size: 16)
                                        }
                                    ) {
                                        activeProvider = canonical
                                        onSelectProvider(canonical)
                                    }
                                }
                            }
                        }
                        BoardMenuDivider()
                    }

                    if allowModelChange, let info = currentInfo, !info.models.isEmpty {
                        VStack(alignment: .leading, spacing: 8) {
                            BoardMenuLabel(title: "Model")
                            if info.models.count > 4 {
                                BoardSearchField(
                                    prompt: "Search models...", text: $query, size: .small)
                            }
                            if filteredModels.isEmpty {
                                Text("No matching models")
                                    .boardFont(.bodyMedium)
                                    .foregroundStyle(Board.textTertiary)
                                    .padding(.horizontal, 8)
                                    .padding(.vertical, 8)
                            } else {
                                VStack(spacing: 2) {
                                    ForEach(filteredModels, id: \.self) { model in
                                        let isOn = model == selectedModel
                                        let display = info.displayName(for: model)
                                        BoardMenuItem(
                                            label: Text(verbatim: display),
                                            detail: display != model ? Text(verbatim: model) : nil,
                                            isSelected: isOn,
                                            selectionStyle: .radio
                                        ) {
                                            onSelectModel(activeProvider, model)
                                            dismiss()
                                        }
                                    }
                                }
                            }
                        }
                        BoardMenuDivider()
                    }

                    BoardEffortSlider(
                        levels: efforts,
                        selected: selectedEffort,
                        onSelect: onSelectEffort
                    )
                    .padding(.horizontal, 4)
                }
                .padding(.horizontal, 12)
                .padding(.top, 2)
                .padding(.bottom, 24)
            }
            .scrollIndicators(.hidden)
        }
        .background(Board.backgroundFull)
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
        .presentationCornerRadius(24)
        .presentationBackground(Board.backgroundFull)
    }
}
