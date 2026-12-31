import HarnessPresentation
import SwiftUI

/// BoardUI `effort_slider` ported from `apps/desktop/src/ui/effort.rs`.
/// Discrete stepped slider with 27pt track, vertical 3×13 ticks, and draggable/tappable 21×27 thumb.
struct BoardEffortSlider: View {
    let levels: [String]
    let selected: String
    let onSelect: (String) -> Void

    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    private let thumbWidth: CGFloat = 21
    private let trackHeight: CGFloat = 27
    private let tickInset: CGFloat = 9

    private var activeIndex: Int {
        levels.firstIndex { $0.caseInsensitiveCompare(selected) == .orderedSame }
            ?? max((levels.count - 1) / 2, 0)
    }

    private var currentLevel: String {
        levels.indices.contains(activeIndex) ? levels[activeIndex] : selected
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 5) {
                Text("Effort")
                    .boardFont(.bodyMedium)
                    .foregroundStyle(Board.textSecondary)
                effortText(currentLevel)
                    .boardFont(.bodyMedium)
                    .foregroundStyle(Board.textPrimary)
            }

            HStack {
                Text("Faster")
                    .boardFont(.body2Medium)
                    .foregroundStyle(Board.textSecondary)
                Spacer(minLength: 0)
                Text("Smarter")
                    .boardFont(.body2Medium)
                    .foregroundStyle(Board.textSecondary)
            }

            GeometryReader { geo in
                let width = max(geo.size.width, thumbWidth)
                let count = max(levels.count, 1)
                let last = max(count - 1, 0)
                let fraction = last == 0 ? 1.0 : CGFloat(activeIndex) / CGFloat(last)
                let travel = max(width - thumbWidth, 0)
                let thumbX = fraction * travel
                let fillWidth = thumbX + thumbWidth

                ZStack(alignment: .leading) {
                    RoundedRectangle(cornerRadius: 8)
                        .fill(Board.backgroundSecondaryDefault)

                    RoundedRectangle(cornerRadius: 8)
                        .fill(Board.backgroundTertiaryHover)
                        .frame(width: fillWidth, height: trackHeight)

                    HStack(spacing: 0) {
                        if count == 1 { Spacer(minLength: 0) }
                        ForEach(0..<count, id: \.self) { index in
                            if index > 0 { Spacer(minLength: 0) }
                            RoundedRectangle(cornerRadius: 2)
                                .fill(Board.foregroundIconTertiary)
                                .opacity(index > activeIndex ? 0.3 : 1.0)
                                .frame(width: 3, height: 13)
                        }
                    }
                    .padding(.horizontal, tickInset)

                    RoundedRectangle(cornerRadius: 7)
                        .fill(Board.backgroundPrimaryDefault)
                        .overlay {
                            RoundedRectangle(cornerRadius: 7)
                                .strokeBorder(Board.borderCheckboxDefault, lineWidth: 1)
                        }
                        .boardShadow(.xs)
                        .frame(width: thumbWidth, height: trackHeight)
                        .offset(x: thumbX)
                }
                .clipShape(.rect(cornerRadius: 8))
                .animation(reduceMotion ? nil : Board.Anim.slide, value: activeIndex)
                .contentShape(.rect.inset(by: -8))
                .onTapGesture { location in
                    let index = stepIndex(forX: location.x, width: width, count: count)
                    if levels.indices.contains(index), index != activeIndex {
                        onSelect(levels[index])
                    }
                }
                .gesture(
                    DragGesture(minimumDistance: 8)
                        .onChanged { value in
                            guard abs(value.translation.width) >= abs(value.translation.height)
                            else { return }
                            let index = stepIndex(forX: value.location.x, width: width, count: count)
                            if levels.indices.contains(index), index != activeIndex {
                                onSelect(levels[index])
                            }
                        }
                )
            }
            .frame(height: trackHeight)
            .accessibilityElement()
            .accessibilityLabel("Effort")
            .accessibilityValue(effortText(currentLevel))
            .accessibilityAdjustableAction { direction in
                switch direction {
                case .increment:
                    let next = min(activeIndex + 1, max(levels.count - 1, 0))
                    if levels.indices.contains(next) { onSelect(levels[next]) }
                case .decrement:
                    let next = max(activeIndex - 1, 0)
                    if levels.indices.contains(next) { onSelect(levels[next]) }
                @unknown default:
                    break
                }
            }
        }
    }

    private func stepIndex(forX x: CGFloat, width: CGFloat, count: Int) -> Int {
        guard count > 1 else { return 0 }
        let span = max(width - thumbWidth, 1)
        let frac = min(max((x - thumbWidth * 0.5) / span, 0), 1)
        return Int((frac * CGFloat(count - 1)).rounded())
    }
}
