import HarnessPresentation
import SwiftUI

/// BoardUI `Button` ported from `apps/desktop/src/ui/button.rs`.
struct BoardButtonStyle: ButtonStyle {
    var kind: BoardButtonKind = .primary
    var size: BoardButtonSize = .medium
    var fullWidth: Bool = false
    var iconOnly: Bool = false
    var minHeightOverride: CGFloat?

    @Environment(\.isEnabled) private var isEnabled
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func makeBody(configuration: Configuration) -> some View {
        let pressed = configuration.isPressed && isEnabled
        let height = minHeightOverride ?? CGFloat(size.height)
        let radius = CGFloat(size.radius)
        let hPad: CGFloat = iconOnly ? 0 : (kind == .secondary ? 9 : 8) + CGFloat(size.labelPadding)
        let hitInset = min((height - 44) / 2, 0)

        configuration.label
            .boardFont(size.textStyle)
            .lineLimit(1)
            .foregroundStyle(foreground)
            .padding(.horizontal, hPad)
            .frame(
                minWidth: iconOnly ? height : nil,
                maxWidth: fullWidth ? .infinity : nil,
                minHeight: height
            )
            .background {
                buttonFace(radius: radius, pressed: pressed)
            }
            .overlay {
                if kind == .secondary {
                    RoundedRectangle(cornerRadius: radius)
                        .strokeBorder(borderColor(pressed: pressed), lineWidth: 1)
                }
            }
            .modifier(ButtonShadowIfNeeded(enabled: isEnabled && kind != .ghost))
            .scaleEffect(pressed && !reduceMotion ? BoardMotion.pressScale : 1.0)
            .animation(pressed ? Board.Anim.pressDown : Board.Anim.pressUp, value: pressed)
            .contentShape(.rect.inset(by: hitInset))
    }

    private var foreground: Color {
        switch (kind, isEnabled) {
        case (.primary, true), (.danger, true): Board.textWhite
        case (.primary, false): Board.buttonPrimaryDisabledForeground
        case (.danger, false): Board.foregroundDisabledDanger
        case (.secondary, true): Board.textPrimary
        case (.secondary, false): Board.textTertiary
        case (.ghost, true): Board.buttonGhostForeground
        case (.ghost, false): Board.buttonGhostDisabledForeground
        }
    }

    private func borderColor(pressed: Bool) -> Color {
        if !isEnabled { return Board.borderButtonDefault }
        return pressed ? Board.borderButtonActive : Board.borderButtonDefault
    }

    @ViewBuilder
    private func buttonFace(radius: CGFloat, pressed: Bool) -> some View {
        let shape = RoundedRectangle(cornerRadius: radius)
        switch kind {
        case .primary:
            if !isEnabled {
                shape.fill(Board.gradient(\.buttonPrimary.disabled))
            } else if pressed {
                shape.fill(Board.gradient(\.buttonPrimary.active))
            } else {
                shape.fill(Board.gradient(\.buttonPrimary.rest))
            }
        case .danger:
            if !isEnabled {
                shape.fill(Board.gradient(\.buttonDanger.disabled))
            } else if pressed {
                shape.fill(Board.gradient(\.buttonDanger.active))
            } else {
                shape.fill(Board.gradient(\.buttonDanger.rest))
            }
        case .secondary:
            if !isEnabled {
                shape.fill(Board.backgroundPrimaryDisabled)
            } else if pressed {
                shape.fill(Board.backgroundPrimaryActive)
            } else {
                shape.fill(Board.backgroundPrimaryDefault)
            }
        case .ghost:
            if !isEnabled {
                shape.fill(Board.buttonGhostDisabled)
            } else if pressed {
                shape.fill(Board.buttonGhostActive)
            } else {
                shape.fill(Board.buttonGhostBackground)
            }
        }
    }
}

private struct ButtonShadowIfNeeded: ViewModifier {
    let enabled: Bool

    func body(content: Content) -> some View {
        if enabled {
            content.boardShadow(.xs)
        } else {
            content
        }
    }
}

/// BoardUI `LinkButton` ported from `apps/desktop/src/ui/button.rs`.
struct BoardLinkButtonStyle: ButtonStyle {
    var kind: BoardLinkKind = .primary
    var size: BoardButtonSize = .medium

    @Environment(\.isEnabled) private var isEnabled

    func makeBody(configuration: Configuration) -> some View {
        let pressed = configuration.isPressed && isEnabled
        let ink: Color =
            if !isEnabled {
                Board.textTertiary
            } else {
                switch kind {
                case .primary: pressed ? Board.accent800 : Board.accent600
                case .secondary: pressed ? Board.textPrimary : Board.textSecondary
                }
            }
        configuration.label
            .boardFont(size.textStyle)
            .foregroundStyle(ink)
            .overlay(alignment: .bottom) {
                if pressed {
                    Rectangle()
                        .fill(ink)
                        .frame(height: 1)
                        .offset(y: size == .xs ? 0 : -1)
                }
            }
            .animation(Board.Anim.color, value: pressed)
            .contentShape(.rect.inset(by: -8))
    }
}

/// BoardUI `close_button` ported from `apps/desktop/src/ui/button.rs`.
struct BoardCloseButton: View {
    let size: BoardCloseSize
    let label: LocalizedStringKey
    var fill: Color = Board.backgroundTertiaryDefault
    let action: () -> Void

    init(
        size: BoardCloseSize = .xs,
        label: LocalizedStringKey = "Close",
        fill: Color = Board.backgroundTertiaryDefault,
        action: @escaping () -> Void
    ) {
        self.size = size
        self.label = label
        self.fill = fill
        self.action = action
    }

    var body: some View {
        Button(action: action) {
            BoardCloseGlyph(size: size)
        }
        .buttonStyle(BoardCloseButtonStyle(size: size, fill: fill))
        .accessibilityLabel(label)
    }
}

private struct BoardCloseButtonStyle: ButtonStyle {
    let size: BoardCloseSize
    let fill: Color

    func makeBody(configuration: Configuration) -> some View {
        let side = CGFloat(size.side)
        let hitInset = min((side - 44) / 2, 0)
        configuration.label
            .foregroundStyle(
                configuration.isPressed ? Board.textPrimary : Board.foregroundIconSecondary
            )
            .frame(width: side, height: side)
            .background(
                configuration.isPressed ? Board.backgroundTertiaryHover : fill,
                in: .circle
            )
            .animation(Board.Anim.color, value: configuration.isPressed)
            .contentShape(.circle.inset(by: hitInset))
    }
}

private struct BoardCloseGlyph: View {
    let size: BoardCloseSize

    var body: some View {
        let glyph = CGFloat(size.glyphSize)
        let stroke = CGFloat(size.strokeWidth)
        let inset: CGFloat = size == .xxs ? 0.6 : 2.0
        Canvas(renderer: Self.makeRenderer(inset: inset, stroke: stroke))
            .frame(width: glyph, height: glyph)
            .accessibilityHidden(true)
    }

    nonisolated private static func makeRenderer(
        inset: CGFloat, stroke: CGFloat
    ) -> (inout GraphicsContext, CGSize) -> Void {
        { context, canvasSize in
            let w = canvasSize.width
            let h = canvasSize.height
            let pad = min(inset, w * 0.25)
            var path = Path()
            path.move(to: CGPoint(x: pad, y: pad))
            path.addLine(to: CGPoint(x: w - pad, y: h - pad))
            path.move(to: CGPoint(x: w - pad, y: pad))
            path.addLine(to: CGPoint(x: pad, y: h - pad))
            context.stroke(
                path,
                with: .foreground,
                style: StrokeStyle(lineWidth: stroke, lineCap: .round)
            )
        }
    }
}

/// BoardUI `icon_button` ported from `apps/desktop/src/ui/button.rs`.
struct BoardIconButton: View {
    let icon: String
    let label: LocalizedStringKey
    var iconSize: CGFloat = 18
    var size: CGFloat = 34
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Icon(icon, iconSize)
        }
        .buttonStyle(BoardIconButtonStyle(size: size))
        .accessibilityLabel(label)
    }
}

private struct BoardIconButtonStyle: ButtonStyle {
    let size: CGFloat

    func makeBody(configuration: Configuration) -> some View {
        let hitInset = min((size - 44) / 2, 0)
        configuration.label
            .foregroundStyle(
                configuration.isPressed
                    ? Board.foregroundIconPrimary : Board.foregroundIconSecondary
            )
            .frame(width: size, height: size)
            .background(
                configuration.isPressed ? Board.backgroundPrimaryHover : .clear,
                in: .rect(cornerRadius: 6)
            )
            .animation(Board.Anim.color, value: configuration.isPressed)
            .contentShape(.rect.inset(by: hitInset))
    }
}
