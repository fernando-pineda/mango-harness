import HarnessPresentation
import SwiftUI

/// Desktop-parity progress glyphs and pills ported from `apps/desktop/src/ui/progress.rs`.
struct BoardProgressRingGlyph: View {
    let fraction: Double
    var size: CGFloat = 14
    var lineWidth: CGFloat = 2.2

    var body: some View {
        let clamped = min(max(fraction, 0), 1)
        ZStack {
            Circle()
                .stroke(Theme.ringTrack, lineWidth: lineWidth)
            if clamped > 0.01 {
                Circle()
                    .trim(from: 0, to: clamped)
                    .stroke(
                        Theme.ringFill,
                        style: StrokeStyle(lineWidth: lineWidth, lineCap: .round)
                    )
                    .rotationEffect(.degrees(-90))
            }
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}

struct BoardCompletedCheckGlyph: View {
    var size: CGFloat = 14

    var body: some View {
        ZStack {
            Circle()
                .fill(Theme.doneFill)
            Canvas(
                renderer: Self.makeRenderer(
                    color: Theme.doneInk, lineWidth: max(size * 0.11, 1.2)))
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }

    nonisolated private static func makeRenderer(
        color: Color, lineWidth: CGFloat
    ) -> (inout GraphicsContext, CGSize) -> Void {
        { context, canvasSize in
            var path = Path()
            path.move(to: CGPoint(x: canvasSize.width * 0.29, y: canvasSize.height * 0.52))
            path.addLine(to: CGPoint(x: canvasSize.width * 0.42, y: canvasSize.height * 0.65))
            path.addLine(to: CGPoint(x: canvasSize.width * 0.72, y: canvasSize.height * 0.36))
            context.stroke(
                path,
                with: .color(color),
                style: StrokeStyle(
                    lineWidth: lineWidth, lineCap: .round, lineJoin: .round)
            )
        }
    }
}

struct BoardPendingCircleGlyph: View {
    var size: CGFloat = 15

    var body: some View {
        Circle()
            .stroke(
                Theme.pendingStroke,
                style: StrokeStyle(lineWidth: 1.2, lineCap: .round, dash: [2.5, 2.5])
            )
            .frame(width: size, height: size)
            .accessibilityHidden(true)
    }
}

struct BoardUsingBrowserPill: View {
    let label: LocalizedStringKey
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 4.5) {
                Image(systemName: "globe")
                    .font(.system(size: 11.5, weight: .medium))
                Text(label)
                    .font(.geist(11.5, .medium))
                    .lineLimit(1)
            }
            .fixedSize()
            .foregroundStyle(Theme.browserInk)
            .padding(.horizontal, 8)
            .frame(height: 24)
            .background(Theme.browserBg, in: .capsule)
            .contentShape(.capsule.inset(by: -8))
        }
        .buttonStyle(.plain)
    }
}
