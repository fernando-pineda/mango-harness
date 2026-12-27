import HarnessPresentation
import SwiftUI
import UIKit

/// Dynamic SwiftUI color and shadow tokens bridged directly from `BoardTokens`
/// (`apps/desktop/src/theme/board.rs`).
enum Board {
    static let accent50 = color(\.accent50)
    static let accent100 = color(\.accent100)
    static let accent200 = color(\.accent200)
    static let accent300 = color(\.accent300)
    static let accent400 = color(\.accent400)
    static let accent500 = color(\.accent500)
    static let accent600 = color(\.accent600)
    static let accent700 = color(\.accent700)
    static let accent800 = color(\.accent800)
    static let accent900 = color(\.accent900)
    static let accent950 = color(\.accent950)

    static let foregroundIconPrimary = color(\.foregroundIconPrimary)
    static let foregroundIconSecondary = color(\.foregroundIconSecondary)
    static let foregroundIconTertiary = color(\.foregroundIconTertiary)
    static let foregroundIconQuaternary = color(\.foregroundIconQuaternary)
    static let foregroundIconError = color(\.foregroundIconError)
    static let foregroundDisabledDanger = color(\.foregroundDisabledDanger)
    static let inputDisabledForeground = color(\.inputDisabledForeground)
    static let buttonPrimaryDisabledForeground = color(\.buttonPrimaryDisabledForeground)

    static let textPrimary = color(\.textPrimary)
    static let textSecondary = color(\.textSecondary)
    static let textTertiary = color(\.textTertiary)
    static let textDisabled = color(\.textDisabled)
    static let textPlaceholder = color(\.textPlaceholder)
    static let textErrorPrimary = color(\.textErrorPrimary)
    static let textDestructive = color(\.textDestructive)
    static let inputDisabledText = color(\.inputDisabledText)
    static let textWhite = color(\.textWhite)

    static let backgroundFull = color(\.backgroundFull)
    static let backgroundPrimaryDefault = color(\.backgroundPrimaryDefault)
    static let backgroundInnerDefault = color(\.backgroundInnerDefault)
    static let backgroundPrimaryHover = color(\.backgroundPrimaryHover)
    static let backgroundPrimaryActive = color(\.backgroundPrimaryActive)
    static let backgroundPrimaryDisabled = color(\.backgroundPrimaryDisabled)
    static let inputDisabledBackground = color(\.inputDisabledBackground)
    static let backgroundSecondaryDefault = color(\.backgroundSecondaryDefault)
    static let backgroundSecondaryHover = color(\.backgroundSecondaryHover)
    static let backgroundTertiaryDefault = color(\.backgroundTertiaryDefault)
    static let backgroundTertiaryHover = color(\.backgroundTertiaryHover)
    static let backgroundTertiaryError = color(\.backgroundTertiaryError)
    static let backgroundQuaternaryHover = color(\.backgroundQuaternaryHover)

    static let borderButtonDefault = color(\.borderButtonDefault)
    static let borderButtonHover = color(\.borderButtonHover)
    static let borderButtonActive = color(\.borderButtonActive)
    static let borderCheckboxDefault = color(\.borderCheckboxDefault)
    static let borderCheckboxHover = color(\.borderCheckboxHover)
    static let separatorBorder = color(\.separatorBorder)
    static let separatorBorderStrong = color(\.separatorBorderStrong)
    static let borderFocusRing = color(\.borderFocusRing)

    static let controlIndicatorBackground = color(\.controlIndicatorBackground)
    static let controlIndicatorBackgroundSubtle = color(\.controlIndicatorBackgroundSubtle)
    static let switchOffChipStart = color(\.switchOffChipStart)
    static let switchOffChipEnd = color(\.switchOffChipEnd)
    static let switchOnChipStart = color(\.switchOnChipStart)
    static let switchOnChipEnd = color(\.switchOnChipEnd)

    static let segmentedControlBackground = color(\.segmentedControlBackground)
    static let segmentedControlSelectedBackground = color(\.segmentedControlSelectedBackground)

    static let aiChatComposerAddBackground = color(\.aiChatComposerAddBackground)
    static let aiChatComposerAddHoverBackground = color(\.aiChatComposerAddHoverBackground)
    static let composerPanelTabBackground = color(\.composerPanelTabBackground)
    static let composerPanelAddBackground = color(\.composerPanelAddBackground)
    static let composerPanelAddHoverBackground = color(\.composerPanelAddHoverBackground)
    static let composerPanelTileBorder = color(\.composerPanelTileBorder)
    static let composerPanelRailBackground = color(\.composerPanelRailBackground)

    static let buttonGhostBackground = color(\.buttonGhostBackground)
    static let buttonGhostHover = color(\.buttonGhostHover)
    static let buttonGhostActive = color(\.buttonGhostActive)
    static let buttonGhostDisabled = color(\.buttonGhostDisabled)
    static let buttonGhostForeground = color(\.buttonGhostForeground)
    static let buttonGhostDisabledForeground = color(\.buttonGhostDisabledForeground)

    static let dropdownItemHoverBackground = color(\.dropdownItemHoverBackground)
    static let kbdBackground = color(\.kbdBackground)
    static let kbdForeground = color(\.kbdForeground)
    static let badgeNeutralBackground = color(\.badgeNeutralBackground)
    static let tabCountSelectedBackground = color(\.tabCountSelectedBackground)
    static let pillTabBlueSelectedBackground = color(\.pillTabBlueSelectedBackground)
    static let pillTabBlueHoverBackground = color(\.pillTabBlueHoverBackground)
    static let dateRangeBackground = color(\.dateRangeBackground)
    static let dateRangeEdgeBackground = color(\.dateRangeEdgeBackground)

    static let notificationInformationBackground = color(\.notificationInformationBackground)
    static let notificationInformationForeground = color(\.notificationInformationForeground)
    static let notificationSuccessBackground = color(\.notificationSuccessBackground)
    static let notificationSuccessForeground = color(\.notificationSuccessForeground)
    static let notificationErrorBackground = color(\.notificationErrorBackground)
    static let notificationErrorForeground = color(\.notificationErrorForeground)

    static let statusLimeBackground = color(\.statusLimeBackground)
    static let statusLimeText = color(\.statusLimeText)
    static let statusYellowBackground = color(\.statusYellowBackground)
    static let statusYellowText = color(\.statusYellowText)
    static let statusRoseBackground = color(\.statusRoseBackground)
    static let statusRoseText = color(\.statusRoseText)
    static let statusBlueBackground = color(\.statusBlueBackground)
    static let statusBlueText = color(\.statusBlueText)

    static let statusDotGreen = color(\.statusDotGreen)
    static let statusDotYellow = color(\.statusDotYellow)
    static let statusDotRed = color(\.statusDotRed)

    static let skeletonSheen = color(\.skeletonSheen)
    static let textErrorPlaceholder = color(\.textErrorPlaceholder)
    static let chartTrack = color(\.chartTrack)
    static let chartCursor = color(\.chartCursor)
    static let chart6 = color(\.chart6)

    nonisolated static func color(_ keyPath: KeyPath<BoardTokens, BoardRGBA> & Sendable) -> Color {
        let light = BoardTokens.light[keyPath: keyPath]
        let dark = BoardTokens.dark[keyPath: keyPath]
        return dynamicColor(light: light, dark: dark)
    }

    nonisolated static func gradient(
        _ keyPath: KeyPath<BoardTokens, BoardGradientSpec> & Sendable
    ) -> LinearGradient {
        let light = BoardTokens.light[keyPath: keyPath]
        let dark = BoardTokens.dark[keyPath: keyPath]
        let top = dynamicColor(light: light.top, dark: dark.top)
        let bottom = dynamicColor(light: light.bottom, dark: dark.bottom)
        return LinearGradient(colors: [top, bottom], startPoint: .top, endPoint: .bottom)
    }

    nonisolated static func rgba(_ value: BoardRGBA) -> Color {
        Color(red: value.red, green: value.green, blue: value.blue, opacity: value.alpha)
    }

    nonisolated private static func dynamicColor(light: BoardRGBA, dark: BoardRGBA) -> Color {
        Color(
            UIColor { traits in
                let rgba = traits.userInterfaceStyle == .dark ? dark : light
                return UIColor(
                    red: rgba.red, green: rgba.green, blue: rgba.blue, alpha: rgba.alpha)
            })
    }

    /// Standard BoardUI motion curves ported from `apps/desktop/src/ui/button.rs` and `popover.rs`.
    enum Anim {
        static let color = Animation.timingCurve(
            0.4, 0, 0.2, 1, duration: BoardMotion.colorDuration)
        static let slide = Animation.timingCurve(
            0.4, 0, 0.2, 1, duration: BoardMotion.slideDuration)
        static let pressDown = Animation.timingCurve(
            0.4, 0, 0.2, 1, duration: BoardMotion.pressDownDuration)
        static let pressUp = Animation.timingCurve(
            0.4, 0, 0.2, 1, duration: BoardMotion.pressUpDuration)
        static let appear = Animation.timingCurve(
            0, 0, 0.2, 1, duration: BoardMotion.appearDuration)
        static let toastEnter = Animation.easeOut(duration: BoardMotion.toastEnterDuration)
        static let toastExit = Animation.easeOut(duration: BoardMotion.toastExitDuration)
    }
}

enum BoardShadowLevel {
    case twoXs
    case xs
    case dropdown
    case composer
}

private struct BoardShadowModifier: ViewModifier {
    @Environment(\.colorScheme) private var scheme
    let level: BoardShadowLevel

    func body(content: Content) -> some View {
        let tokens = BoardTokens.resolved(dark: scheme == .dark)
        switch level {
        case .twoXs:
            if let layer = tokens.shadow2xs.first {
                content.shadow(
                    color: Board.rgba(layer.color), radius: layer.blur, x: layer.x, y: layer.y)
            } else {
                content
            }
        case .xs:
            if let layer = tokens.shadowXs.first {
                content.shadow(
                    color: Board.rgba(layer.color), radius: layer.blur, x: layer.x, y: layer.y)
            } else {
                content
            }
        case .dropdown:
            let first = tokens.shadowDropdown.first
            let second = tokens.shadowDropdown.dropFirst().first
            content
                .shadow(
                    color: first.map { Board.rgba($0.color) } ?? .clear,
                    radius: first?.blur ?? 0, x: first?.x ?? 0, y: first?.y ?? 0
                )
                .shadow(
                    color: second.map { Board.rgba($0.color) } ?? .clear,
                    radius: second?.blur ?? 0, x: second?.x ?? 0, y: second?.y ?? 0
                )
        case .composer:
            let opacity = scheme == .dark ? 0.14 : 0.04
            content
                .shadow(color: .black.opacity(opacity), radius: 1, y: 1)
                .shadow(color: .black.opacity(opacity), radius: 6, y: 4)
        }
    }
}

extension View {
    func boardShadow(_ level: BoardShadowLevel) -> some View {
        modifier(BoardShadowModifier(level: level))
    }
}
