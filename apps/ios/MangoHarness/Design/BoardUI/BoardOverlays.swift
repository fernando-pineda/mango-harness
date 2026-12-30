import HarnessPresentation
import SwiftUI

/// BoardUI `radio_dot` ported from `apps/desktop/src/ui/menu.rs`.
struct BoardRadioDot: View {
    let selected: Bool
    var showShadow: Bool = true

    var body: some View {
        Group {
            if selected {
                ZStack {
                    Circle()
                        .fill(
                            LinearGradient(
                                colors: [Board.accent500, Board.accent600],
                                startPoint: .top,
                                endPoint: .bottom
                            )
                        )
                        .overlay {
                            Circle()
                                .strokeBorder(Board.accent500, lineWidth: 1)
                        }
                        .overlay {
                            Circle()
                                .inset(by: 0.5)
                                .stroke(Color.white.opacity(0.25), lineWidth: 1)
                                .mask(
                                    LinearGradient(
                                        colors: [.white, .clear],
                                        startPoint: .top,
                                        endPoint: .center
                                    )
                                )
                        }
                    Circle()
                        .fill(Board.textWhite)
                        .frame(width: 5, height: 5)
                }
            } else {
                let circle = Circle()
                    .fill(Board.backgroundPrimaryDefault)
                    .overlay {
                        Circle()
                            .strokeBorder(Board.borderCheckboxDefault, lineWidth: 1)
                    }
                if showShadow {
                    circle.boardShadow(.xs)
                } else {
                    circle
                }
            }
        }
        .frame(width: 14, height: 14)
        .accessibilityHidden(true)
    }
}

/// BoardUI `menu` surface ported from `apps/desktop/src/ui/popover.rs`.
struct BoardMenuSurface<Content: View>: View {
    var radius: CGFloat = 14
    @ViewBuilder let content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            content
        }
        .padding(4)
        .background(Board.backgroundPrimaryDefault, in: .rect(cornerRadius: radius))
        .overlay {
            RoundedRectangle(cornerRadius: radius)
                .strokeBorder(Board.borderButtonDefault, lineWidth: 1)
        }
        .boardShadow(.dropdown)
    }
}

/// BoardUI `popover` surface ported from `apps/desktop/src/ui/popover.rs`.
struct BoardPopoverSurface<Content: View>: View {
    var radius: CGFloat = 20
    var padding: CGFloat = 16
    var spacing: CGFloat = 12
    @ViewBuilder let content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: spacing) {
            content
        }
        .padding(padding)
        .background(Board.backgroundPrimaryDefault, in: .rect(cornerRadius: radius))
        .overlay {
            RoundedRectangle(cornerRadius: radius)
                .strokeBorder(Board.borderButtonDefault, lineWidth: 1)
        }
        .boardShadow(.dropdown)
    }
}

/// BoardUI `menu_label` ported from `apps/desktop/src/ui/menu.rs`.
struct BoardMenuLabel: View {
    let title: LocalizedStringKey

    var body: some View {
        Text(title)
            .boardFont(.bodyMedium)
            .foregroundStyle(Board.textSecondary)
            .padding(.top, 4)
            .padding(.leading, 8)
    }
}

/// BoardUI `menu_divider` ported from `apps/desktop/src/ui/menu.rs`.
struct BoardMenuDivider: View {
    var body: some View {
        Rectangle()
            .fill(Board.borderButtonDefault)
            .frame(height: 1)
            .accessibilityHidden(true)
    }
}

/// BoardUI `MenuItem` ported from `apps/desktop/src/ui/menu.rs`.
struct BoardMenuItem<Leading: View>: View {
    let label: Text
    var detail: Text? = nil
    var isSelected: Bool = false
    var selectionStyle: SelectionStyle = .checkmark
    @ViewBuilder let leading: Leading
    let action: () -> Void

    enum SelectionStyle {
        case checkmark
        case radio
        case none
    }

    var body: some View {
        Button(action: action) {
            HStack(spacing: 8) {
                leading
                HStack(spacing: 6) {
                    label
                        .boardFont(.bodyMedium)
                        .foregroundStyle(Board.textPrimary)
                        .lineLimit(1)
                    if let detail {
                        detail
                            .boardFont(.bodyMedium)
                            .foregroundStyle(Board.textSecondary)
                            .lineLimit(1)
                    }
                }
                Spacer(minLength: 4)
                switch selectionStyle {
                case .checkmark:
                    if isSelected {
                        Icon("check", 16)
                            .foregroundStyle(Board.accent500)
                    }
                case .radio:
                    BoardRadioDot(selected: isSelected)
                case .none:
                    EmptyView()
                }
            }
            .padding(.horizontal, 8)
            .frame(minHeight: 38)
            .contentShape(.rect)
        }
        .buttonStyle(BoardMenuItemButtonStyle(isSelected: isSelected))
        .accessibilityAddTraits(isSelected ? .isSelected : [])
    }
}

extension BoardMenuItem where Leading == EmptyView {
    init(
        label: Text,
        detail: Text? = nil,
        isSelected: Bool = false,
        selectionStyle: SelectionStyle = .checkmark,
        action: @escaping () -> Void
    ) {
        self.init(
            label: label,
            detail: detail,
            isSelected: isSelected,
            selectionStyle: selectionStyle,
            leading: { EmptyView() },
            action: action
        )
    }
}

private struct BoardMenuItemButtonStyle: ButtonStyle {
    let isSelected: Bool

    func makeBody(configuration: Configuration) -> some View {
        let lit = isSelected || configuration.isPressed
        configuration.label
            .background(
                lit ? Board.dropdownItemHoverBackground : .clear,
                in: .rect(cornerRadius: 10)
            )
            .animation(Board.Anim.color, value: lit)
    }
}

/// BoardUI `Select` trigger surface ported from `apps/desktop/src/ui/select.rs`.
struct BoardSelectTrigger<Leading: View>: View {
    let text: Text
    var isOpen: Bool = false
    var isDisabled: Bool = false
    var minHeight: CGFloat = 40
    @ViewBuilder let leading: Leading
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        HStack(spacing: 7) {
            leading
            text
                .boardFont(.bodyMedium)
                .foregroundStyle(isDisabled ? Board.textTertiary : Board.textPrimary)
                .lineLimit(1)
            Spacer(minLength: 4)
            Icon("chevron-down", 14)
                .foregroundStyle(Board.textSecondary)
                .rotationEffect(.degrees(isOpen ? 180 : 0))
                .animation(reduceMotion ? nil : Board.Anim.slide, value: isOpen)
        }
        .padding(.horizontal, 10)
        .frame(minHeight: minHeight)
        .background(
            isDisabled ? Board.backgroundPrimaryDisabled : Board.backgroundPrimaryDefault,
            in: .rect(cornerRadius: 8)
        )
        .overlay {
            RoundedRectangle(cornerRadius: 8)
                .strokeBorder(Board.borderButtonDefault, lineWidth: 1)
        }
        .modifier(SelectShadow(enabled: !isDisabled))
        .contentShape(.rect)
    }
}

extension BoardSelectTrigger where Leading == EmptyView {
    init(text: Text, isOpen: Bool = false, isDisabled: Bool = false, minHeight: CGFloat = 40) {
        self.init(
            text: text, isOpen: isOpen, isDisabled: isDisabled, minHeight: minHeight,
            leading: { EmptyView() })
    }
}

private struct SelectShadow: ViewModifier {
    let enabled: Bool

    func body(content: Content) -> some View {
        if enabled { content.boardShadow(.xs) } else { content }
    }
}

private struct BoardPopoverTransitionModifier: ViewModifier {
    let anchor: UnitPoint
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func body(content: Content) -> some View {
        content.transition(
            reduceMotion ? .opacity : .opacity.combined(with: .scale(scale: 0.96, anchor: anchor))
        )
    }
}

extension View {
    func boardPopoverTransition(anchor: UnitPoint) -> some View {
        modifier(BoardPopoverTransitionModifier(anchor: anchor))
    }
}

/// BoardUI `Toast` card ported from `apps/desktop/src/ui/toast/mod.rs`.
struct BoardToastCard: View {
    let message: String
    var description: String? = nil
    var status: BoardToastStatus = .neutral
    var duration: TimeInterval = BoardMotion.toastLifetimeSeconds
    var showCountdown: Bool = true
    var onDismiss: (() -> Void)? = nil

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.frozenNow) private var frozenNow
    @State private var countdownProgress: CGFloat = 1.0

    private var visual: (symbol: String, fill: Color, ink: Color) {
        switch status {
        case .neutral:
            ("bell", Board.backgroundTertiaryDefault, Board.textSecondary)
        case .information:
            ("info.circle", Board.notificationInformationBackground, Board.notificationInformationForeground)
        case .success:
            ("checkmark.circle", Board.notificationSuccessBackground, Board.notificationSuccessForeground)
        case .error:
            ("exclamationmark.circle", Board.notificationErrorBackground, Board.notificationErrorForeground)
        }
    }

    var body: some View {
        let style = visual
        HStack(alignment: description == nil ? .center : .top, spacing: 12) {
            ZStack {
                Circle()
                    .fill(style.fill)
                Image(systemName: style.symbol)
                    .font(.system(size: 18, weight: .medium))
                    .foregroundStyle(style.ink)
            }
            .frame(width: 36, height: 36)
            .accessibilityHidden(true)

            VStack(alignment: .leading, spacing: 3) {
                Text(verbatim: message)
                    .boardFont(.bodyMedium)
                    .foregroundStyle(Board.textPrimary)
                    .multilineTextAlignment(.leading)
                if let description, !description.isEmpty {
                    Text(verbatim: description)
                        .boardFont(.bodyRegular)
                        .foregroundStyle(Board.textSecondary)
                        .multilineTextAlignment(.leading)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)

            if let onDismiss {
                BoardCloseButton(size: .xs, label: "Close", action: onDismiss)
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 12)
        .background(Board.backgroundPrimaryDefault, in: .rect(cornerRadius: 16))
        .overlay(alignment: .bottomLeading) {
            if showCountdown {
                GeometryReader { geo in
                    Rectangle()
                        .fill(Board.accent600)
                        .frame(width: max(0, geo.size.width * countdownProgress), height: 3)
                }
                .frame(height: 3)
                .accessibilityHidden(true)
            }
        }
        .clipShape(.rect(cornerRadius: 16))
        .overlay {
            RoundedRectangle(cornerRadius: 16)
                .strokeBorder(Board.borderButtonDefault, lineWidth: 1)
        }
        .boardShadow(.dropdown)
        .onAppear {
            guard showCountdown, !reduceMotion, frozenNow == nil else { return }
            countdownProgress = 1.0
            withAnimation(.linear(duration: duration)) {
                countdownProgress = 0.0
            }
        }
    }
}
