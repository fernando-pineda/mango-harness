import Foundation
import HarnessProtocol

public enum SettingsDefaults {
    public static func models(
        for providerId: String,
        providers: [Providers.Provider],
        settings: Settings.State
    ) -> [String] {
        let canonical = Providers.canonicalId(providerId)
        let listed =
            providers
            .first { Providers.canonicalId($0.id) == canonical }?
            .models ?? []
        if !listed.isEmpty { return listed }
        if let fallback = settings.providerConfig(for: canonical)?.defaultModel,
            !fallback.isEmpty
        {
            return [fallback]
        }
        return []
    }

    public static func learningProviderIds(
        providers: [Providers.Provider],
        settings: Settings.State
    ) -> [String] {
        let configured = settings.providers
            .filter(\.enabled)
            .map { Providers.canonicalId($0.id) }
        var seen: Set<String> = []
        let candidates = (configured.isEmpty
            ? providers.map { Providers.canonicalId($0.id) }
            : configured)
            .filter { seen.insert($0).inserted }
        return candidates.filter {
            !models(for: $0, providers: providers, settings: settings).isEmpty
        }
    }

    public static func togglingLearning(
        _ chief: Settings.Chief,
        enabled: Bool,
        providers: [Providers.Provider],
        settings: Settings.State
    ) -> Settings.Chief {
        var next = chief
        next.selfLearning.enabled = enabled
        if enabled {
            let validProviders = learningProviderIds(providers: providers, settings: settings)
            let currentProvider = Providers.canonicalId(
                next.selfLearning.provider.trimmingCharacters(in: .whitespacesAndNewlines))
            if currentProvider.isEmpty || !validProviders.contains(currentProvider),
                let firstProvider = validProviders.first
            {
                next.selfLearning.provider = firstProvider
            } else if !currentProvider.isEmpty {
                next.selfLearning.provider = currentProvider
            }
            let availableModels = models(
                for: next.selfLearning.provider,
                providers: providers,
                settings: settings
            )
            let currentModel = next.selfLearning.model.trimmingCharacters(
                in: .whitespacesAndNewlines)
            if (currentModel.isEmpty || !availableModels.contains(currentModel)),
                let firstModel = availableModels.first
            {
                next.selfLearning.model = firstModel
            }
        }
        return next
    }

    public static func selectingLearningProvider(
        _ chief: Settings.Chief,
        providerId: String,
        providers: [Providers.Provider],
        settings: Settings.State
    ) -> Settings.Chief {
        var next = chief
        let canonical = Providers.canonicalId(providerId)
        let available = models(for: canonical, providers: providers, settings: settings)
        next.selfLearning.provider = canonical
        if !available.contains(next.selfLearning.model) {
            next.selfLearning.model = available.first ?? ""
        }
        return next
    }
}
