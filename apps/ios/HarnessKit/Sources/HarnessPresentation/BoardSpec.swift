import Foundation

/// Pure-Swift specification of Mango Harness's BoardUI port (tokens, typography scale, shadows,
/// motion curves, and component metrics), ported directly from `apps/desktop/src/theme/board.rs`
/// and `apps/desktop/src/ui/`.
public struct BoardRGBA: Equatable, Hashable, Sendable {
    public let red: Double
    public let green: Double
    public let blue: Double
    public let alpha: Double

    public init(red: Double, green: Double, blue: Double, alpha: Double = 1.0) {
        self.red = min(max(red, 0.0), 1.0)
        self.green = min(max(green, 0.0), 1.0)
        self.blue = min(max(blue, 0.0), 1.0)
        self.alpha = min(max(alpha, 0.0), 1.0)
    }

    public init(hex: UInt32, alpha: Double = 1.0) {
        self.init(
            red: Double((hex >> 16) & 0xff) / 255.0,
            green: Double((hex >> 8) & 0xff) / 255.0,
            blue: Double(hex & 0xff) / 255.0,
            alpha: alpha
        )
    }

    public func withAlpha(_ alpha: Double) -> BoardRGBA {
        BoardRGBA(red: red, green: green, blue: blue, alpha: alpha)
    }

    /// Packed 0xRRGGBBAA representation for deterministic verification against Rune tests.
    public var rgbaHex: UInt32 {
        let r = UInt32((red * 255.0).rounded()) & 0xff
        let g = UInt32((green * 255.0).rounded()) & 0xff
        let b = UInt32((blue * 255.0).rounded()) & 0xff
        let a = UInt32((alpha * 255.0).rounded()) & 0xff
        return (r << 24) | (g << 16) | (b << 8) | a
    }
}

public struct BoardColorPair: Equatable, Hashable, Sendable {
    public let light: BoardRGBA
    public let dark: BoardRGBA

    public init(light: BoardRGBA, dark: BoardRGBA) {
        self.light = light
        self.dark = dark
    }

    public func resolved(dark isDark: Bool) -> BoardRGBA {
        isDark ? dark : light
    }
}

public struct BoardGradientSpec: Equatable, Hashable, Sendable {
    public let top: BoardRGBA
    public let bottom: BoardRGBA

    public init(top: BoardRGBA, bottom: BoardRGBA) {
        self.top = top
        self.bottom = bottom
    }
}

public struct BoardButtonGradientSpec: Equatable, Hashable, Sendable {
    public let rest: BoardGradientSpec
    public let hover: BoardGradientSpec
    public let active: BoardGradientSpec
    public let disabled: BoardGradientSpec
}

public struct BoardShadowLayer: Equatable, Hashable, Sendable {
    public let x: Double
    public let y: Double
    public let blur: Double
    public let spread: Double
    public let color: BoardRGBA
    public let inset: Bool

    public init(
        x: Double = 0,
        y: Double = 0,
        blur: Double = 0,
        spread: Double = 0,
        color: BoardRGBA,
        inset: Bool = false
    ) {
        self.x = x
        self.y = y
        self.blur = blur
        self.spread = spread
        self.color = color
        self.inset = inset
    }
}

public enum BoardShade: Equatable, Sendable {
    case oklch(Double, Double, Double)
    case srgb(UInt32)

    public var rgba: BoardRGBA {
        switch self {
        case .srgb(let hex):
            return BoardRGBA(hex: hex)
        case .oklch(let l, let c, let h):
            let (r, g, b) = Self.oklchToUnclampedSRGB(l: l, c: c, h: h)
            return BoardRGBA(red: r, green: g, blue: b)
        }
    }

    public func withAlpha(_ alpha: Double) -> BoardRGBA {
        rgba.withAlpha(alpha)
    }

    static func linearToSRGB(_ c: Double) -> Double {
        let sign = c < 0 ? -1.0 : 1.0
        let absC = abs(c)
        let encoded =
            absC <= 0.0031308 ? 12.92 * absC : 1.055 * pow(absC, 1.0 / 2.4) - 0.055
        return sign * encoded
    }

    static func srgbToLinear(_ c: Double) -> Double {
        let sign = c < 0 ? -1.0 : 1.0
        let absC = abs(c)
        let decoded =
            absC <= 0.04045 ? absC / 12.92 : pow((absC + 0.055) / 1.055, 2.4)
        return sign * decoded
    }

    static func oklabToUnclampedSRGB(l: Double, a: Double, b: Double) -> (Double, Double, Double) {
        let lPrime = l + 0.3963377774 * a + 0.2158037573 * b
        let mPrime = l - 0.1055613458 * a - 0.0638541728 * b
        let sPrime = l - 0.0894841775 * a - 1.2914855480 * b

        let l3 = lPrime * lPrime * lPrime
        let m3 = mPrime * mPrime * mPrime
        let s3 = sPrime * sPrime * sPrime

        let rLin = +4.0767416621 * l3 - 3.3077115913 * m3 + 0.2309699292 * s3
        let gLin = -1.2684380046 * l3 + 2.6097574011 * m3 - 0.3413193965 * s3
        let bLin = -0.0041960863 * l3 - 0.7034186147 * m3 + 1.7076147010 * s3

        return (linearToSRGB(rLin), linearToSRGB(gLin), linearToSRGB(bLin))
    }

    static func oklchToUnclampedSRGB(l: Double, c: Double, h: Double) -> (Double, Double, Double) {
        let rad = h * .pi / 180.0
        return oklabToUnclampedSRGB(l: l, a: c * cos(rad), b: c * sin(rad))
    }

    func unclampedSRGB() -> (Double, Double, Double) {
        switch self {
        case .srgb(let hex):
            return (
                Double((hex >> 16) & 0xff) / 255.0,
                Double((hex >> 8) & 0xff) / 255.0,
                Double(hex & 0xff) / 255.0
            )
        case .oklch(let l, let c, let h):
            return Self.oklchToUnclampedSRGB(l: l, c: c, h: h)
        }
    }

    func toOklab() -> (Double, Double, Double) {
        switch self {
        case .oklch(let l, let c, let h):
            let rad = h * .pi / 180.0
            return (l, c * cos(rad), c * sin(rad))
        case .srgb(let hex):
            let r = Self.srgbToLinear(Double((hex >> 16) & 0xff) / 255.0)
            let g = Self.srgbToLinear(Double((hex >> 8) & 0xff) / 255.0)
            let b = Self.srgbToLinear(Double(hex & 0xff) / 255.0)
            let l = cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b)
            let m = cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b)
            let s = cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b)
            return (
                0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
                1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
                0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s
            )
        }
    }

    public static func mixSRGB(_ first: BoardShade, share: Double, _ second: BoardShade)
        -> BoardRGBA
    {
        let a = first.unclampedSRGB()
        let b = second.unclampedSRGB()
        let inv = 1.0 - share
        return BoardRGBA(
            red: a.0 * share + b.0 * inv,
            green: a.1 * share + b.1 * inv,
            blue: a.2 * share + b.2 * inv
        )
    }

    public static func mixOklab(_ first: BoardShade, share: Double, _ second: BoardShade)
        -> BoardRGBA
    {
        let a = first.toOklab()
        let b = second.toOklab()
        let inv = 1.0 - share
        let rgb = oklabToUnclampedSRGB(
            l: a.0 * share + b.0 * inv,
            a: a.1 * share + b.1 * inv,
            b: a.2 * share + b.2 * inv
        )
        return BoardRGBA(red: rgb.0, green: rgb.1, blue: rgb.2)
    }
}

public enum BoardPalette {
    public static let blue50 = BoardShade.oklch(0.97, 0.014, 254.604)
    public static let blue100 = BoardShade.oklch(0.932, 0.032, 255.585)
    public static let blue200 = BoardShade.oklch(0.882, 0.059, 254.128)
    public static let blue300 = BoardShade.oklch(0.809, 0.105, 251.813)
    public static let blue400 = BoardShade.srgb(0x3392ff)
    public static let blue500 = BoardShade.oklch(0.623, 0.214, 259.815)
    public static let blue600 = BoardShade.oklch(0.546, 0.245, 262.881)
    public static let blue700 = BoardShade.oklch(0.488, 0.243, 264.376)
    public static let blue800 = BoardShade.oklch(0.424, 0.199, 265.638)
    public static let blue900 = BoardShade.oklch(0.379, 0.146, 265.522)
    public static let blue950 = BoardShade.oklch(0.282, 0.091, 267.935)

    public static let green500 = BoardShade.oklch(0.723, 0.219, 149.579)

    public static let lime100 = BoardShade.oklch(0.967, 0.067, 122.328)
    public static let lime200 = BoardShade.oklch(0.938, 0.127, 124.321)
    public static let lime300 = BoardShade.oklch(0.897, 0.196, 126.665)
    public static let lime500 = BoardShade.oklch(0.768, 0.233, 130.85)
    public static let lime600 = BoardShade.oklch(0.648, 0.2, 131.684)
    public static let lime800 = BoardShade.oklch(0.453, 0.124, 130.933)
    public static let lime950 = BoardShade.oklch(0.274, 0.072, 132.109)

    public static let neutral50 = BoardShade.oklch(0.985, 0.0, 0.0)
    public static let neutral100 = BoardShade.srgb(0xf7f7f7)
    public static let neutral200 = BoardShade.srgb(0xebebeb)
    public static let neutral300 = BoardShade.oklch(0.87, 0.0, 0.0)
    public static let neutral400 = BoardShade.oklch(0.708, 0.0, 0.0)
    public static let neutral500 = BoardShade.oklch(0.556, 0.0, 0.0)
    public static let neutral600 = BoardShade.oklch(0.439, 0.0, 0.0)
    public static let neutral700 = BoardShade.oklch(0.371, 0.0, 0.0)
    public static let neutral800 = BoardShade.oklch(0.269, 0.0, 0.0)
    public static let neutral900 = BoardShade.oklch(0.205, 0.0, 0.0)
    public static let neutral925 = BoardShade.srgb(0x121212)
    public static let neutral950 = BoardShade.oklch(0.145, 0.0, 0.0)

    public static let red100 = BoardShade.oklch(0.936, 0.032, 17.717)
    public static let red200 = BoardShade.oklch(0.885, 0.062, 18.334)
    public static let red300 = BoardShade.oklch(0.808, 0.114, 19.571)
    public static let red400 = BoardShade.oklch(0.704, 0.191, 22.216)
    public static let red500 = BoardShade.oklch(0.637, 0.237, 25.331)
    public static let red600 = BoardShade.oklch(0.577, 0.245, 27.325)
    public static let red700 = BoardShade.oklch(0.505, 0.213, 27.518)
    public static let red900 = BoardShade.oklch(0.396, 0.141, 25.723)
    public static let red950 = BoardShade.oklch(0.258, 0.092, 26.042)

    public static let rose100 = BoardShade.oklch(0.941, 0.03, 12.58)
    public static let rose200 = BoardShade.oklch(0.892, 0.058, 10.001)
    public static let rose300 = BoardShade.oklch(0.81, 0.117, 11.638)
    public static let rose500 = BoardShade.oklch(0.645, 0.246, 16.439)
    public static let rose600 = BoardShade.oklch(0.586, 0.253, 17.585)
    public static let rose800 = BoardShade.oklch(0.455, 0.188, 13.697)
    public static let rose950 = BoardShade.oklch(0.271, 0.105, 12.094)

    public static let yellow200 = BoardShade.oklch(0.945, 0.129, 101.54)
    public static let yellow500 = BoardShade.oklch(0.795, 0.184, 86.047)
    public static let yellow800 = BoardShade.oklch(0.476, 0.114, 61.907)
    public static let yellow950 = BoardShade.oklch(0.286, 0.066, 53.813)
    public static let zinc800 = BoardShade.srgb(0x27272a)

    public static let white = BoardRGBA(hex: 0xffffff)
    public static let black = BoardRGBA(hex: 0x000000)
}

public struct BoardTokens: Equatable, Sendable {
    public static let light = BoardTokens(dark: false)
    public static let dark = BoardTokens(dark: true)

    public static func resolved(dark: Bool) -> BoardTokens {
        dark ? .dark : .light
    }

    public let accent50: BoardRGBA
    public let accent100: BoardRGBA
    public let accent200: BoardRGBA
    public let accent300: BoardRGBA
    public let accent400: BoardRGBA
    public let accent500: BoardRGBA
    public let accent600: BoardRGBA
    public let accent700: BoardRGBA
    public let accent800: BoardRGBA
    public let accent900: BoardRGBA
    public let accent950: BoardRGBA

    public let foregroundIconPrimary: BoardRGBA
    public let foregroundIconSecondary: BoardRGBA
    public let foregroundIconTertiary: BoardRGBA
    public let foregroundIconQuaternary: BoardRGBA
    public let foregroundIconError: BoardRGBA
    public let foregroundDisabledDanger: BoardRGBA
    public let inputDisabledForeground: BoardRGBA
    public let buttonPrimaryDisabledForeground: BoardRGBA

    public let textPrimary: BoardRGBA
    public let textSecondary: BoardRGBA
    public let textTertiary: BoardRGBA
    public let textDisabled: BoardRGBA
    public let textPlaceholder: BoardRGBA
    public let textErrorPrimary: BoardRGBA
    public let textDestructive: BoardRGBA
    public let inputDisabledText: BoardRGBA
    public let textWhite: BoardRGBA

    public let backgroundFull: BoardRGBA
    public let backgroundPrimaryDefault: BoardRGBA
    public let backgroundInnerDefault: BoardRGBA
    public let backgroundPrimaryHover: BoardRGBA
    public let backgroundPrimaryActive: BoardRGBA
    public let backgroundPrimaryDisabled: BoardRGBA
    public let inputDisabledBackground: BoardRGBA
    public let backgroundSecondaryDefault: BoardRGBA
    public let backgroundSecondaryHover: BoardRGBA
    public let backgroundTertiaryDefault: BoardRGBA
    public let backgroundTertiaryHover: BoardRGBA
    public let backgroundTertiaryError: BoardRGBA
    public let backgroundQuaternaryHover: BoardRGBA

    public let borderButtonDefault: BoardRGBA
    public let borderButtonHover: BoardRGBA
    public let borderButtonActive: BoardRGBA
    public let borderButtonWhite: BoardRGBA
    public let borderCheckboxDefault: BoardRGBA
    public let borderCheckboxHover: BoardRGBA
    public let separatorBorder: BoardRGBA
    public let separatorBorderStrong: BoardRGBA
    public let borderFocusRing: BoardRGBA

    public let controlIndicatorBackground: BoardRGBA
    public let controlIndicatorBackgroundSubtle: BoardRGBA
    public let switchOffChipStart: BoardRGBA
    public let switchOffChipEnd: BoardRGBA
    public let switchOnChipStart: BoardRGBA
    public let switchOnChipEnd: BoardRGBA

    public let segmentedControlBackground: BoardRGBA
    public let segmentedControlSelectedBackground: BoardRGBA

    public let aiChatComposerAddBackground: BoardRGBA
    public let aiChatComposerAddHoverBackground: BoardRGBA
    public let composerPanelTabBackground: BoardRGBA
    public let composerPanelAddBackground: BoardRGBA
    public let composerPanelAddHoverBackground: BoardRGBA
    public let composerPanelTileBorder: BoardRGBA
    public let composerPanelRailBackground: BoardRGBA

    public let buttonGhostBackground: BoardRGBA
    public let buttonGhostHover: BoardRGBA
    public let buttonGhostActive: BoardRGBA
    public let buttonGhostDisabled: BoardRGBA
    public let buttonGhostForeground: BoardRGBA
    public let buttonGhostDisabledForeground: BoardRGBA

    public let dropdownItemHoverBackground: BoardRGBA
    public let kbdBackground: BoardRGBA
    public let kbdForeground: BoardRGBA
    public let badgeNeutralBackground: BoardRGBA
    public let tabCountSelectedBackground: BoardRGBA
    public let pillTabBlueSelectedBackground: BoardRGBA
    public let pillTabBlueHoverBackground: BoardRGBA
    public let dateRangeBackground: BoardRGBA
    public let dateRangeEdgeBackground: BoardRGBA

    public let notificationInformationBackground: BoardRGBA
    public let notificationInformationForeground: BoardRGBA
    public let notificationSuccessBackground: BoardRGBA
    public let notificationSuccessForeground: BoardRGBA
    public let notificationErrorBackground: BoardRGBA
    public let notificationErrorForeground: BoardRGBA

    public let statusLimeBackground: BoardRGBA
    public let statusLimeText: BoardRGBA
    public let statusYellowBackground: BoardRGBA
    public let statusYellowText: BoardRGBA
    public let statusRoseBackground: BoardRGBA
    public let statusRoseText: BoardRGBA
    public let statusBlueBackground: BoardRGBA
    public let statusBlueText: BoardRGBA

    public let statusDotGreen: BoardRGBA
    public let statusDotYellow: BoardRGBA
    public let statusDotRed: BoardRGBA

    public let skeletonSheen: BoardRGBA
    public let textErrorPlaceholder: BoardRGBA
    public let chartTrack: BoardRGBA
    public let chartCursor: BoardRGBA
    public let chart6: BoardRGBA

    public let buttonPrimary: BoardButtonGradientSpec
    public let buttonDanger: BoardButtonGradientSpec

    public let shadow2xs: [BoardShadowLayer]
    public let shadowXs: [BoardShadowLayer]
    public let shadowCard: [BoardShadowLayer]
    public let shadowSidebar: [BoardShadowLayer]
    public let shadowDropdown: [BoardShadowLayer]
    public let shadowCheckboxSelected: [BoardShadowLayer]

    public init(dark: Bool) {
        func pick(_ light: BoardRGBA, _ dusk: BoardRGBA) -> BoardRGBA {
            dark ? dusk : light
        }
        func pick(_ light: BoardShade, _ dusk: BoardShade) -> BoardRGBA {
            (dark ? dusk : light).rgba
        }
        func grad(_ top: BoardShade, _ bottom: BoardShade) -> BoardGradientSpec {
            BoardGradientSpec(top: top.rgba, bottom: bottom.rgba)
        }
        let black: (Double, Double) -> BoardRGBA = { lightAlpha, darkAlpha in
            BoardPalette.black.withAlpha(dark ? darkAlpha : lightAlpha)
        }

        accent50 = BoardPalette.blue50.rgba
        accent100 = BoardPalette.blue100.rgba
        accent200 = BoardPalette.blue200.rgba
        accent300 = BoardPalette.blue300.rgba
        accent400 = BoardPalette.blue400.rgba
        accent500 = BoardPalette.blue500.rgba
        accent600 = BoardPalette.blue600.rgba
        accent700 = BoardPalette.blue700.rgba
        accent800 = BoardPalette.blue800.rgba
        accent900 = BoardPalette.blue900.rgba
        accent950 = BoardPalette.blue950.rgba

        foregroundIconPrimary = pick(BoardPalette.neutral950, BoardPalette.neutral50)
        foregroundIconSecondary = BoardPalette.neutral500.rgba
        foregroundIconTertiary = pick(BoardPalette.neutral400, BoardPalette.neutral600)
        foregroundIconQuaternary = pick(BoardPalette.neutral300, BoardPalette.neutral700)
        foregroundIconError = pick(BoardPalette.red600, BoardPalette.red400)
        foregroundDisabledDanger = pick(BoardPalette.red300, BoardPalette.red400)
        inputDisabledForeground = pick(BoardPalette.neutral300, BoardPalette.neutral600)
        buttonPrimaryDisabledForeground = pick(BoardPalette.neutral400, BoardPalette.neutral500)

        textPrimary = pick(BoardPalette.neutral950, BoardPalette.neutral50)
        textSecondary = BoardPalette.neutral500.rgba
        textTertiary = pick(BoardPalette.neutral400, BoardPalette.neutral600)
        textDisabled = pick(BoardPalette.neutral300, BoardPalette.neutral800)
        textPlaceholder = BoardPalette.neutral400.rgba
        textErrorPrimary = pick(BoardPalette.red500, BoardPalette.red400)
        textDestructive = pick(
            BoardShade.mixSRGB(BoardPalette.red700, share: 0.80, BoardPalette.neutral600),
            BoardShade.mixSRGB(BoardPalette.red500, share: 0.80, BoardPalette.neutral500)
        )
        inputDisabledText = pick(
            BoardPalette.neutral300.rgba,
            BoardPalette.neutral500.withAlpha(0.4)
        )
        textWhite = BoardPalette.white

        backgroundFull = pick(BoardPalette.white, BoardPalette.neutral925.rgba)
        backgroundPrimaryDefault = pick(BoardPalette.white, BoardPalette.neutral800.rgba)
        backgroundInnerDefault = pick(BoardPalette.white, BoardPalette.neutral800.withAlpha(0.6))
        backgroundPrimaryHover = pick(
            BoardPalette.neutral100.rgba,
            BoardPalette.neutral700.withAlpha(0.6)
        )
        backgroundPrimaryActive = pick(BoardPalette.neutral200, BoardPalette.neutral800)
        backgroundPrimaryDisabled = pick(BoardPalette.neutral100, BoardPalette.neutral800)
        inputDisabledBackground = pick(
            BoardPalette.neutral100.rgba,
            BoardPalette.neutral800.withAlpha(0.3)
        )
        backgroundSecondaryDefault = pick(BoardPalette.neutral100, BoardPalette.neutral900)
        backgroundSecondaryHover = pick(BoardPalette.neutral200, BoardPalette.neutral800)
        backgroundTertiaryDefault = pick(BoardPalette.neutral200, BoardPalette.neutral800)
        backgroundTertiaryHover = pick(BoardPalette.neutral300, BoardPalette.neutral700)
        backgroundTertiaryError = pick(
            BoardPalette.red100.rgba,
            BoardPalette.red950.withAlpha(0.6)
        )
        backgroundQuaternaryHover = pick(BoardPalette.neutral400, BoardPalette.neutral600)

        borderButtonDefault = pick(BoardPalette.neutral200, BoardPalette.neutral700)
        borderButtonHover = pick(BoardPalette.neutral300, BoardPalette.neutral500)
        borderButtonActive = pick(BoardPalette.neutral400, BoardPalette.neutral600)
        borderButtonWhite = pick(BoardPalette.white, BoardPalette.zinc800.rgba)
        borderCheckboxDefault = pick(BoardPalette.neutral300, BoardPalette.neutral700)
        borderCheckboxHover = pick(BoardPalette.neutral400, BoardPalette.neutral500)
        separatorBorder = pick(BoardPalette.neutral200, BoardPalette.neutral800)
        separatorBorderStrong = pick(
            BoardPalette.neutral200.rgba,
            BoardPalette.neutral700.withAlpha(0.6)
        )
        borderFocusRing = BoardPalette.blue500.rgba

        controlIndicatorBackground = BoardPalette.white
        controlIndicatorBackgroundSubtle = BoardPalette.neutral100.rgba
        switchOffChipStart = pick(BoardPalette.white, BoardPalette.neutral800.rgba)
        switchOffChipEnd = pick(BoardPalette.neutral100, BoardPalette.neutral800)
        switchOnChipStart = BoardShade.mixOklab(
            BoardPalette.blue500, share: 0.63, BoardPalette.blue600)
        switchOnChipEnd = BoardShade.mixOklab(
            BoardPalette.blue600, share: 0.16, BoardPalette.blue700)

        segmentedControlBackground = pick(BoardPalette.neutral100, BoardPalette.neutral925)
        segmentedControlSelectedBackground = pick(BoardPalette.white, BoardPalette.neutral800.rgba)

        aiChatComposerAddBackground = pick(BoardPalette.neutral100, BoardPalette.neutral700)
        aiChatComposerAddHoverBackground = pick(BoardPalette.neutral200, BoardPalette.neutral600)
        composerPanelTabBackground = pick(
            BoardPalette.neutral200.rgba,
            BoardPalette.neutral700.withAlpha(0.5)
        )
        composerPanelAddBackground = pick(BoardPalette.neutral200, BoardPalette.neutral700)
        composerPanelAddHoverBackground = pick(BoardPalette.neutral300, BoardPalette.neutral600)
        composerPanelTileBorder = pick(
            BoardPalette.neutral200.rgba,
            BoardPalette.white.withAlpha(0.14)
        )
        composerPanelRailBackground = pick(
            BoardPalette.neutral100.rgba,
            BoardPalette.neutral900.withAlpha(0.5)
        )

        buttonGhostBackground = pick(BoardPalette.blue100, BoardPalette.blue900)
        buttonGhostHover = pick(BoardPalette.blue200, BoardPalette.blue800)
        buttonGhostActive = pick(BoardPalette.blue300, BoardPalette.blue700)
        buttonGhostDisabled = pick(BoardPalette.blue50, BoardPalette.neutral800)
        buttonGhostForeground = pick(BoardPalette.blue700, BoardPalette.blue300)
        buttonGhostDisabledForeground = pick(BoardPalette.blue300, BoardPalette.neutral600)

        dropdownItemHoverBackground = pick(
            BoardPalette.neutral100.rgba,
            BoardPalette.neutral700.withAlpha(0.6)
        )
        kbdBackground = pick(BoardPalette.neutral300, BoardPalette.neutral700)
        kbdForeground = pick(BoardPalette.neutral500, BoardPalette.neutral400)
        badgeNeutralBackground = pick(BoardPalette.neutral200, BoardPalette.neutral800)
        tabCountSelectedBackground = pick(
            BoardPalette.blue100.rgba,
            BoardPalette.blue800.withAlpha(0.6)
        )
        pillTabBlueSelectedBackground = pick(
            BoardPalette.blue50.rgba,
            BoardPalette.blue950.withAlpha(0.6)
        )
        pillTabBlueHoverBackground = pick(BoardPalette.neutral100, BoardPalette.neutral800)
        dateRangeBackground = pick(BoardPalette.blue100, BoardPalette.blue950)
        dateRangeEdgeBackground = pick(BoardPalette.blue300, BoardPalette.blue800)

        notificationInformationBackground = pick(
            BoardPalette.blue100.rgba,
            BoardPalette.blue800.withAlpha(0.5)
        )
        notificationInformationForeground = pick(BoardPalette.blue600, BoardPalette.blue300)
        notificationSuccessBackground = pick(
            BoardPalette.lime100.rgba,
            BoardPalette.lime800.withAlpha(0.5)
        )
        notificationSuccessForeground = pick(BoardPalette.lime600, BoardPalette.lime300)
        notificationErrorBackground = pick(
            BoardPalette.rose100.rgba,
            BoardPalette.rose800.withAlpha(0.5)
        )
        notificationErrorForeground = pick(BoardPalette.rose600, BoardPalette.rose300)

        statusLimeBackground = pick(
            BoardPalette.lime200.rgba,
            BoardPalette.lime950.withAlpha(0.6)
        )
        statusLimeText = pick(BoardPalette.lime800, BoardPalette.lime500)
        statusYellowBackground = pick(
            BoardPalette.yellow200.rgba,
            BoardPalette.yellow950.withAlpha(0.6)
        )
        statusYellowText = pick(BoardPalette.yellow800, BoardPalette.yellow500)
        statusRoseBackground = pick(
            BoardPalette.rose200.rgba,
            BoardPalette.rose950.withAlpha(0.6)
        )
        statusRoseText = pick(BoardPalette.rose800, BoardPalette.rose500)
        statusBlueBackground = pick(
            BoardPalette.blue200.rgba,
            BoardPalette.blue950.withAlpha(0.6)
        )
        statusBlueText = pick(BoardPalette.blue800, BoardPalette.blue300)

        statusDotGreen = BoardPalette.green500.rgba
        statusDotYellow = BoardPalette.yellow500.rgba
        statusDotRed = BoardPalette.rose500.rgba

        skeletonSheen = pick(
            BoardPalette.white.withAlpha(0.75),
            BoardPalette.white.withAlpha(0.075)
        )
        textErrorPlaceholder = BoardPalette.red400.rgba
        chartTrack = pick(BoardPalette.neutral200, BoardPalette.neutral800)
        chartCursor = pick(BoardPalette.neutral300, BoardPalette.neutral700)
        chart6 = BoardPalette.blue400.rgba

        buttonPrimary = BoardButtonGradientSpec(
            rest: grad(BoardPalette.blue500, BoardPalette.blue600),
            hover: grad(BoardPalette.blue400, BoardPalette.blue500),
            active: grad(BoardPalette.blue600, BoardPalette.blue700),
            disabled: dark
                ? grad(BoardPalette.neutral700, BoardPalette.neutral800)
                : grad(BoardPalette.neutral200, BoardPalette.neutral300)
        )
        buttonDanger = BoardButtonGradientSpec(
            rest: grad(BoardPalette.red500, BoardPalette.red600),
            hover: grad(BoardPalette.red400, BoardPalette.red500),
            active: grad(BoardPalette.red600, BoardPalette.red700),
            disabled: dark
                ? grad(BoardPalette.red900, BoardPalette.red950)
                : grad(BoardPalette.red100, BoardPalette.red200)
        )

        shadow2xs = [BoardShadowLayer(y: 1.0, blur: 0.0, color: black(0.05, 0.16))]
        shadowXs = [BoardShadowLayer(y: 1.0, blur: 2.0, color: black(0.05, 0.18))]
        shadowCard = [BoardShadowLayer(y: 1.0, blur: 1.0, color: black(0.05, 0.14))]
        shadowSidebar = [
            BoardShadowLayer(y: 1.0, blur: 0.0, color: black(0.0196, 0.10)),
            BoardShadowLayer(y: 1.0, blur: 12.0, color: black(0.0588, 0.16)),
            BoardShadowLayer(y: 0.0, blur: 1.0, color: black(0.3216, 0.42)),
        ]
        shadowDropdown = [
            BoardShadowLayer(y: 1.0, blur: 1.0, color: black(0.04, 0.14)),
            BoardShadowLayer(y: 4.0, blur: 4.0, color: black(0.02, 0.1)),
        ]
        shadowCheckboxSelected = [
            BoardShadowLayer(y: 2.0, color: BoardPalette.white.withAlpha(0.25), inset: true),
            BoardShadowLayer(spread: 1.0, color: BoardPalette.blue500.rgba, inset: true),
        ]
    }
}

public enum BoardTypeWeight: String, Equatable, Hashable, Sendable {
    case regular
    case medium
    case semibold
}

/// BoardUI type scale ported from `apps/desktop/src/ui/text.rs`.
public enum BoardTypeStyle: String, CaseIterable, Equatable, Hashable, Sendable {
    case title1Medium
    case title2Medium
    case title3Medium
    case headlineMedium
    case bodyRegular
    case bodyMedium
    case body2Regular
    case body2Medium
    case caption1Regular
    case caption1Medium
    case caption1Semibold

    public var size: Double {
        switch self {
        case .title1Medium: 24
        case .title2Medium: 20
        case .title3Medium: 18
        case .headlineMedium: 16
        case .bodyRegular, .bodyMedium: 14
        case .body2Regular, .body2Medium: 13
        case .caption1Regular, .caption1Medium, .caption1Semibold: 12
        }
    }

    public var lineHeight: Double {
        switch self {
        case .title1Medium: 34
        case .title2Medium, .title3Medium: 26
        case .headlineMedium: 22
        case .bodyRegular, .bodyMedium: 20
        case .body2Regular, .body2Medium: 18
        case .caption1Regular, .caption1Medium, .caption1Semibold: 16
        }
    }

    public var tracking: Double {
        switch self {
        case .caption1Regular, .caption1Medium, .caption1Semibold: 0.15
        default: 0
        }
    }

    public var weight: BoardTypeWeight {
        switch self {
        case .bodyRegular, .body2Regular, .caption1Regular: .regular
        case .caption1Semibold: .semibold
        default: .medium
        }
    }
}

public enum BoardButtonKind: String, CaseIterable, Equatable, Sendable {
    case primary
    case secondary
    case ghost
    case danger
}

public enum BoardButtonSize: String, CaseIterable, Equatable, Sendable {
    case medium
    case small
    case xs

    public var height: Double {
        switch self {
        case .medium: 36
        case .small: 32
        case .xs: 24
        }
    }

    public var radius: Double {
        switch self {
        case .medium: 10
        case .small: 8
        case .xs: 4
        }
    }

    public var labelPadding: Double {
        switch self {
        case .medium: 4
        case .small, .xs: 2
        }
    }

    public var iconSize: Double {
        switch self {
        case .medium: 20
        case .small: 18
        case .xs: 14
        }
    }

    public var textStyle: BoardTypeStyle {
        switch self {
        case .medium, .small: .bodyMedium
        case .xs: .caption1Semibold
        }
    }
}

public enum BoardLinkKind: String, CaseIterable, Equatable, Sendable {
    case primary
    case secondary
}

public enum BoardCloseSize: String, CaseIterable, Equatable, Sendable {
    case xxs
    case xs
    case sm
    case md

    public var side: Double {
        switch self {
        case .xxs: 16
        case .xs: 20
        case .sm: 24
        case .md: 32
        }
    }

    public var glyphSize: Double {
        switch self {
        case .xxs: 6.8
        case .xs: 10.8
        case .sm: 12.6
        case .md: 16.2
        }
    }

    public var strokeWidth: Double {
        switch self {
        case .xxs: 1.6
        case .xs, .sm: 2.0
        case .md: 2.5
        }
    }
}

public enum BoardFieldSize: String, CaseIterable, Equatable, Sendable {
    case medium
    case small

    public var height: Double {
        switch self {
        case .medium: 36
        case .small: 32
        }
    }

    public var endPadding: Double {
        switch self {
        case .medium: 8
        case .small: 6
        }
    }
}

public enum BoardChipColor: String, CaseIterable, Equatable, Sendable {
    case neutral
    case lime
    case yellow
    case rose
    case blue
}

public enum BoardDotTone: String, CaseIterable, Equatable, Sendable {
    case gray
    case green
    case yellow
    case blue
    case red
}

public enum BoardToastStatus: String, CaseIterable, Equatable, Sendable {
    case neutral
    case information
    case success
    case error
}

public enum BoardRingSize: String, CaseIterable, Equatable, Sendable {
    case md
    case lg

    public var diameter: Double {
        switch self {
        case .md: 24
        case .lg: 32
        }
    }

    public var lineWidth: Double {
        switch self {
        case .md: 2.5
        case .lg: 3.0
        }
    }

    public var logoSize: Double {
        switch self {
        case .md: 11
        case .lg: 15
        }
    }
}

public enum BoardMotion {
    public static let colorDuration: Double = 0.15
    public static let slideDuration: Double = 0.20
    public static let pressDownDuration: Double = 0.22
    public static let pressUpDuration: Double = 0.42
    public static let pressScale: Double = 0.98
    public static let appearDuration: Double = 0.15
    public static let toastEnterDuration: Double = 0.25
    public static let toastExitDuration: Double = 0.18
    public static let toastLifetimeSeconds: Double = 5.0
    public static let skeletonSweepDuration: Double = 1.9
}
