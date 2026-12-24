import HarnessPresentation
import SwiftUI

/// BoardUI `switch` and `locked_switch` ported from `apps/desktop/src/ui/switch.rs`.
/// 42×24 capsule track, 18×18 white-gradient sliding thumb, and 8×8 recessed inner chip.
struct BoardSwitchToggleStyle: ToggleStyle {
    var locked: Bool = false
    var showsLabel: Bool = true
    @Environment(\.isEnabled) private var isEnabled
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private let trackWidth: CGFloat = 42
    private let trackHeight: CGFloat = 24
    private let inset: CGFloat = 3
    private let thumbSize: CGFloat = 18
    private let chipSize: CGFloat = 8

    func makeBody(configuration: Configuration) -> some View {
        let disabled = locked || !isEnabled
        let isOn = configuration.isOn
        let control = Button {
            guard !disabled else { return }
            if reduceMotion {
                configuration.isOn.toggle()
            } else {
                withAnimation(Board.Anim.slide) {
                    configuration.isOn.toggle()
                }
            }
        } label: {
            track(isOn: isOn)
        }
        .buttonStyle(.plain)
        .disabled(disabled)
        .opacity(disabled ? 0.5 : 1.0)
        .contentShape(.capsule.inset(by: -10))

        Group {
            if showsLabel {
                HStack(spacing: 12) {
                    configuration.label
                    Spacer(minLength: 0)
                    control
                }
            } else {
                control
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityRepresentation {
            Toggle(isOn: configuration.$isOn) {
                configuration.label
            }
            .disabled(disabled)
        }
    }

    private func track(isOn: Bool) -> some View {
        let travel = trackWidth - thumbSize - inset * 2
        return ZStack(alignment: .leading) {
            if isOn {
                Capsule()
                    .fill(
                        LinearGradient(
                            colors: [Board.accent500, Board.accent600],
                            startPoint: .top,
                            endPoint: .bottom
                        )
                    )
                    .overlay {
                        Capsule()
                            .strokeBorder(Board.accent500, lineWidth: 0.75)
                    }
                    .overlay {
                        Capsule()
                            .inset(by: 0.75)
                            .stroke(Color.white.opacity(0.25), lineWidth: 1.0)
                            .mask(
                                LinearGradient(
                                    colors: [.white, .clear],
                                    startPoint: .top,
                                    endPoint: .center
                                )
                            )
                    }
            } else {
                Capsule()
                    .fill(Board.backgroundTertiaryDefault)
            }

            thumb(isOn: isOn)
                .offset(x: inset + (isOn ? travel : 0))
                .animation(reduceMotion ? nil : Board.Anim.slide, value: isOn)
        }
        .frame(width: trackWidth, height: trackHeight)
        .accessibilityHidden(true)
    }

    private func thumb(isOn: Bool) -> some View {
        ZStack {
            Circle()
                .fill(
                    LinearGradient(
                        stops: [
                            .init(color: Board.controlIndicatorBackground, location: 0.44),
                            .init(color: Board.controlIndicatorBackgroundSubtle, location: 1.0),
                        ],
                        startPoint: .top,
                        endPoint: .bottom
                    )
                )
                .shadow(color: .black.opacity(0.05), radius: 0, y: 0.75)
                .shadow(color: .black.opacity(0.03), radius: 3, y: 3)

            Circle()
                .fill(
                    LinearGradient(
                        stops: [
                            .init(
                                color: isOn ? Board.switchOnChipStart : Board.switchOffChipStart,
                                location: 0.44
                            ),
                            .init(
                                color: isOn ? Board.switchOnChipEnd : Board.switchOffChipEnd,
                                location: 1.0
                            ),
                        ],
                        startPoint: .bottom,
                        endPoint: .top
                    )
                )
                .overlay {
                    Circle()
                        .strokeBorder(
                            isOn ? Board.accent600 : Board.borderButtonDefault.opacity(0.5),
                            lineWidth: 0.5
                        )
                }
                .shadow(color: .black.opacity(0.03), radius: 3, y: 3)
                .frame(width: chipSize, height: chipSize)
        }
        .frame(width: thumbSize, height: thumbSize)
    }
}

/// Standalone BoardUI switch with optional hidden label (for Settings rows).
struct BoardSwitch: View {
    let label: LocalizedStringKey
    @Binding var isOn: Bool
    var locked: Bool = false
    var labelsHidden: Bool = true

    var body: some View {
        Toggle(label, isOn: $isOn)
            .toggleStyle(BoardSwitchToggleStyle(locked: locked, showsLabel: !labelsHidden))
            .disabled(locked)
    }
}
