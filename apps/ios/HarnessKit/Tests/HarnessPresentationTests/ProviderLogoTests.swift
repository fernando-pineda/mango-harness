import Foundation
import HarnessPresentation
import HarnessProtocol
import Testing

struct ProviderLogoTests {
    @Test func mapsKnownProvidersAndLegacyAliases() {
        #expect(ProviderLogo(providerId: "anthropic") == .anthropic)
        #expect(ProviderLogo(providerId: "  Anthropic ") == .anthropic)
        #expect(ProviderLogo(providerId: "google") == .google)
        #expect(ProviderLogo(providerId: "GOOGLE") == .google)
        #expect(ProviderLogo(providerId: "openai") == .openai)
        #expect(ProviderLogo(providerId: "OpenAI") == .openai)
        #expect(ProviderLogo(providerId: "opencode") == .opencode)
        #expect(ProviderLogo(providerId: "fireworks") == .opencode)
        #expect(ProviderLogo(providerId: "  Fireworks\n") == .opencode)
        #expect(ProviderLogo(providerId: "zcode") == .zcode)
        #expect(ProviderLogo(providerId: "  ZCode ") == .zcode)
    }

    @Test func fallsBackToGenericForUnknownOrEmptyIds() {
        #expect(ProviderLogo(providerId: "") == .generic)
        #expect(ProviderLogo(providerId: "   ") == .generic)
        #expect(ProviderLogo(providerId: "custom-vendor") == .generic)
        #expect(ProviderLogo(providerId: "ollama") == .generic)
    }

    @Test func assetNamesAndMulticolorFlagMatchDesktop() {
        #expect(ProviderLogo.anthropic.assetName == "provider-anthropic")
        #expect(ProviderLogo.google.assetName == "provider-google")
        #expect(ProviderLogo.openai.assetName == "provider-openai")
        #expect(ProviderLogo.opencode.assetName == "provider-opencode")
        #expect(ProviderLogo.zcode.assetName == "provider-zcode")
        #expect(ProviderLogo.generic.assetName == "provider-generic")

        #expect(ProviderLogo.google.isMulticolor)
        for logo in ProviderLogo.allCases where logo != .google {
            #expect(!logo.isMulticolor)
        }
    }

    @Test func brandColorsMatchDesktopThemeTokens() {
        #expect(ProviderLogo.anthropic.darkHex == 0xd97757)
        #expect(ProviderLogo.anthropic.lightHex == 0xd97757)
        #expect(ProviderLogo.google.darkHex == 0x4285f4)
        #expect(ProviderLogo.google.lightHex == 0x4285f4)
        #expect(ProviderLogo.openai.darkHex == 0x10a37f)
        #expect(ProviderLogo.openai.lightHex == 0x10a37f)
        #expect(ProviderLogo.opencode.darkHex == 0xe5e5e5)
        #expect(ProviderLogo.opencode.lightHex == 0x211e1e)
        #expect(ProviderLogo.zcode.darkHex == 0x6366f1)
        #expect(ProviderLogo.zcode.lightHex == 0x4f46e5)
        #expect(ProviderLogo.generic.darkHex == 0x83838d)
        #expect(ProviderLogo.generic.lightHex == 0x71717a)
    }

    @Test func ringGeometryMatchesDesktopMdAndLgSizes() {
        #expect(ProviderLogo.ringLogoSize(for: 24) == 11)
        #expect(ProviderLogo.ringStrokeWidth(for: 24) == 2.5)
        #expect(ProviderLogo.ringLogoSize(for: 32) == 15)
        #expect(ProviderLogo.ringStrokeWidth(for: 32) == 3.0)
        #expect(ProviderLogo.ringLogoSize(for: 22) == 10)
        #expect(ProviderLogo.ringStrokeWidth(for: 22) > 2.0)
    }

    @Test func zcodeProviderLabelsProgramAndQualifiedModelDisplayMatchDesktop() throws {
        #expect(Providers.displayLabel(for: "zcode") == "ZCode")
        #expect(Providers.programName(for: "zcode") == "zcode")
        let provider = try Wire.decoder().decode(
            Providers.Provider.self,
            from: Data(#"{"id":"zcode","label":"ZCode","available":true}"#.utf8)
        )
        #expect(provider.displayName(for: "builtin:zai-coding-plan\\GLM-5.3") == "GLM-5.3")
        #expect(provider.displayName(for: "builtin:zai-coding-plan\\") == "builtin:zai-coding-plan\\")
    }

    @Test func compositeModelLabelsProduceDistinctLegibleNamesAndSubProviders() throws {
        let json = """
        {
          "id": "opencode",
          "label": "OpenCode",
          "available": true,
          "models": [
            "amazon-bedrock/us.anthropic.claude-fable-5-sonnet-20250514-v1:0",
            "amazon-bedrock/us.anthropic.claude-fable-5-opus-20250601-v1:0",
            "amazon-bedrock/us.anthropic.claude-fable-5-haiku-20250615-v1:0",
            "openrouter/anthropic/claude-sonnet-4.6",
            "google/gemini-2.5-pro"
          ],
          "model_names": {
            "amazon-bedrock/us.anthropic.claude-fable-5-sonnet-20250514-v1:0": "Amazon Bedrock / Claude Fable 5 Sonnet (20250514)",
            "amazon-bedrock/us.anthropic.claude-fable-5-opus-20250601-v1:0": "Amazon Bedrock / Claude Fable 5 Opus (20250601) (High)",
            "amazon-bedrock/us.anthropic.claude-fable-5-haiku-20250615-v1:0": "Amazon Bedrock / Claude Fable 5 Haiku (20250615)",
            "openrouter/anthropic/claude-sonnet-4.6": "OpenRouter / Anthropic / Claude Sonnet 4.6",
            "google/gemini-2.5-pro": "Gemini 2.5 Pro (03/25)"
          }
        }
        """
        let provider = try Wire.decoder().decode(Providers.Provider.self, from: Data(json.utf8))

        let sonnet = provider.modelDisplay(
            for: "amazon-bedrock/us.anthropic.claude-fable-5-sonnet-20250514-v1:0")
        #expect(sonnet.name == "Claude Fable 5 Sonnet (20250514)")
        #expect(sonnet.subProvider == "Amazon Bedrock")
        #expect(sonnet.full == "Amazon Bedrock / Claude Fable 5 Sonnet (20250514)")
        #expect(sonnet.inlineWithSubProvider == "Claude Fable 5 Sonnet (20250514) · Amazon Bedrock")

        let opus = provider.modelDisplay(
            for: "amazon-bedrock/us.anthropic.claude-fable-5-opus-20250601-v1:0")
        #expect(opus.name == "Claude Fable 5 Opus (20250601)")
        #expect(opus.subProvider == "Amazon Bedrock")

        let haiku = provider.modelDisplay(
            for: "amazon-bedrock/us.anthropic.claude-fable-5-haiku-20250615-v1:0")
        #expect(haiku.name == "Claude Fable 5 Haiku (20250615)")
        #expect(haiku.subProvider == "Amazon Bedrock")

        #expect(Set([sonnet.name, opus.name, haiku.name]).count == 3)

        let nested = provider.modelDisplay(for: "openrouter/anthropic/claude-sonnet-4.6")
        #expect(nested.name == "Claude Sonnet 4.6")
        #expect(nested.subProvider == "OpenRouter / Anthropic")

        let dated = provider.modelDisplay(for: "google/gemini-2.5-pro")
        #expect(dated.name == "Gemini 2.5 Pro (03/25)")
        #expect(dated.subProvider == nil)

        let fallback = Providers.modelDisplay(for: "amazon-bedrock/claude-fable-5-sonnet")
        #expect(fallback.name == "Claude Fable 5 Sonnet")
        #expect(fallback.subProvider == "Amazon Bedrock")
        #expect(fallback.full == "Amazon Bedrock / Claude Fable 5 Sonnet")

        // Edge cases: effort-only label, empty trimmed override, trailing slash
        let edgeJson = """
        {
          "id": "opencode",
          "label": "OpenCode",
          "available": true,
          "model_names": {
            "claude-fable-5-high": "   ",
            "claude-fable-5": "Amazon Bedrock / Claude Fable 5",
            "amazon-bedrock/effort-only": "(High)"
          }
        }
        """
        let edgeProvider = try Wire.decoder().decode(
            Providers.Provider.self, from: Data(edgeJson.utf8))
        let fromBase = edgeProvider.modelDisplay(for: "claude-fable-5-high")
        #expect(fromBase.name == "Claude Fable 5")
        #expect(fromBase.subProvider == "Amazon Bedrock")

        let effortOnly = edgeProvider.modelDisplay(for: "amazon-bedrock/effort-only")
        #expect(effortOnly.name == "Effort Only")
        #expect(effortOnly.subProvider == "Amazon Bedrock")

        let trailingSlash = Providers.modelDisplay(for: "amazon-bedrock/claude-fable-5/")
        #expect(trailingSlash.name == "Claude Fable 5")
        #expect(trailingSlash.subProvider == "Amazon Bedrock")
    }
}
