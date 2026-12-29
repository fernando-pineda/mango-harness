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

    public struct Provider: Model, Identifiable {
        public var id: String
        @Default public var label: String
        @Default public var available: Bool
        @Default public var models: [String]
        @Default public var modelNames: [String: String]
        @Default public var efforts: [String]
        @Default public var commands: [ProviderCommand]
        public var usage: Usage?

        public func displayName(for model: String) -> String {
            if let named = modelNames[model], !named.isEmpty {
                return named
            }
            let base = Self.stripEffortSuffix(model)
            if let named = modelNames[base], !named.isEmpty {
                return named
            }
            if let slash = base.lastIndex(of: "\\") {
                let tail = base[base.index(after: slash)...]
                if !tail.isEmpty {
                    return String(tail)
                }
            }
            return base
        }

        private static func stripEffortSuffix(_ model: String) -> String {
            for suffix in ["-minimal", "-low", "-medium", "-high", "-xhigh", "-max"] {
                if model.lowercased().hasSuffix(suffix) {
                    return String(model.dropLast(suffix.count))
                }
            }
            return model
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

    public struct State: Model, DefaultValue {
        @Default public var providers: [Provider]
        @Default public var registry: [RegistryEntry]
        public var registryVersion: String?
        public var registrySyncedAt: Int?

        public static let defaultValue = State()

        public var deduplicated: [Provider] {
            var out: [(Provider, Bool)] = []
            for provider in providers {
                let canonical = Providers.canonicalId(provider.id)
                let isCanonical = provider.id == canonical
                if let index = out.firstIndex(where: { Providers.canonicalId($0.0.id) == canonical })
                {
                    if isCanonical && !out[index].1 {
                        out[index] = (provider, true)
                    }
                } else {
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
            var normalized = provider
            normalized.id = Providers.canonicalId(provider.id)
            var replaced = false
            var next: [Providers.Provider] = []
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
