import HarnessPresentation
import HarnessProtocol
import SwiftUI

/// Desktop-parity provider usage ring ported from `apps/desktop/src/ui/usage.rs`.
struct UsageRing: View {
    let provider: Providers.Provider
    let size: CGFloat

    private var used: Double { Double(min(max(provider.usage?.usedPct ?? 0, 0), 100)) / 100.0 }

    var body: some View {
        let lineWidth = CGFloat(ProviderLogo.ringStrokeWidth(for: Double(size)))
        let logoSize = CGFloat(ProviderLogo.ringLogoSize(for: Double(size)))
        let stroke = StrokeStyle(lineWidth: lineWidth, lineCap: .round)
        let ringSide = max(size - lineWidth, 4)

        ZStack {
            Circle()
                .stroke(Board.borderButtonDefault, lineWidth: lineWidth)
                .frame(width: ringSide, height: ringSide)
            if used > 0 {
                Circle()
                    .trim(from: 0, to: used)
                    .stroke(Theme.provider(provider.id), style: stroke)
                    .rotationEffect(.degrees(-90))
                    .frame(width: ringSide, height: ringSide)
            }
            ProviderBadge(providerId: provider.id, size: logoSize)
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}
