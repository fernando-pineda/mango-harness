public enum Providers {
    public struct UsageWindow: Model {
        @Default public var label: String
        @Default public var usedPct: Int
        @Default public var window: String
        public var resetsAt: Int?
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

    public struct State: Model, DefaultValue {
        @Default public var providers: [Provider]

        public static let defaultValue = State()
    }

    public enum Command: Encodable, Sendable {
        case refreshUsage

        public func encode(to encoder: any Encoder) throws {
            try TaggedCommand("refresh_usage").encode(to: encoder)
        }
    }

    public enum Event: Decodable, Sendable {
        case providerUpserted(Provider)

        public init(from decoder: any Decoder) throws {
            let tagged = try Tagged(from: decoder)
            switch tagged.type {
            case "provider_upserted": self = .providerUpserted(try tagged.data())
            default: throw UnknownVariant(name: tagged.type)
            }
        }
    }
}

extension Providers.State {
    public mutating func apply(_ event: Providers.Event) {
        switch event {
        case .providerUpserted(let provider): providers.upsert(provider)
        }
    }
}
