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

    @Test func splitEffortSuffixAndDisplayStripBracketedAndExtendedLevels() throws {
        let bracketed = Providers.splitEffortSuffix("gpt-6-luna[medium]")
        #expect(bracketed?.base == "gpt-6-luna")
        #expect(bracketed?.level == "medium")

        let paddedBracket = Providers.splitEffortSuffix("gpt-6-luna[ HIGH ]")
        #expect(paddedBracket?.base == "gpt-6-luna")
        #expect(paddedBracket?.level == "high")

        let dashed = Providers.splitEffortSuffix("claude-sonnet-4.6-high")
        #expect(dashed?.base == "claude-sonnet-4.6")
        #expect(dashed?.level == "high")

        let ultra = Providers.splitEffortSuffix("model-ultra")
        #expect(ultra?.base == "model")
        #expect(ultra?.level == "ultra")

        let persistent = Providers.splitEffortSuffix("model-persistent")
        #expect(persistent?.base == "model")
        #expect(persistent?.level == "persistent")

        #expect(Providers.splitEffortSuffix("model-none") == nil)
        #expect(Providers.splitEffortSuffix("gpt-6-luna[20250601]") == nil)
        #expect(Providers.splitEffortSuffix("[medium]") == nil)
        #expect(Providers.splitEffortSuffix("-high") == nil)

        let displayFromId = Providers.modelDisplay(for: "openai/gpt-6-luna[medium]")
        #expect(displayFromId.name == "GPT-6 Luna")
        #expect(displayFromId.subProvider == "OpenAI")

        let labelJSON = ##"""
            {
              "id": "openai",
              "label": "OpenAI",
              "available": true,
              "model_names": {
                "gpt-6-luna": "GPT-6 Luna [medium]",
                "gpt-6-dated": "GPT-6 Dated [20250601]"
              }
            }
            """##
        let provider = try Wire.decoder().decode(
            Providers.Provider.self, from: Data(labelJSON.utf8))
        #expect(provider.displayName(for: "gpt-6-luna[medium]") == "GPT-6 Luna")
        #expect(provider.displayName(for: "gpt-6-dated") == "GPT-6 Dated [20250601]")
    }

    @Test func modelCatalogIndexDisambiguatesDuplicatesDeduplicatesIdsAndFiltersFast() throws {
        let json = """
        {
          "id": "opencode",
          "label": "OpenCode",
          "available": true,
          "models": [
            "amazon-bedrock/us.anthropic.claude-fable-5-v1:0",
            "amazon-bedrock/eu.anthropic.claude-fable-5-v1:0",
            "us/claude-fable-5",
            "eu/claude-fable-5",
            "us/claude-fable-5"
          ],
          "model_names": {
            "amazon-bedrock/us.anthropic.claude-fable-5-v1:0": "Amazon Bedrock / Claude Fable 5",
            "amazon-bedrock/eu.anthropic.claude-fable-5-v1:0": "Amazon Bedrock / Claude Fable 5",
            "us/claude-fable-5": "Amazon Bedrock / Claude Fable 5 Regional",
            "eu/claude-fable-5": "Amazon Bedrock / Claude Fable 5 Regional"
          }
        }
        """
        let provider = try Wire.decoder().decode(Providers.Provider.self, from: Data(json.utf8))
        let index = Providers.ModelCatalogIndex.build(for: provider)

        #expect(index.entries.count == 4)
        #expect(index.entries[0].caption == "Amazon Bedrock · us.anthropic.claude-fable-5-v1:0")
        #expect(index.entries[1].caption == "Amazon Bedrock · eu.anthropic.claude-fable-5-v1:0")
        #expect(index.entries[2].caption == "Amazon Bedrock · us/claude-fable-5")
        #expect(index.entries[3].caption == "Amazon Bedrock · eu/claude-fable-5")
        #expect(index.filter(query: "   ").count == 4)
        #expect(index.filter(query: "bedrock eu/claude").map(\.id) == ["eu/claude-fable-5"])
        #expect(index.filter(query: "nonexistent-model").isEmpty)

        // Verify Providers.State.deduplicated prefers canonical "opencode" over legacy "fireworks"
        let stateJson = """
        {
          "providers": [
            {"id": "fireworks", "label": "Fireworks", "available": true},
            {"id": "opencode", "label": "OpenCode", "available": true},
            {"id": "anthropic", "label": "Anthropic", "available": true}
          ]
        }
        """
        let state = try Wire.decoder().decode(Providers.State.self, from: Data(stateJson.utf8))
        #expect(state.deduplicated.map(\.id) == ["opencode", "anthropic"])
    }

    @Test func modelCatalogIndex320ModelBuildAndFilterPerformance() throws {
        let subs = [
            ("amazon-bedrock", "Amazon Bedrock"),
            ("openrouter/anthropic", "OpenRouter / Anthropic"),
            ("openrouter/google", "OpenRouter / Google"),
            ("openrouter/openai", "OpenRouter / OpenAI"),
            ("fireworks-ai", "Fireworks AI"),
            ("deepseek", "DeepSeek"),
            ("together-ai", "Together AI"),
            ("groq", "Groq"),
        ]
        let fams = [
            ("claude-fable-5-sonnet", "Claude Fable 5 Sonnet"),
            ("claude-fable-5-opus", "Claude Fable 5 Opus"),
            ("claude-fable-5-haiku", "Claude Fable 5 Haiku"),
            ("gemini-2.5-pro", "Gemini 2.5 Pro"),
            ("gemini-2.5-flash", "Gemini 2.5 Flash"),
            ("gpt-5-codex", "GPT-5 Codex"),
            ("deepseek-r1-0528", "DeepSeek R1 0528"),
            ("qwen3-coder-480b", "Qwen3 Coder 480B"),
            ("kimi-k2-thinking", "Kimi K2 Thinking"),
            ("llama-4-maverick", "Llama 4 Maverick"),
        ]
        var models: [String] = []
        var names: [String: String] = [:]
        models.reserveCapacity(320)
        names.reserveCapacity(320)
        for i in 0..<320 {
            let (subId, subLabel) = subs[i % subs.count]
            let (famId, famLabel) = fams[(i / subs.count) % fams.count]
            let rev = i / (subs.count * fams.count)
            let id = "\(subId)/us.\(famId)-20260\((i % 9) + 1)-v\(rev):0"
            let label =
                rev.isMultiple(of: 2)
                ? "\(subLabel) / \(famLabel) (20260\((i % 9) + 1))"
                : "\(subLabel) / \(famLabel)"
            models.append(id)
            names[id] = label
        }
        let payload: [String: Any] = [
            "id": "opencode",
            "label": "OpenCode",
            "available": true,
            "models": models,
            "model_names": names,
            "efforts": ["low", "medium", "high", "xhigh"],
        ]
        let data = try JSONSerialization.data(withJSONObject: payload)
        let provider = try Wire.decoder().decode(Providers.Provider.self, from: data)

        let clock = ContinuousClock()
        let queries = ["b", "be", "bed", "bedr", "bedro", "bedroc", "bedrock", "bedrock ", "bedrock o", "bedrock op", "bedrock opu", "bedrock opus"]

        // Simulate previous uncached 2x-per-render path across 12 keystrokes.
        var uncachedCount = 0
        let uncached12Duration = clock.measure {
            for q in queries {
                for _ in 0..<2 {
                    let rebuilt = Providers.ModelCatalogIndex.build(for: provider)
                    uncachedCount = rebuilt.filter(query: q).count
                }
            }
        }

        // Optimized path: build once on open, then filter cached index across 12 keystrokes.
        var index = Providers.ModelCatalogIndex()
        let buildDuration = clock.measure {
            index = Providers.ModelCatalogIndex.build(for: provider)
        }
        var cachedCount = 0
        let cached12Duration = clock.measure {
            for q in queries {
                cachedCount = index.filter(query: q).count
            }
        }
        #expect(index.entries.count == 320)
        #expect(uncachedCount == cachedCount)
        #expect(cachedCount > 0)
        #expect(buildDuration < .seconds(1))
        #expect(cached12Duration < .seconds(1))
        print(
            "IOS_PICKER_BENCH build_320=\(buildDuration) uncached_12keystrokes_2x=\(uncached12Duration) cached_12keystrokes=\(cached12Duration)"
        )
    }
}
