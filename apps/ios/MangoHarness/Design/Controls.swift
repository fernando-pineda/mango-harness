import HarnessPresentation
import SwiftUI

struct Icon: View {
    let name: String
    let size: CGFloat

    init(_ name: String, _ size: CGFloat) {
        self.name = name
        self.size = size
    }

    var body: some View {
        Image(decorative: "icon-\(name)")
            .resizable()
            .scaledToFit()
            .frame(width: size, height: size)
            .accessibilityHidden(true)
    }
}

struct IconButton: View {
    let icon: String
    let label: LocalizedStringKey
    var size: CGFloat = 20
    var width: CGFloat = 40
    let action: () -> Void

    var body: some View {
        BoardIconButton(icon: icon, label: label, iconSize: size, size: min(width, 36), action: action)
            .frame(width: width, height: 40)
    }
}

/// Primary/Secondary action button backed by BoardUI `Button` (`BoardButtonStyle`).
struct ActionButtonStyle: ButtonStyle {
    enum Kind {
        case plain, go, approve, danger
    }

    var kind = Kind.plain
    var height: CGFloat = 46

    private var boardKind: BoardButtonKind {
        switch kind {
        case .plain: .secondary
        case .go, .approve: .primary
        case .danger: .danger
        }
    }

    func makeBody(configuration: Configuration) -> some View {
        BoardButtonStyle(
            kind: boardKind,
            size: .medium,
            fullWidth: true,
            minHeightOverride: height
        )
        .makeBody(configuration: configuration)
    }
}

/// Primary save/add button backed by BoardUI `Button` (`BoardButtonKind.primary`).
struct SaveButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        BoardButtonStyle(kind: .primary, size: .medium, minHeightOverride: 36)
            .makeBody(configuration: configuration)
    }
}

/// Secondary outline button backed by BoardUI `Button` (`BoardButtonKind.secondary`).
struct OutlineButtonStyle: ButtonStyle {
    var height: CGFloat = 36
    var size: CGFloat = 14
    var weight = Font.Geist.medium
    var ink = Board.textPrimary

    @Environment(\.isEnabled) private var isEnabled
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    func makeBody(configuration: Configuration) -> some View {
        let pressed = configuration.isPressed && isEnabled
        let radius: CGFloat = height <= 32 ? 8 : 10
        let hitInset = min((height - 44) / 2, 0)
        configuration.label
            .type(size, weight)
            .foregroundStyle(isEnabled ? ink : Board.textTertiary)
            .lineLimit(1)
            .padding(.horizontal, 12)
            .frame(minHeight: height)
            .background(
                !isEnabled
                    ? Board.backgroundPrimaryDisabled
                    : (pressed ? Board.backgroundPrimaryActive : Board.backgroundPrimaryDefault),
                in: .rect(cornerRadius: radius)
            )
            .overlay {
                RoundedRectangle(cornerRadius: radius)
                    .strokeBorder(
                        pressed ? Board.borderButtonActive : Board.borderButtonDefault,
                        lineWidth: 1
                    )
            }
            .boardShadow(.xs)
            .scaleEffect(pressed && !reduceMotion ? BoardMotion.pressScale : 1.0)
            .animation(pressed ? Board.Anim.pressDown : Board.Anim.pressUp, value: pressed)
            .contentShape(.rect.inset(by: hitInset))
    }
}

struct SearchField: View {
    let prompt: LocalizedStringKey
    @Binding var text: String
    var size: BoardFieldSize = .medium

    var body: some View {
        BoardSearchField(prompt: prompt, text: $text, size: size)
    }
}

struct FolderChip: View {
    let folder: String

    var body: some View {
        BoardChip(text: folder, color: .neutral, isMono: true)
    }
}

struct Dot: View {
    let color: Color
    var size: CGFloat = 6

    var body: some View {
        Circle().fill(color).frame(width: size, height: size).accessibilityHidden(true)
    }
}

struct Pulse: View {
    let color: Color

    var body: some View {
        Dot(color: color, size: 6)
            .background(Circle().fill(color.opacity(0.2)).padding(-3))
    }
}

struct Tab: View {
    let title: LocalizedStringKey
    let isOn: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Text(title)
                .boardFont(isOn ? .bodyMedium : .bodyRegular)
                .foregroundStyle(isOn ? Board.accent600 : Board.textPrimary)
                .padding(.horizontal, 10)
                .frame(minHeight: 40)
                .overlay(alignment: .bottom) {
                    if isOn {
                        Rectangle()
                            .fill(Board.accent600)
                            .frame(height: 2)
                    }
                }
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(isOn ? .isSelected : [])
    }
}

struct Hairline: View {
    var body: some View {
        BoardHairline()
    }
}

nonisolated struct Flow: Layout {
    var spacing: CGFloat = 6

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let rows = rows(width: proposal.width ?? .infinity, subviews)
        return CGSize(
            width: proposal.width ?? rows.map(\.width).max() ?? 0,
            height: rows.map(\.height).reduce(0, +) + spacing * CGFloat(max(rows.count - 1, 0)))
    }

    func placeSubviews(
        in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()
    ) {
        var y = bounds.minY
        for row in rows(width: bounds.width, subviews) {
            var x = bounds.minX
            for index in row.items {
                let size = subviews[index].sizeThatFits(.unspecified)
                subviews[index].place(
                    at: CGPoint(x: x, y: y + (row.height - size.height) / 2),
                    proposal: ProposedViewSize(size))
                x += size.width + spacing
            }
            y += row.height + spacing
        }
    }

    private struct Row {
        var items: [Int] = []
        var width: CGFloat = 0
        var height: CGFloat = 0
    }

    private func rows(width: CGFloat, _ subviews: Subviews) -> [Row] {
        var rows = [Row()]
        for index in subviews.indices {
            let size = subviews[index].sizeThatFits(.unspecified)
            let gap = rows[rows.count - 1].items.isEmpty ? 0 : spacing
            if gap > 0, rows[rows.count - 1].width + gap + size.width > width { rows.append(Row()) }
            let last = rows.count - 1
            rows[last].width += (rows[last].items.isEmpty ? 0 : spacing) + size.width
            rows[last].height = max(rows[last].height, size.height)
            rows[last].items.append(index)
        }
        return rows
    }
}

private struct FloatingPanel: ViewModifier {
    let radius: CGFloat

    func body(content: Content) -> some View {
        content
            .background(Board.backgroundPrimaryDefault, in: .rect(cornerRadius: radius))
            .overlay {
                RoundedRectangle(cornerRadius: radius)
                    .strokeBorder(Board.borderButtonDefault, lineWidth: 1)
            }
            .boardShadow(.dropdown)
    }
}

private struct ToastLayer: ViewModifier {
    @Environment(AppModel.self) private var app
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    let isEnabled: Bool

    func body(content: Content) -> some View {
        let transition: AnyTransition =
            reduceMotion ? .opacity : .move(edge: .top).combined(with: .opacity)
        content.overlay(alignment: .top) {
            if isEnabled, let toast = app.toast {
                BoardToastCard(
                    message: toast,
                    status: app.toastStatus,
                    duration: BoardMotion.toastLifetimeSeconds
                ) {
                    app.dismissToast()
                }
                .padding(.horizontal, 16)
                .padding(.top, 10)
                .transition(transition)
                .onAppear { AccessibilityNotification.Announcement(toast).post() }
                .id(app.toastRun)
            }
        }
        .animation(reduceMotion ? .easeOut(duration: 0.12) : Board.Anim.toastEnter, value: app.toast)
    }
}

extension View {
    func floating(radius: CGFloat) -> some View { modifier(FloatingPanel(radius: radius)) }

    func toast(isEnabled: Bool = true) -> some View { modifier(ToastLayer(isEnabled: isEnabled)) }
}
