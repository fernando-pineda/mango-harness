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
        let trimmedEffort = effort.trimmingCharacters(in: .whitespacesAndNewlines)
        Button(action: action) {
            switch style {
            case .compact:
                HStack(spacing: 5) {
                    ProviderBadge(providerId: providerId, size: 14)
                    Text(verbatim: title)
                        .boardFont(.bodyMedium)
                        .foregroundStyle(Board.textSecondary)
                        .lineLimit(1)
                    if !trimmedEffort.isEmpty {
                        Text(verbatim: "·")
                            .boardFont(.bodyMedium)
                            .foregroundStyle(Board.textTertiary)
                            .layoutPriority(1)
                        effortText(trimmedEffort)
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
                            if !trimmedEffort.isEmpty {
                                Text(verbatim: "·")
                                    .boardFont(.bodyRegular)
                                    .foregroundStyle(Board.textTertiary)
                                    .layoutPriority(1)
                                effortText(trimmedEffort)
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
            trimmedEffort.isEmpty
                ? Text(verbatim: accessibleFull)
                : Text(verbatim: "\(accessibleFull) · ") + effortText(trimmedEffort)
        )
    }
}

struct ProviderPickerSheet: View {
    @Environment(\.dismiss) private var dismiss
    let providers: [Providers.Provider]
    let selectedProvider: String
    let selectedModel: String
    let selectedEffort: String
    var defaultModels: [String: String] = [:]
    var allowProviderChange: Bool = true
    var allowModelChange: Bool = true
    let onSelectProvider: (String) -> Void
    let onSelectModel: (String, String) -> Void
    let onSelectEffort: (String) -> Void

    @State private var query = ""
    @State private var activeProvider: String
    @State private var activeModel: String
    @State private var draftEffort: String
    @State private var catalogCache: [String: CachedCatalog] = [:]
    @State private var activeCatalog: Providers.ModelCatalogIndex
    @State private var displayedModels: [Providers.ModelCatalogEntry]

    static func defaultModels(from configs: [Settings.ProviderConfig]) -> [String: String] {
        var out: [String: String] = [:]
        var isCanonicalKey: [String: Bool] = [:]
        for cfg in configs {
            let canonical = Providers.canonicalId(cfg.id)
            let exact = cfg.id == canonical
            if out[canonical] == nil || (exact && isCanonicalKey[canonical] != true) {
                out[canonical] = cfg.defaultModel
                isCanonicalKey[canonical] = exact
            }
        }
        return out
    }

    private struct CatalogSignature: Equatable {
        let providerId: String
        let models: [String]
        let modelNames: [String: String]
    }

    private struct CachedCatalog {
        let signature: CatalogSignature
        let index: Providers.ModelCatalogIndex
    }

    init(
        providers: [Providers.Provider],
        selectedProvider: String,
        selectedModel: String,
        selectedEffort: String,
        defaultModels: [String: String] = [:],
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
        self.defaultModels = defaultModels
        self.allowProviderChange = allowProviderChange
        self.allowModelChange = allowModelChange
        self.onSelectProvider = onSelectProvider
        self.onSelectModel = onSelectModel
        self.onSelectEffort = onSelectEffort

        let initialProvider = Providers.canonicalId(selectedProvider)
        _activeProvider = State(initialValue: initialProvider)
        _activeModel = State(initialValue: selectedModel)
        _draftEffort = State(initialValue: selectedEffort)

        if allowModelChange,
            let info = providers.first(where: { Providers.canonicalId($0.id) == initialProvider }),
            !info.models.isEmpty
        {
            let index = Providers.ModelCatalogIndex.build(for: info)
            let sig = CatalogSignature(
                providerId: initialProvider,
                models: info.models,
                modelNames: info.modelNames
            )
            _catalogCache = State(initialValue: [initialProvider: CachedCatalog(signature: sig, index: index)])
            _activeCatalog = State(initialValue: index)
            _displayedModels = State(initialValue: index.entries)
        } else {
            _activeCatalog = State(initialValue: Providers.ModelCatalogIndex(providerId: initialProvider))
            _displayedModels = State(initialValue: [])
        }
    }

    private var currentInfo: Providers.Provider? {
        providers.first { Providers.canonicalId($0.id) == activeProvider }
    }

    private var currentCatalogSignature: CatalogSignature? {
        guard allowModelChange, let info = currentInfo, !info.models.isEmpty else { return nil }
        return CatalogSignature(
            providerId: activeProvider,
            models: info.models,
            modelNames: info.modelNames
        )
    }

    private var effectiveModel: String {
        let trimmed = activeModel.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmed.isEmpty { return trimmed }
        return defaultModels[activeProvider] ?? ""
    }

    private var efforts: [String] {
        Providers.resolvedEfforts(for: effectiveModel, provider: currentInfo)
    }

    private func refreshCatalog(for providerId: String) {
        guard allowModelChange,
            let info = providers.first(where: { Providers.canonicalId($0.id) == providerId }),
            !info.models.isEmpty
        else {
            if !query.isEmpty {
                query = ""
            }
            activeCatalog = Providers.ModelCatalogIndex(providerId: providerId)
            displayedModels = []
            return
        }
        if info.models.count <= 4, !query.isEmpty {
            query = ""
        }
        let sig = CatalogSignature(
            providerId: providerId,
            models: info.models,
            modelNames: info.modelNames
        )
        let index: Providers.ModelCatalogIndex
        if let cached = catalogCache[providerId], cached.signature == sig {
            index = cached.index
        } else {
            index = Providers.ModelCatalogIndex.build(for: info)
            catalogCache[providerId] = CachedCatalog(signature: sig, index: index)
        }
        activeCatalog = index
        displayedModels = index.filter(query: query)
    }

    var body: some View {
        let info = currentInfo
        let hasModels = allowModelChange && !(info?.models.isEmpty ?? true)
        let showSearch = hasModels && (info?.models.count ?? 0) > 4
        let activeEfforts = efforts
        let showEfforts = !activeEfforts.isEmpty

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
            .padding(.bottom, showSearch ? 8 : 10)

            if showSearch {
                BoardSearchField(prompt: "Search models...", text: $query, size: .small)
                    .padding(.horizontal, 12)
                    .padding(.bottom, 8)
            }

            List {
                if allowProviderChange && !providers.isEmpty {
                    Section {
                        BoardMenuLabel(title: "Provider")
                            .listRowInsets(EdgeInsets(top: 2, leading: 12, bottom: 4, trailing: 12))
                            .listRowSeparator(.hidden)
                            .listRowBackground(Color.clear)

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
                                if activeProvider != canonical {
                                    query = ""
                                    activeProvider = canonical
                                    let nextModel = defaultModels[canonical] ?? ""
                                    activeModel = nextModel
                                    refreshCatalog(for: canonical)
                                    let nextInfo = providers.first {
                                        Providers.canonicalId($0.id) == canonical
                                    }
                                    draftEffort =
                                        Providers.reconcileEffort(
                                            draftEffort, for: nextModel, provider: nextInfo
                                        ) ?? ""
                                }
                                onSelectProvider(canonical)
                            }
                            .listRowInsets(EdgeInsets(top: 1, leading: 12, bottom: 1, trailing: 12))
                            .listRowSeparator(.hidden)
                            .listRowBackground(Color.clear)
                        }

                        if hasModels || showEfforts {
                            BoardMenuDivider()
                                .listRowInsets(
                                    EdgeInsets(top: 10, leading: 12, bottom: 6, trailing: 12)
                                )
                                .listRowSeparator(.hidden)
                                .listRowBackground(Color.clear)
                        }
                    }
                }

                if hasModels {
                    Section {
                        BoardMenuLabel(title: "Model")
                            .listRowInsets(EdgeInsets(top: 2, leading: 12, bottom: 4, trailing: 12))
                            .listRowSeparator(.hidden)
                            .listRowBackground(Color.clear)

                        if displayedModels.isEmpty {
                            Text("No matching models")
                                .boardFont(.bodyMedium)
                                .foregroundStyle(Board.textTertiary)
                                .listRowInsets(
                                    EdgeInsets(top: 8, leading: 20, bottom: 8, trailing: 20)
                                )
                                .listRowSeparator(.hidden)
                                .listRowBackground(Color.clear)
                        } else {
                            ForEach(displayedModels) { item in
                                let isOn = item.id == activeModel
                                ModelPickerRow(
                                    entry: item,
                                    isSelected: isOn,
                                    effortVersion: draftEffort
                                ) {
                                    activeModel = item.id
                                    onSelectModel(activeProvider, item.id)
                                    dismiss()
                                }
                                .equatable()
                                .listRowInsets(
                                    EdgeInsets(top: 1, leading: 12, bottom: 1, trailing: 12)
                                )
                                .listRowSeparator(.hidden)
                                .listRowBackground(Color.clear)
                            }
                        }

                        if showEfforts {
                            BoardMenuDivider()
                                .listRowInsets(
                                    EdgeInsets(top: 10, leading: 12, bottom: 6, trailing: 12)
                                )
                                .listRowSeparator(.hidden)
                                .listRowBackground(Color.clear)
                        }
                    }
                    .id(activeProvider)
                }

                if showEfforts {
                    Section {
                        BoardEffortSlider(
                            levels: activeEfforts,
                            selected: draftEffort,
                            onSelect: { effort in
                                guard
                                    draftEffort.caseInsensitiveCompare(effort) != .orderedSame
                                else {
                                    return
                                }
                                draftEffort = effort
                                onSelectEffort(effort)
                            }
                        )
                        .listRowInsets(EdgeInsets(top: 4, leading: 16, bottom: 24, trailing: 16))
                        .listRowSeparator(.hidden)
                        .listRowBackground(Color.clear)
                    }
                }
            }
            .listStyle(.plain)
            .listSectionSpacing(0)
            .contentMargins(.bottom, showEfforts ? 0 : 24, for: .scrollContent)
            .scrollContentBackground(.hidden)
            .scrollIndicators(.hidden)
            .scrollDismissesKeyboard(.interactively)
        }
        .onChange(of: query) { _, nextQuery in
            displayedModels = activeCatalog.filter(query: nextQuery)
        }
        .onChange(of: currentCatalogSignature) { _, _ in
            refreshCatalog(for: activeProvider)
        }
        .onChange(of: selectedModel) { _, nextModel in
            activeModel = nextModel
        }
        .onChange(of: selectedEffort) { _, nextEffort in
            draftEffort = nextEffort
        }
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
        .presentationCornerRadius(24)
        .presentationBackground(Board.backgroundFull)
    }
}

private struct ModelPickerRow: View, Equatable {
    let entry: Providers.ModelCatalogEntry
    let isSelected: Bool
    let effortVersion: String
    let action: () -> Void

    nonisolated static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.entry == rhs.entry
            && lhs.isSelected == rhs.isSelected
            && lhs.effortVersion == rhs.effortVersion
    }

    var body: some View {
        Button(action: action) {
            HStack(spacing: 10) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: entry.display.name)
                        .boardFont(.bodyMedium)
                        .foregroundStyle(Board.textPrimary)
                        .multilineTextAlignment(.leading)
                        .lineLimit(2)
                    if let caption = entry.caption, !caption.isEmpty {
                        Text(verbatim: caption)
                            .boardFont(.caption1Regular)
                            .foregroundStyle(Board.textSecondary)
                            .lineLimit(1)
                    }
                }
                Spacer(minLength: 4)
                BoardRadioDot(selected: isSelected, showShadow: false)
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 7)
            .frame(minHeight: 38)
            .contentShape(.rect)
        }
        .buttonStyle(ModelPickerRowButtonStyle(isSelected: isSelected))
        .accessibilityLabel(Text(verbatim: entry.accessibleLabel))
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
    }
}
