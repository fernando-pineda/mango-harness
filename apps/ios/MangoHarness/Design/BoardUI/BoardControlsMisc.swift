import HarnessPresentation
import SwiftUI

/// BoardUI `chip` ported from `apps/desktop/src/ui/chip.rs`.
struct BoardChip: View {
    let text: String
    var color: BoardChipColor = .neutral
    var isMono: Bool = false

    private var colors: (fill: Color, ink: Color) {
        switch color {
        case .neutral: (Board.backgroundTertiaryDefault, Board.textSecondary)
        case .lime: (Board.statusLimeBackground, Board.statusLimeText)
        case .yellow: (Board.statusYellowBackground, Board.statusYellowText)
        case .rose: (Board.statusRoseBackground, Board.statusRoseText)
        case .blue: (Board.statusBlueBackground, Board.statusBlueText)
        }
    }

    var body: some View {
        let pair = colors
        Text(verbatim: text)
            .boardFont(.caption1Medium, mono: isMono)
            .foregroundStyle(pair.ink)
            .lineLimit(1)
            .padding(.horizontal, 6)
            .frame(height: 24)
            .background(pair.fill, in: .rect(cornerRadius: 6))
    }
}

/// BoardUI `chip_button` ported from `apps/desktop/src/ui/chip.rs`.
struct BoardChipButton<Content: View>: View {
    var active: Bool = false
    let action: () -> Void
    @ViewBuilder let content: Content

    var body: some View {
        Button(action: action) {
            HStack(spacing: 4) {
                content
            }
            .padding(.horizontal, 6)
            .frame(height: 24)
            .background(
                active ? Board.backgroundTertiaryHover : Board.backgroundTertiaryDefault,
                in: .rect(cornerRadius: 6)
            )
            .contentShape(.rect.inset(by: -10))
        }
        .buttonStyle(.plain)
    }
}

/// BoardUI `status_dot` ported from `apps/desktop/src/ui/status_dot.rs`.
struct BoardStatusDot: View {
    let tone: BoardDotTone
    var size: CGFloat = 6

    var color: Color {
        switch tone {
        case .gray: Board.backgroundQuaternaryHover
        case .green: Board.statusDotGreen
        case .yellow: Board.statusDotYellow
        case .blue: Board.accent500
        case .red: Board.statusDotRed
        }
    }

    var body: some View {
        Circle()
            .fill(color)
            .frame(width: size, height: size)
            .accessibilityHidden(true)
    }
}

/// BoardUI `kbd` ported from `apps/desktop/src/ui/kbd.rs`.
struct BoardKbd: View {
    let keys: String

    var body: some View {
        Text(verbatim: keys)
            .font(.geist(12, .semibold))
            .foregroundStyle(Board.kbdForeground)
            .padding(.horizontal, 4)
            .padding(.vertical, 2)
            .background(Board.kbdBackground, in: .rect(cornerRadius: 10))
    }
}

/// BoardUI `breadcrumb` ported from `apps/desktop/src/ui/breadcrumb.rs`.
struct BoardBreadcrumb: View {
    struct Item: Identifiable {
        let id = UUID()
        let title: LocalizedStringKey
        let action: (() -> Void)?
    }

    let items: [Item]

    var body: some View {
        HStack(spacing: 8) {
            ForEach(Array(items.enumerated()), id: \.element.id) { index, item in
                if index > 0 {
                    Icon("chevron-right", 12)
                        .foregroundStyle(Board.textTertiary)
                }
                if let action = item.action {
                    Button(action: action) {
                        Text(item.title)
                            .boardFont(.caption1Medium)
                            .foregroundStyle(Board.textTertiary)
                            .padding(.horizontal, 4)
                            .padding(.vertical, 2)
                            .contentShape(.rect.inset(by: -10))
                    }
                    .buttonStyle(.plain)
                } else {
                    Text(item.title)
                        .boardFont(.caption1Medium)
                        .foregroundStyle(Board.textSecondary)
                        .accessibilityAddTraits(.isHeader)
                }
            }
        }
    }
}

/// BoardUI `hairline` ported from `apps/desktop/src/ui/surface.rs`.
struct BoardHairline: View {
    var body: some View {
        Rectangle()
            .fill(Board.separatorBorder)
            .frame(height: 1)
            .accessibilityHidden(true)
    }
}

/// BoardUI `skeleton` ported from `apps/desktop/src/ui/skeleton.rs`.
/// Renders a smooth sweeping sheen when visible; stays static with Reduce Motion.
struct BoardSkeleton: View {
    var radius: CGFloat = 12
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.frozenNow) private var frozenNow
    @State private var phase: CGFloat = -1

    var body: some View {
        RoundedRectangle(cornerRadius: radius)
            .fill(Board.textPrimary.opacity(0.08))
            .overlay {
                if !reduceMotion && frozenNow == nil {
                    GeometryReader { geo in
                        let width = max(geo.size.width * 1.4, 240)
                        LinearGradient(
                            stops: [
                                .init(color: .clear, location: 0.0),
                                .init(color: Board.skeletonSheen.opacity(0.35), location: 0.35),
                                .init(color: Board.skeletonSheen, location: 0.5),
                                .init(color: Board.skeletonSheen.opacity(0.35), location: 0.65),
                                .init(color: .clear, location: 1.0),
                            ],
                            startPoint: .leading,
                            endPoint: .trailing
                        )
                        .frame(width: width)
                        .offset(x: phase * (geo.size.width + width))
                    }
                    .onAppear {
                        phase = -1
                        withAnimation(
                            .linear(duration: BoardMotion.skeletonSweepDuration)
                                .repeatForever(autoreverses: false)
                        ) {
                            phase = 1
                        }
                    }
                }
            }
            .clipShape(.rect(cornerRadius: radius))
            .accessibilityHidden(true)
    }
}

struct BoardSkeletonText: View {
    var width: CGFloat? = nil
    var height: CGFloat = 14

    var body: some View {
        BoardSkeleton(radius: 6)
            .frame(width: width, height: height)
    }
}

struct BoardSkeletonCircle: View {
    let size: CGFloat

    var body: some View {
        BoardSkeleton(radius: size / 2)
            .frame(width: size, height: size)
    }
}
