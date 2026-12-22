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
    var width: CGFloat = 44
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Icon(icon, size)
                .foregroundStyle(Theme.text3)
                .frame(width: width, height: 44)
                .contentShape(.rect.inset(by: min((width - 44) / 2, 0)))
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
    }
}

struct ActionButtonStyle: ButtonStyle {
    enum Kind {
        case plain, go, approve
    }

    var kind = Kind.plain
    var height: CGFloat = 50
    @Environment(\.isEnabled) private var isEnabled

    private var fill: Color {
        switch kind {
        case .plain: .clear
        case .go: Theme.blueButton
        case .approve: Theme.greenButton
        }
    }

    private var ink: Color {
        switch kind {
        case .plain: Theme.text
        case .go: .white
        case .approve: Theme.greenButtonText
        }
    }

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .type(16, .semibold)
            .lineLimit(1)
            .foregroundStyle(ink)
            .frame(maxWidth: .infinity, minHeight: height)
            .background(fill, in: .rect(cornerRadius: 14))
            .overlay {
                if kind == .plain {
                    RoundedRectangle(cornerRadius: 14).strokeBorder(Theme.lineStrong)
                }
            }
            .contentShape(.rect)
            .opacity(isEnabled ? configuration.isPressed ? 0.7 : 1 : 0.45)
    }
}

struct SaveButtonStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .type(15, .semibold)
            .foregroundStyle(.white)
            .padding(.horizontal, 14)
            .frame(minHeight: 38)
            .background(Theme.blueButton, in: .rect(cornerRadius: 11))
            .opacity(configuration.isPressed ? 0.7 : 1)
            .contentShape(.rect.inset(by: -4))
    }
}

struct OutlineButtonStyle: ButtonStyle {
    var height: CGFloat = 38
    var size: CGFloat = 14.5
    var weight = Font.Geist.medium
    var ink = Theme.text2

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .type(size, weight)
            .foregroundStyle(ink)
            .lineLimit(1)
            .padding(.horizontal, 13)
            .frame(minHeight: height)
            .background(
                configuration.isPressed ? Theme.selected : .clear, in: .rect(cornerRadius: 11)
            )
            .overlay { RoundedRectangle(cornerRadius: 11).strokeBorder(Theme.lineStrong) }
            .contentShape(.rect.inset(by: (height - 44) / 2))
    }
}

struct SearchField: View {
    let prompt: LocalizedStringKey
    @Binding var text: String

    var body: some View {
        HStack(spacing: 9) {
            Icon("search", 15).foregroundStyle(Theme.muted)
            TextField(
                prompt, text: $text, prompt: Text(prompt).foregroundStyle(Theme.muted)
            )
            .type(16)
            .foregroundStyle(Theme.text)
            .autocorrectionDisabled()
            .textInputAutocapitalization(.never)
            .submitLabel(.search)
        }
        .padding(.horizontal, 12)
        .frame(minHeight: 42)
        .background(Theme.search, in: .rect(cornerRadius: 12))
    }
}

struct FolderChip: View {
    let folder: String

    var body: some View {
        Text(folder)
            .mono(11.5)
            .foregroundStyle(Theme.chipText)
            .lineLimit(1)
            .padding(.horizontal, 6)
            .padding(.vertical, 2)
            .background(Theme.chip, in: .rect(cornerRadius: 6))
    }
}

struct Dot: View {
    let color: Color
    var size: CGFloat = 7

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
                .type(14.5, isOn ? .semibold : .medium)
                .foregroundStyle(isOn ? Theme.text : Theme.muted)
                .padding(.horizontal, 9)
                .frame(minHeight: 44)
                .overlay(alignment: .bottom) {
                    if isOn {
                        Capsule().fill(Theme.text).frame(height: 1.5)
                            .padding(.horizontal, 9).padding(.bottom, 8)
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
        Rectangle().fill(Theme.lineSoft).frame(height: 1).accessibilityHidden(true)
    }
}

struct Flow: Layout {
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
            .background(Theme.menu, in: .rect(cornerRadius: radius))
            .overlay { RoundedRectangle(cornerRadius: radius).strokeBorder(Theme.menuBorder) }
            .shadow(color: Theme.shadow.opacity(0.6), radius: 28, y: 14)
    }
}

private struct ToastLayer: ViewModifier {
    @Environment(AppModel.self) private var app
    let isEnabled: Bool

    func body(content: Content) -> some View {
        content.overlay(alignment: .bottom) {
            if isEnabled, let toast = app.toast {
                Text(toast)
                    .type(14.5)
                    .foregroundStyle(Theme.text)
                    .multilineTextAlignment(.center)
                    .padding(.horizontal, 16)
                    .padding(.vertical, 11)
                    .floating(radius: 13)
                    .padding(.horizontal, 24)
                    .padding(.bottom, 78)
                    .transition(.opacity)
                    .allowsHitTesting(false)
                    .onAppear { AccessibilityNotification.Announcement(toast).post() }
                    .id(toast)
            }
        }
        .animation(.easeOut(duration: 0.18), value: app.toast)
    }
}

extension View {
    func floating(radius: CGFloat) -> some View { modifier(FloatingPanel(radius: radius)) }

    func toast(isEnabled: Bool = true) -> some View { modifier(ToastLayer(isEnabled: isEnabled)) }
}
