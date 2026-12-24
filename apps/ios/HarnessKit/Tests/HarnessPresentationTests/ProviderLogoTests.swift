import HarnessPresentation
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
}
