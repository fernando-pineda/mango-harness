import HarnessPresentation
import SwiftUI

/// BoardUI `composer_card` container ported from `apps/desktop/src/ui/composer.rs`.
struct BoardComposerCard<Content: View>: View {
    var isActive: Bool = false
    @ViewBuilder let content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            content
        }
        .padding(.top, 12)
        .padding(.leading, 14)
        .padding([.trailing, .bottom], 8)
        .background(Board.backgroundPrimaryDefault, in: .rect(cornerRadius: 24))
        .overlay {
            RoundedRectangle(cornerRadius: 24)
                .strokeBorder(
                    isActive ? Board.borderButtonHover : Board.borderButtonDefault,
                    lineWidth: 1
                )
        }
        .boardShadow(.composer)
        .animation(Board.Anim.color, value: isActive)
    }
}

/// BoardUI `composer_add` / `composer_mic` round ghost button ported from `apps/desktop/src/ui/composer.rs`.
struct BoardComposerRoundButtonStyle: ButtonStyle {
    var size: CGFloat = 36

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
                in: .circle
            )
            .animation(Board.Anim.color, value: configuration.isPressed)
            .contentShape(.circle.inset(by: hitInset))
    }
}

/// BoardUI `composer_send` gradient circle button ported from `apps/desktop/src/ui/composer.rs`.
struct BoardComposerSendButton: View {
    var size: CGFloat = 36
    var disabled: Bool = false
    let action: () -> Void

    @Environment(\.isEnabled) private var isEnabled

    var body: some View {
        Button(action: action) {
            Icon("send", 18)
                .foregroundStyle(Board.textWhite)
        }
        .buttonStyle(BoardComposerSendStyle(size: size, forceDisabled: disabled))
        .disabled(disabled || !isEnabled)
        .accessibilityLabel("Send message")
    }
}

private struct BoardComposerSendStyle: ButtonStyle {
    let size: CGFloat
    let forceDisabled: Bool
    @Environment(\.isEnabled) private var isEnabled
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func makeBody(configuration: Configuration) -> some View {
        let active = !forceDisabled && isEnabled
        let pressed = configuration.isPressed && active
        let hitInset = min((size - 44) / 2, 0)
        configuration.label
            .frame(width: size, height: size)
            .background {
                if !active {
                    Circle().fill(Board.gradient(\.buttonPrimary.disabled))
                } else if pressed {
                    Circle().fill(Board.gradient(\.buttonPrimary.active))
                } else {
                    Circle().fill(Board.gradient(\.buttonPrimary.rest))
                }
            }
            .opacity(active ? 1.0 : 0.4)
            .scaleEffect(pressed && !reduceMotion ? BoardMotion.pressScale : 1.0)
            .animation(pressed ? Board.Anim.pressDown : Board.Anim.pressUp, value: pressed)
            .contentShape(.circle.inset(by: hitInset))
    }
}

/// BoardUI `composer_stop` circular stop button ported from `apps/desktop/src/ui/composer.rs`.
struct BoardComposerStopButton: View {
    var size: CGFloat = 36
    var disabled: Bool = false
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: "stop.fill")
                .font(.system(size: 13, weight: .bold))
                .foregroundStyle(Board.backgroundFull)
        }
        .buttonStyle(BoardComposerStopStyle(size: size, forceDisabled: disabled))
        .disabled(disabled)
        .accessibilityLabel("Stop")
    }
}

private struct BoardComposerStopStyle: ButtonStyle {
    let size: CGFloat
    let forceDisabled: Bool
    @Environment(\.isEnabled) private var isEnabled
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func makeBody(configuration: Configuration) -> some View {
        let active = !forceDisabled && isEnabled
        let pressed = configuration.isPressed && active
        let hitInset = min((size - 44) / 2, 0)
        configuration.label
            .frame(width: size, height: size)
            .background(
                Board.textPrimary.opacity(pressed ? 0.85 : 1.0),
                in: .circle
            )
            .opacity(active ? 1.0 : 0.4)
            .scaleEffect(pressed && !reduceMotion ? BoardMotion.pressScale : 1.0)
            .animation(pressed ? Board.Anim.pressDown : Board.Anim.pressUp, value: pressed)
            .contentShape(.circle.inset(by: hitInset))
    }
}
