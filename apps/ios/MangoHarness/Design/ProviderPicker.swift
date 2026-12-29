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
    var subProvider: String? = nil
    var fullModelName: String? = nil
    let effort: String
    var style: Style = .compact
    var isOpen: Bool = false
    var accessibilityTitle: LocalizedStringKey = "Provider and effort"
    let action: () -> Void

    var body: some View {
        let title = modelName.isEmpty ? Providers.displayLabel(for: providerId) : modelName
        let caption = subProvider?.trimmingCharacters(in: .whitespacesAndNewlines)
        let hasCaption = caption.map { !$0.isEmpty } ?? false
        let accessibleFull =
            fullModelName?.isEmpty == false ? (fullModelName ?? title) : title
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
                            .layoutPriority(1)
                        Text(effortLabel(effort))
                            .boardFont(.bodyMedium)
                            .foregroundStyle(Board.textSecondary)
                            .lineLimit(1)
                            .layoutPriority(1)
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
                    VStack(alignment: .leading, spacing: 2) {
                        HStack(spacing: 5) {
                            Text(verbatim: title)
                                .boardFont(.bodyRegular)
                                .foregroundStyle(Board.textPrimary)
                                .lineLimit(1)
                            if !effort.isEmpty {
                                Text(verbatim: "·")
                                    .boardFont(.bodyRegular)
                                    .foregroundStyle(Board.textTertiary)
                                    .layoutPriority(1)
                                Text(effortLabel(effort))
                                    .boardFont(.bodyRegular)
                                    .foregroundStyle(Board.textSecondary)
                                    .lineLimit(1)
                                    .layoutPriority(1)
                            }
                        }
                        if let caption, !caption.isEmpty {
                            Text(verbatim: caption)
                                .boardFont(.caption1Regular)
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
                .padding(.vertical, hasCaption ? 6 : 0)
                .frame(minHeight: 42)
                .modifier(BoardFieldBox(radius: 10, isFocused: isOpen))
                .contentShape(.rect)
            }
        }
        .buttonStyle(.plain)
        .accessibilityLabel(accessibilityTitle)
        .accessibilityValue(
            effort.isEmpty
                ? Text(verbatim: accessibleFull)
                : Text(verbatim: "\(accessibleFull) · ") + Text(effortLabel(effort))
        )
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

    private struct ModelRowItem: Identifiable {
        let id: String
        let display: Providers.ModelDisplay
        let caption: String?
        let accessibleLabel: String
    }

    private var filteredModels: [ModelRowItem] {
        let all = currentInfo?.models ?? []
        let tailOf: (String) -> String = { raw in
            raw.split(separator: "/").last.map(String.init) ?? raw
        }
        let resolved = all.map { model in
            (model, Providers.modelDisplay(for: model, provider: currentInfo))
        }
        var counts: [String: Int] = [:]
        var tailCounts: [String: Int] = [:]
        for (model, parts) in resolved {
            let key = "\(parts.name.lowercased())|\(parts.subProvider?.lowercased() ?? "")"
            counts[key, default: 0] += 1
            let tailKey = "\(key)|\(tailOf(model).lowercased())"
            tailCounts[tailKey, default: 0] += 1
        }
        let tokens = query
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .lowercased()
            .split(whereSeparator: \.isWhitespace)
            .map(String.init)
        return resolved.compactMap { model, parts in
            if !tokens.isEmpty {
                let haystack = "\(parts.full.lowercased()) \(model.lowercased())"
                guard tokens.allSatisfy({ haystack.contains($0) }) else { return nil }
            }
            let key = "\(parts.name.lowercased())|\(parts.subProvider?.lowercased() ?? "")"
            let collides = (counts[key] ?? 0) > 1
            let tail = tailOf(model)
            let tailCollides = (tailCounts["\(key)|\(tail.lowercased())"] ?? 0) > 1
            let disambiguator = tailCollides ? model : tail
            let caption: String? =
                switch (parts.subProvider, collides) {
                case (let sub?, true): "\(sub) · \(disambiguator)"
                case (let sub?, false): sub
                case (nil, true): model
                case (nil, false): nil
                }
            let accessible = collides ? "\(parts.full) (\(disambiguator))" : parts.full
            return ModelRowItem(
                id: model,
                display: parts,
                caption: caption,
                accessibleLabel: accessible
            )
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
                                LazyVStack(spacing: 2) {
                                    ForEach(filteredModels) { item in
                                        let isOn = item.id == selectedModel
                                        ModelPickerRow(
                                            name: item.display.name,
                                            caption: item.caption,
                                            accessibleLabel: item.accessibleLabel,
                                            isSelected: isOn
                                        ) {
                                            onSelectModel(activeProvider, item.id)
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

private struct ModelPickerRow: View {
    let name: String
    let caption: String?
    let accessibleLabel: String
    let isSelected: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 10) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: name)
                        .boardFont(.bodyMedium)
                        .foregroundStyle(Board.textPrimary)
                        .multilineTextAlignment(.leading)
                        .lineLimit(2)
                        .fixedSize(horizontal: false, vertical: true)
                    if let caption, !caption.isEmpty {
                        Text(verbatim: caption)
                            .boardFont(.caption1Regular)
                            .foregroundStyle(Board.textSecondary)
                            .lineLimit(1)
                    }
                }
                Spacer(minLength: 4)
                BoardRadioDot(selected: isSelected)
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 7)
            .frame(minHeight: 38)
            .contentShape(.rect)
        }
        .buttonStyle(ModelPickerRowButtonStyle(isSelected: isSelected))
        .accessibilityLabel(Text(verbatim: accessibleLabel))
        .accessibilityAddTraits(isSelected ? .isSelected : [])
    }
}

private struct ModelPickerRowButtonStyle: ButtonStyle {
    let isSelected: Bool

    func makeBody(configuration: Configuration) -> some View {
        let lit = isSelected || configuration.isPressed
        configuration.label
            .background(
                lit ? Board.dropdownItemHoverBackground : .clear,
                in: .rect(cornerRadius: 10)
            )
            .animation(Board.Anim.color, value: lit)
    }
}
