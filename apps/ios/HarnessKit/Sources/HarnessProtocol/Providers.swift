public enum Providers {
    public struct UsageWindow: Model {
        @Default public var label: String
        @Default public var usedPct: Int
        @Default public var window: String
        public var resetsAt: Int?

        public init(label: String = "", usedPct: Int = 0, window: String = "", resetsAt: Int? = nil)
        {
            self.label = label
            self.usedPct = usedPct
            self.window = window
            self.resetsAt = resetsAt
        }
    }

    public struct Usage: Model {
        @Default public var usedPct: Int
        @Default public var window: String
        public var resetsAt: Int?
        @Default public var windows: [UsageWindow]
    }

    public struct ProviderCommand: Model {
        public var name: String
        @Default public var description: String
        public var inputHint: String?
    }

    public struct ModelDisplay: Equatable, Sendable {
        public let name: String
        public let subProvider: String?
        public let full: String

        public init(name: String, subProvider: String? = nil, full: String? = nil) {
            self.name = name
            self.subProvider = subProvider
            if let full {
                self.full = full
            } else if let subProvider, !subProvider.isEmpty {
                self.full = "\(subProvider) / \(name)"
            } else {
                self.full = name
            }
        }

        public var inlineWithSubProvider: String {
            if let subProvider, !subProvider.isEmpty {
                return "\(name) · \(subProvider)"
            }
            return name
        }
    }

    public enum UnavailableCode: String, Model, Hashable, DefaultValue {
        case disabled
        case notSupported = "not_supported"
        case notInstalled = "not_installed"
        case invalidCommand = "invalid_command"
        case customCommand = "custom_command"
        case oldCli = "old_cli"
        case signInRequired = "sign_in_required"
        case timedOut = "timed_out"
        case noModels = "no_models"
        case startFailed = "start_failed"
        case rulesFailed = "rules_failed"
        case refused
        case failed
        case unknown

        public static let defaultValue = UnavailableCode.unknown

        public init(from decoder: any Decoder) throws {
            let container = try decoder.singleValueContainer()
            if container.decodeNil() {
                self = .unknown
                return
            }
            let raw = try container.decode(String.self)
            self = Self(rawValue: raw) ?? .unknown
        }
    }

    public struct UnavailableReason: Model {
        @Default public var code: UnavailableCode
        public var message: String?
        public var reported: String?
        public var needed: String?

        public init(
            code: UnavailableCode = .unknown,
            message: String? = nil,
            reported: String? = nil,
            needed: String? = nil
        ) {
            self.code = code
            self.message = message
            self.reported = reported
            self.needed = needed
        }

        public var safeMessage: String? {
            guard let trimmed = message?.trimmingCharacters(in: .whitespacesAndNewlines),
                !trimmed.isEmpty,
                !trimmed.lowercased().contains("acp")
            else {
                return nil
            }
            return trimmed
        }
    }

    public static let canonicalEffortOrder: [String] = [
        "none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra", "persistent",
    ]
    public static let defaultEfforts: [String] = ["low", "medium", "high", "xhigh"]

    public enum ModelEfforts: Equatable, Sendable {
        case known([String])
        case fallback([String])
    }

    public struct Provider: Model, Identifiable {
        public var id: String
        @Default public var label: String
        @Default public var available: Bool
        @Default public var models: [String]
        @Default public var modelNames: [String: String]
        @Default public var efforts: [String]
        @Default public var modelEfforts: [String: [String]]
        @Default public var commands: [ProviderCommand]
        public var usage: Usage?
        public var unavailableReason: UnavailableReason?

        public func modelDisplay(for model: String) -> ModelDisplay {
            Providers.modelDisplay(for: model, provider: self)
        }

        public func displayName(for model: String) -> String {
            modelDisplay(for: model).name
        }

        public func effortsForModel(_ model: String) -> Providers.ModelEfforts {
            let trimmed = model.trimmingCharacters(in: .whitespacesAndNewlines)
            if !trimmed.isEmpty, !modelEfforts.isEmpty {
                if let levels = modelEfforts[trimmed] {
                    return .known(levels)
                }
                let stripped = Providers.splitEffortSuffix(trimmed)?.base
                if let stripped, let levels = modelEfforts[stripped] {
                    return .known(levels)
                }
                if !trimmed.contains("/"), !trimmed.contains("\\") {
                    let needle = stripped ?? trimmed
                    var matched: [String]?
                    var ambiguous = false
                    for (key, levels) in modelEfforts {
                        let short = String(Providers.basename(key))
                        let shortBase = Providers.splitEffortSuffix(short)?.base ?? short
                        if short == trimmed || short == needle || shortBase == needle {
                            if matched != nil {
                                ambiguous = true
                                break
                            }
                            matched = levels
                        }
                    }
                    if !ambiguous, let matched {
                        return .known(matched)
                    }
                }
            }
            if trimmed.isEmpty, !modelEfforts.isEmpty {
                return .known(efforts)
            }
            return .fallback(efforts)
        }

        public func resolvedEfforts(for model: String) -> [String] {
            switch effortsForModel(model) {
            case .known(let levels):
                Providers.normalizeEfforts(levels)
            case .fallback(let levels) where !levels.isEmpty:
                Providers.normalizeEfforts(levels)
            case .fallback:
                Providers.defaultEfforts
            }
        }

        public func supportsEffort(_ effort: String, for model: String) -> Bool {
            let wanted = effort.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !wanted.isEmpty else { return false }
            return resolvedEfforts(for: model).contains {
                Providers.asciiEqualsIgnoreCase($0, wanted)
            }
        }

        public func reconcileEffort(_ effort: String, for model: String) -> String? {
            let wanted = effort.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !wanted.isEmpty else { return nil }
            switch effortsForModel(model) {
            case .known(let levels):
                return Providers.normalizeEfforts(levels).first {
                    Providers.asciiEqualsIgnoreCase($0, wanted)
                }
            case .fallback(let levels) where !levels.isEmpty:
                return Providers.normalizeEfforts(levels).first {
                    Providers.asciiEqualsIgnoreCase($0, wanted)
                }
            case .fallback:
                return wanted
            }
        }
    }

    public static func resolvedEfforts(for model: String, provider: Provider?) -> [String] {
        provider?.resolvedEfforts(for: model) ?? defaultEfforts
    }

    public static func reconcileEffort(_ effort: String, for model: String, provider: Provider?)
        -> String?
    {
        let wanted = effort.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !wanted.isEmpty else { return nil }
        guard let provider else { return wanted }
        return provider.reconcileEffort(wanted, for: model)
    }

    private static let effortSuffixes: [String] = [
        "minimal", "low", "medium", "high", "xhigh", "max", "ultra", "persistent",
    ]

    private static func asciiLower(_ byte: UInt8) -> UInt8 {
        (byte >= 65 && byte <= 90) ? (byte &+ 32) : byte
    }

    private static func asciiEqualsIgnoreCase(_ a: some StringProtocol, _ b: some StringProtocol)
        -> Bool
    {
        let lhs = a.utf8
        let rhs = b.utf8
        guard lhs.count == rhs.count else { return false }
        var i = lhs.startIndex
        var j = rhs.startIndex
        while i != lhs.endIndex {
            if asciiLower(lhs[i]) != asciiLower(rhs[j]) {
                return false
            }
            i = lhs.index(after: i)
            j = rhs.index(after: j)
        }
        return true
    }

    private static func basename(_ key: String) -> Substring {
        if let sep = key.lastIndex(where: { $0 == "/" || $0 == "\\" }) {
            return key[key.index(after: sep)...]
        }
        return key[...]
    }

    public static func canonicalEffortRank(_ level: String) -> Int {
        for (index, known) in canonicalEffortOrder.enumerated() {
            if asciiEqualsIgnoreCase(known, level) {
                return index
            }
        }
        return canonicalEffortOrder.count
    }

    public static func normalizeEfforts(_ raw: [String]) -> [String] {
        var deduped: [String] = []
        deduped.reserveCapacity(raw.count)
        for item in raw {
            let trimmed = item.trimmingCharacters(in: .whitespacesAndNewlines)
            if trimmed.isEmpty || asciiEqualsIgnoreCase(trimmed, "default") {
                continue
            }
            if !deduped.contains(where: { asciiEqualsIgnoreCase($0, trimmed) }) {
                deduped.append(trimmed)
            }
        }
        return deduped
            .enumerated()
            .sorted { lhs, rhs in
                let lr = canonicalEffortRank(lhs.element)
                let rr = canonicalEffortRank(rhs.element)
                return lr == rr ? lhs.offset < rhs.offset : lr < rr
            }
            .map(\.element)
    }

    public static func splitEffortSuffix(_ id: String) -> (base: String, level: String)? {
        if id.hasSuffix("]") {
            let withoutEnd = id.dropLast()
            if let openBracket = withoutEnd.lastIndex(of: "[") {
                let base = withoutEnd[..<openBracket]
                let suffix = withoutEnd[withoutEnd.index(after: openBracket)...]
                    .trimmingCharacters(in: .whitespacesAndNewlines)
                if !base.isEmpty,
                    let level = effortSuffixes.first(where: { asciiEqualsIgnoreCase($0, suffix) })
                {
                    return (base: String(base), level: level)
                }
            }
        }
        guard let dash = id.lastIndex(of: "-") else { return nil }
        let base = id[..<dash]
        guard !base.isEmpty else { return nil }
        let suffix = id[id.index(after: dash)...]
        guard let level = effortSuffixes.first(where: { asciiEqualsIgnoreCase($0, suffix) }) else {
            return nil
        }
        return (base: String(base), level: level)
    }

    private static func stripEffortSuffix(_ model: String) -> String {
        splitEffortSuffix(model)?.base ?? model
    }

    private static func cleanDisplayName(_ raw: String) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.hasSuffix(")"), let openParen = trimmed.lastIndex(of: "(") {
            let inner = trimmed[
                trimmed.index(after: openParen)..<trimmed.index(before: trimmed.endIndex)
            ]
            .trimmingCharacters(in: .whitespacesAndNewlines)
            if effortSuffixes.contains(where: { asciiEqualsIgnoreCase($0, inner) }) {
                return trimmed[..<openParen].trimmingCharacters(in: .whitespacesAndNewlines)
            }
        }
        if trimmed.hasSuffix("]"), let openBracket = trimmed.lastIndex(of: "[") {
            let inner = trimmed[
                trimmed.index(after: openBracket)..<trimmed.index(before: trimmed.endIndex)
            ]
            .trimmingCharacters(in: .whitespacesAndNewlines)
            if effortSuffixes.contains(where: { asciiEqualsIgnoreCase($0, inner) }) {
                return trimmed[..<openBracket].trimmingCharacters(in: .whitespacesAndNewlines)
            }
        }
        return trimmed
    }

    private static func splitCompositeLabel(_ label: String) -> ModelDisplay {
        let trimmed = label.trimmingCharacters(in: .whitespacesAndNewlines)
        if let range = trimmed.range(of: " / ", options: .backwards) {
            let sub = trimmed[..<range.lowerBound].trimmingCharacters(in: .whitespacesAndNewlines)
            let name = trimmed[range.upperBound...].trimmingCharacters(in: .whitespacesAndNewlines)
            if !sub.isEmpty, !name.isEmpty {
                return ModelDisplay(name: name, subProvider: sub, full: "\(sub) / \(name)")
            }
        }
        return ModelDisplay(name: trimmed, subProvider: nil, full: trimmed)
    }

    private static func humanizeSegment(_ raw: String) -> String {
        let base = stripEffortSuffix(raw.trimmingCharacters(in: .whitespacesAndNewlines))
        let parts = base.split(whereSeparator: { $0 == "-" || $0 == "_" }).map(String.init)
        guard !parts.isEmpty else { return "" }
        var out: [String] = []
        out.reserveCapacity(parts.count)
        var i = 0
        while i < parts.count {
            let part = parts[i]
            let lower = part.lowercased()
            if i + 1 < parts.count,
                part.allSatisfy(\.isASCII), part.allSatisfy(\.isNumber),
                parts[i + 1].allSatisfy(\.isASCII), parts[i + 1].allSatisfy(\.isNumber),
                part.count <= 2, parts[i + 1].count <= 2
            {
                out.append("\(part).\(parts[i + 1])")
                i += 2
                continue
            }
            if lower == "gpt", i + 1 < parts.count,
                let nextFirst = parts[i + 1].first, nextFirst.isASCII, nextFirst.isNumber
            {
                out.append("GPT-\(parts[i + 1])")
                i += 2
                continue
            }
            let formatted: String
            switch lower {
            case "gpt": formatted = "GPT"
            case "ai": formatted = "AI"
            case "aws": formatted = "AWS"
            case "deepseek": formatted = "DeepSeek"
            case "opencode": formatted = "OpenCode"
            case "openai": formatted = "OpenAI"
            case "glm": formatted = "GLM"
            case "qwen": formatted = "Qwen"
            case "kimi": formatted = "Kimi"
            case "minimax": formatted = "MiniMax"
            default:
                if lower.hasPrefix("v"), lower.count > 1,
                    let second = lower.dropFirst().first, second.isASCII, second.isNumber
                {
                    formatted = "V\(part.dropFirst())"
                } else if let first = part.first {
                    formatted = first.uppercased() + part.dropFirst()
                } else {
                    formatted = ""
                }
            }
            out.append(formatted)
            i += 1
        }
        return out.joined(separator: " ")
    }

    public static func modelDisplay(for model: String, provider: Provider? = nil) -> ModelDisplay {
        let trimmed = model.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return ModelDisplay(name: "") }
        let base = stripEffortSuffix(trimmed)
        if let provider, !provider.modelNames.isEmpty {
            let direct = provider.modelNames[trimmed]?.trimmingCharacters(in: .whitespacesAndNewlines)
            let named: String?
            if let direct, !direct.isEmpty {
                named = direct
            } else if base != trimmed,
                let fallback = provider.modelNames[base]?.trimmingCharacters(in: .whitespacesAndNewlines),
                !fallback.isEmpty
            {
                named = fallback
            } else {
                named = nil
            }
            if let named {
                let cleaned = cleanDisplayName(named)
                if !cleaned.isEmpty {
                    if cleaned.contains(" / ") {
                        return splitCompositeLabel(cleaned)
                    }
                    let isRawSlashedId =
                        (cleaned == trimmed || cleaned == base) && cleaned.contains("/")
                    if !isRawSlashedId {
                        return ModelDisplay(name: cleaned, subProvider: nil, full: cleaned)
                    }
                }
            }
        }
        if let slash = base.lastIndex(of: "\\") {
            let tail = String(base[base.index(after: slash)...])
            if !tail.isEmpty {
                return ModelDisplay(name: tail, subProvider: nil, full: tail)
            }
            return ModelDisplay(name: base, subProvider: nil, full: base)
        }
        if let slash = base.firstIndex(of: "/") {
            let prefix = String(base[..<slash])
            let rest = String(base[base.index(after: slash)...])
            let modelPart = rest.split(separator: "/").last.map(String.init) ?? rest
            let left = humanizeSegment(prefix)
            let right = humanizeSegment(modelPart)
            if !left.isEmpty, !right.isEmpty {
                return ModelDisplay(name: right, subProvider: left, full: "\(left) / \(right)")
            }
            if !right.isEmpty {
                return ModelDisplay(name: right, subProvider: nil, full: right)
            }
        }
        return ModelDisplay(name: base, subProvider: nil, full: base)
    }

    public struct ModelCatalogEntry: Identifiable, Equatable, Sendable {
        public let id: String
        public let display: ModelDisplay
        public let caption: String?
        public let accessibleLabel: String
        public let searchHaystack: String

        public init(
            id: String,
            display: ModelDisplay,
            caption: String?,
            accessibleLabel: String,
            searchHaystack: String
        ) {
            self.id = id
            self.display = display
            self.caption = caption
            self.accessibleLabel = accessibleLabel
            self.searchHaystack = searchHaystack
        }
    }

    public struct ModelCatalogIndex: Equatable, Sendable {
        public let providerId: String
        public let entries: [ModelCatalogEntry]

        public init(providerId: String = "", entries: [ModelCatalogEntry] = []) {
            self.providerId = providerId
            self.entries = entries
        }

        private static func tailOf(_ raw: String) -> String {
            raw.split(separator: "/").last.map(String.init) ?? raw
        }

        public static func build(for provider: Provider?) -> ModelCatalogIndex {
            guard let provider else { return ModelCatalogIndex() }
            let all = provider.models
            guard !all.isEmpty else {
                return ModelCatalogIndex(providerId: canonicalId(provider.id), entries: [])
            }

            var seen: Set<String> = []
            seen.reserveCapacity(all.count)
            var unique: [String] = []
            unique.reserveCapacity(all.count)
            for model in all where seen.insert(model).inserted {
                unique.append(model)
            }

            struct LabelKey: Hashable {
                let name: String
                let sub: String?
            }

            struct TailKey: Hashable {
                let label: LabelKey
                let tail: String
            }

            struct Resolved {
                let model: String
                let display: ModelDisplay
                let labelKey: LabelKey
                let tail: String
                let tailKey: TailKey
            }

            var resolved: [Resolved] = []
            resolved.reserveCapacity(unique.count)
            var counts: [LabelKey: Int] = [:]
            counts.reserveCapacity(unique.count)
            var tailCounts: [TailKey: Int] = [:]
            tailCounts.reserveCapacity(unique.count)

            for model in unique {
                let parts = Providers.modelDisplay(for: model, provider: provider)
                let labelKey = LabelKey(
                    name: parts.name.lowercased(),
                    sub: parts.subProvider?.lowercased()
                )
                let tail = tailOf(model)
                let tailKey = TailKey(label: labelKey, tail: tail.lowercased())
                counts[labelKey, default: 0] += 1
                tailCounts[tailKey, default: 0] += 1
                resolved.append(
                    Resolved(
                        model: model,
                        display: parts,
                        labelKey: labelKey,
                        tail: tail,
                        tailKey: tailKey
                    )
                )
            }

            var entries: [ModelCatalogEntry] = []
            entries.reserveCapacity(resolved.count)
            for item in resolved {
                let collides = (counts[item.labelKey] ?? 0) > 1
                let tailCollides = collides && (tailCounts[item.tailKey] ?? 0) > 1
                let disambiguator = tailCollides ? item.model : item.tail
                let caption: String? =
                    switch (item.display.subProvider, collides) {
                    case (let sub?, true): "\(sub) · \(disambiguator)"
                    case (let sub?, false): sub
                    case (nil, true): item.model
                    case (nil, false): nil
                    }
                let accessible = collides ? "\(item.display.full) (\(disambiguator))" : item.display.full
                let haystack = "\(item.display.full.lowercased()) \(item.model.lowercased())"
                entries.append(
                    ModelCatalogEntry(
                        id: item.model,
                        display: item.display,
                        caption: caption,
                        accessibleLabel: accessible,
                        searchHaystack: haystack
                    )
                )
            }

            return ModelCatalogIndex(providerId: canonicalId(provider.id), entries: entries)
        }

        public func filter(query: String) -> [ModelCatalogEntry] {
            let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmed.isEmpty else { return entries }
            let tokens = trimmed
                .lowercased()
                .split(whereSeparator: \.isWhitespace)
            guard !tokens.isEmpty else { return entries }
            return entries.filter { entry in
                tokens.allSatisfy { entry.searchHaystack.contains($0) }
            }
        }
    }

    public static func canonicalId(_ raw: String) -> String {
        let lower = raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return lower == "fireworks" ? "opencode" : lower
    }

    public static func displayLabel(for raw: String) -> String {
        switch canonicalId(raw) {
        case "anthropic": "Anthropic"
        case "google": "Google"
        case "openai": "OpenAI"
        case "opencode": "OpenCode"
        case "zcode": "ZCode"
        default: raw.isEmpty ? "Provider" : raw
        }
    }

    public static func programName(for raw: String) -> String {
        switch canonicalId(raw) {
        case "anthropic": "claude"
        case "google": "gemini"
        case "openai": "codex"
        case "opencode": "opencode"
        case "zcode": "zcode"
        default: raw
        }
    }

    public struct RegistryEntry: Model, Identifiable {
        public var id: String
        @Default public var name: String
        @Default public var version: String
        @Default public var description: String
        @Default public var command: String
        @Default public var installed: Bool
        public var updateAvailable: String?
    }

    fileprivate static func normalized(_ provider: Provider) -> Provider {
        var copy = provider
        let canonical = canonicalId(provider.id)
        if canonical != provider.id {
            copy.id = canonical
            if copy.label.isEmpty || asciiEqualsIgnoreCase(copy.label, "fireworks") {
                copy.label = "OpenCode"
            }
        }
        copy.efforts = normalizeEfforts(copy.efforts)
        if !copy.modelEfforts.isEmpty {
            copy.modelEfforts = copy.modelEfforts.mapValues { normalizeEfforts($0) }
        }
        if copy.available {
            copy.unavailableReason = nil
        }
        return copy
    }

    public struct State: Model, DefaultValue {
        @Default public var providers: [Provider]
        @Default public var registry: [RegistryEntry]
        public var registryVersion: String?
        public var registrySyncedAt: Int?

        public init() {}

        public static let defaultValue = State()

        public var deduplicated: [Provider] {
            var out: [(Provider, Bool)] = []
            out.reserveCapacity(providers.count)
            var indexByCanonical: [String: Int] = [:]
            indexByCanonical.reserveCapacity(providers.count)
            for raw in providers {
                let canonical = Providers.canonicalId(raw.id)
                let isCanonical = raw.id == canonical
                let provider = Providers.normalized(raw)
                if let index = indexByCanonical[canonical] {
                    if isCanonical && !out[index].1 {
                        out[index] = (provider, true)
                    }
                } else {
                    indexByCanonical[canonical] = out.count
                    out.append((provider, isCanonical))
                }
            }
            return out.map(\.0)
        }
    }

    public enum Command: Encodable, Sendable {
        case refreshUsage
        case syncRegistry
        case installRegistryProvider(id: String)
        case updateRegistryProvider(id: String)

        public func encode(to encoder: any Encoder) throws {
            switch self {
            case .refreshUsage:
                try TaggedCommand("refresh_usage").encode(to: encoder)
            case .syncRegistry:
                try TaggedCommand("sync_registry").encode(to: encoder)
            case .installRegistryProvider(let id):
                try TaggedCommand("install_registry_provider", ["id": id]).encode(to: encoder)
            case .updateRegistryProvider(let id):
                try TaggedCommand("update_registry_provider", ["id": id]).encode(to: encoder)
            }
        }
    }

    public struct RegistrySyncedUpdate: Decodable, Sendable {
        @Default public var entries: [RegistryEntry]
        public var version: String?
        @Default public var syncedAt: Int
    }

    public enum Event: Decodable, Sendable {
        case providerUpserted(Provider)
        case registrySynced(RegistrySyncedUpdate)

        public init(from decoder: any Decoder) throws {
            let tagged = try Tagged(from: decoder)
            switch tagged.type {
            case "provider_upserted": self = .providerUpserted(try tagged.data())
            case "registry_synced": self = .registrySynced(try tagged.data())
            default: throw UnknownVariant(name: tagged.type)
            }
        }
    }
}

extension Providers.State {
    public mutating func apply(_ event: Providers.Event) {
        switch event {
        case .providerUpserted(let provider):
            let normalized = Providers.normalized(provider)
            var replaced = false
            var next: [Providers.Provider] = []
            next.reserveCapacity(providers.count + 1)
            for existing in providers {
                if Providers.canonicalId(existing.id) == normalized.id {
                    if !replaced {
                        next.append(normalized)
                        replaced = true
                    }
                } else {
                    next.append(existing)
                }
            }
            if !replaced { next.append(normalized) }
            providers = next
        case .registrySynced(let update):
            registry = update.entries
            registryVersion = update.version
            registrySyncedAt = update.syncedAt
        }
    }
}
