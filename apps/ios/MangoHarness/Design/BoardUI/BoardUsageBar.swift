import HarnessPresentation
import SwiftUI

/// BoardUI `usage_window_bar` ported from `apps/desktop/src/ui/usage.rs`.
/// 4pt rounded track (`backgroundSecondaryDefault`), threshold colors (>=90% red, >=70% amber,
/// else provider color), `body2Medium` label + percentage, `caption1Regular` reset hint.
struct BoardUsageWindowBar: View {
    let providerId: String
    let label: Text
    let reset: Text?
    let usedPct: Int

    private var clampedPct: Int { min(max(usedPct, 0), 100) }

    private var barColor: Color {
        if clampedPct >= 90 {
            Theme.red
        } else if clampedPct >= 70 {
            Theme.amber
        } else {
            Theme.provider(providerId)
        }
    }

    private var pctColor: Color {
        if clampedPct >= 90 {
            Board.textDestructive
        } else if clampedPct >= 70 {
            Theme.amber
        } else {
            Board.textPrimary
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                label
                    .boardFont(.body2Medium)
                    .foregroundStyle(Board.textSecondary)
                    .lineLimit(1)
                Spacer(minLength: 4)
                HStack(spacing: 6) {
                    if let reset {
                        reset
                            .boardFont(.caption1Regular)
                            .foregroundStyle(Board.textTertiary)
                            .lineLimit(1)
                            .minimumScaleFactor(0.85)
                    }
                    Text(verbatim: "\(clampedPct)%")
                        .boardFont(.body2Medium)
                        .foregroundStyle(pctColor)
                        .lineLimit(1)
                        .layoutPriority(1)
                }
            }
            GeometryReader { geo in
                ZStack(alignment: .leading) {
                    RoundedRectangle(cornerRadius: 2)
                        .fill(Board.backgroundSecondaryDefault)
                    if clampedPct > 0 {
                        let fillWidth =
                            clampedPct >= 100
                            ? geo.size.width
                            : max(geo.size.width * CGFloat(clampedPct) / 100, 4)
                        RoundedRectangle(cornerRadius: 2)
                            .fill(barColor)
                            .frame(width: fillWidth, height: 4)
                    }
                }
            }
            .frame(height: 4)
            .accessibilityHidden(true)
        }
    }
}
