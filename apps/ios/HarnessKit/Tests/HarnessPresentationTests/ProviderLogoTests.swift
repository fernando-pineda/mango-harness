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
}
