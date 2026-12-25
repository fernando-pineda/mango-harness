import Foundation
import HarnessProtocol

/// Canonical mapping from a provider identifier to its vector logo asset and brand colors.
/// Kept in parity with `apps/desktop/src/ui/usage.rs` and `apps/desktop/src/theme.rs`.
public enum ProviderLogo: String, CaseIterable, Equatable, Hashable, Sendable {
    case anthropic
    case google
    case openai
    case opencode
    case zcode
    case generic

    public init(providerId: String) {
        switch Providers.canonicalId(providerId) {
        case "anthropic": self = .anthropic
        case "google": self = .google
        case "openai": self = .openai
        case "opencode": self = .opencode
        case "zcode": self = .zcode
        default: self = .generic
        }
    }

    public var assetName: String {
        switch self {
        case .anthropic: "provider-anthropic"
        case .google: "provider-google"
        case .openai: "provider-openai"
        case .opencode: "provider-opencode"
        case .zcode: "provider-zcode"
        case .generic: "provider-generic"
        }
    }

    /// Google uses its multicolor four-segment mark; all other marks render as tinted templates.
    public var isMulticolor: Bool {
        self == .google
    }

    /// Brand hex in dark appearance (matches `apps/desktop/src/theme.rs`).
    public var darkHex: UInt32 {
        switch self {
        case .anthropic: 0xd97757
        case .google: 0x4285f4
        case .openai: 0x10a37f
        case .opencode: 0xe5e5e5
        case .zcode: 0x6366f1
        case .generic: 0x83838d
        }
    }

    /// Brand hex in light appearance (matches `apps/desktop/src/theme.rs`).
    public var lightHex: UInt32 {
        switch self {
        case .anthropic: 0xd97757
        case .google: 0x4285f4
        case .openai: 0x10a37f
        case .opencode: 0x211e1e
        case .zcode: 0x4f46e5
        case .generic: 0x71717a
        }
    }

    /// Computes inner logo side length inside a `UsageRing` of `diameter`, matching desktop
    /// `RingSize::Md` (24 -> 11) and `RingSize::Lg` (32 -> 15).
    public static func ringLogoSize(for diameter: Double) -> Double {
        if abs(diameter - 24) < 0.01 { return 11 }
        if abs(diameter - 32) < 0.01 { return 15 }
        return max((diameter * (11.0 / 24.0)).rounded(.toNearestOrAwayFromZero), 8)
    }

    /// Computes stroke width of a `UsageRing` of `diameter`, matching desktop
    /// `RingSize::Md` (24 -> 2.5) and `RingSize::Lg` (32 -> 3.0).
    public static func ringStrokeWidth(for diameter: Double) -> Double {
        if abs(diameter - 24) < 0.01 { return 2.5 }
        if abs(diameter - 32) < 0.01 { return 3.0 }
        return max(diameter * (2.5 / 24.0), 1.8)
    }
}
