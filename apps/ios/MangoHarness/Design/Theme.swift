import SwiftUI
import UIKit

enum Theme {
    static let canvas = color(0x1c1c1c, 0xffffff)
    static let panel = color(0x181818, 0xf6f6f7)
    static let line = color(0x2a2a2a, 0xe5e5e5)
    static let lineSoft = color(0xffffff, 0x171717, 0.065, 0.07)
    static let lineStrong = color(0x303030, 0xdadade)
    static let composer = color(0x232323, 0xf4f4f5)
    static let composerBorder = color(0x323232, 0xe2e2e4)
    static let focusRing = color(0xffffff, 0x171717, 0.035, 0.035)
    static let text = color(0xe4e4e4, 0x171717)
    static let text2 = color(0xb2b2b2, 0x3f3f46)
    static let text3 = color(0x9c9c9c, 0x5d5d64)
    static let muted = color(0x888888, 0x6e6e73)
    static let bubble = color(0x262626, 0xf0f0f2)
    static let green = color(0x5aa776, 0x3f8f5f)
    static let greenRing = color(0x22c55e, 0x16a34a)
    static let orangeSpinner = color(0xf97316, 0xea580c)
    static let blue = color(0x4a90e2, 0x3578c9)
    static let amber = color(0xd4a054, 0xb17d2c)
    static let red = color(0xd96b6b, 0xc55252)
    static let browserBg = color(0x4a90e2, 0x3578c9, 0.14, 0.10)
    static let browserInk = color(0x8dc0ff, 0x2563eb)
    static let greenButton = color(0x5aa776, 0x347c52)
    static let greenButtonText = color(0x0d1b13, 0xffffff)
    static let blueButton = color(0x4a90e2, 0x3578c9)
    static let hover = color(0xffffff, 0x171717, 0.045, 0.042)
    static let selected = color(0x222222, 0xebebee)
    static let search = color(0xffffff, 0xeeeef0, 0.038)
    static let chip = color(0xffffff, 0x171717, 0.055, 0.055)
    static let chipText = color(0x9b9b9b, 0x63636a)
    static let menu = color(0x202020, 0xffffff)
    static let menuBorder = color(0x303030, 0xe1e1e4)
    static let drawer = color(0x1e1e1e, 0xfcfcfd)
    static let drawerCode = color(0x191919, 0xf5f5f6)
    static let segment = color(0x333333, 0xffffff)
    static let stage = color(0x111111, 0xe9e9ec)
    static let emptyPaper = color(0x2a2a2a, 0xe8e8eb)
    static let emptyEdge = color(0x363636, 0xd5d5da)
    static let emptyInk = color(0x747474, 0x8c8c93)
    static let diffAdd = color(0x5aa776, 0x3f8f5f, 0.12, 0.1)
    static let diffDelete = color(0xd96b6b, 0xc55252, 0.11, 0.085)
    static let scrim = color(0x080808, 0x171717, 0.58, 0.26)
    static let shadow = color(0x000000, 0x141419, 0.5, 0.14)

    static func provider(_ id: String) -> Color {
        switch id {
        case "anthropic": color(0xd7a074, 0xbd834d)
        case "google": color(0x6ea8ea, 0x3f7fca)
        case "openai": color(0x6fbe9d, 0x3f8f6c)
        case "opencode", "fireworks": color(0xd98b8b, 0xc06565)
        default: muted
        }
    }

    nonisolated private static func color(
        _ dark: UInt32, _ light: UInt32, _ darkAlpha: Double = 1, _ lightAlpha: Double = 1
    ) -> Color {
        Color(
            UIColor { traits in
                traits.userInterfaceStyle == .dark
                    ? UIColor(hex: dark, alpha: darkAlpha) : UIColor(hex: light, alpha: lightAlpha)
            })
    }
}

extension Font {
    enum Geist: String {
        case regular = "Geist-Regular"
        case medium = "Geist-Medium"
        case semibold = "Geist-SemiBold"
        case bold = "Geist-Bold"
    }

    enum GeistMono: String {
        case regular = "GeistMono-Regular"
        case semibold = "GeistMono-SemiBold"
    }

    static func geist(_ size: CGFloat, _ weight: Geist = .regular) -> Font {
        .custom(weight.rawValue, size: size, relativeTo: .body)
    }

    static func oblique(_ size: CGFloat, _ weight: Geist, _ typeSize: DynamicTypeSize) -> Font {
        let slant = CGAffineTransform(a: 1, b: 0, c: 0.2, d: 1, tx: 0, ty: 0)
        let descriptor = UIFontDescriptor(name: weight.rawValue, size: size).withMatrix(slant)
        let font = UIFont(descriptor: descriptor, size: size)
        let traits = UITraitCollection(preferredContentSizeCategory: .init(typeSize))
        return Font(
            UIFontMetrics(forTextStyle: .body).scaledFont(for: font, compatibleWith: traits))
    }

    static func geist(fixed size: CGFloat, _ weight: Geist) -> Font {
        .custom(weight.rawValue, fixedSize: size)
    }

    static func mono(_ size: CGFloat, _ weight: GeistMono = .regular) -> Font {
        .custom(weight.rawValue, size: size, relativeTo: .body)
    }
}

extension View {
    func type(_ size: CGFloat, _ weight: Font.Geist = .regular) -> some View {
        font(.geist(size, weight))
    }

    func mono(_ size: CGFloat, _ weight: Font.GeistMono = .regular) -> some View {
        font(.mono(size, weight))
    }
}
