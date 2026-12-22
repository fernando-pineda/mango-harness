import HarnessProtocol
import SwiftUI

struct UsageRing: View {
    let provider: Providers.Provider
    let size: CGFloat

    private var used: Double { Double(provider.usage?.usedPct ?? 0) / 100 }

    var body: some View {
        let unit = size / 24
        let stroke = StrokeStyle(lineWidth: 2.3 * unit, lineCap: .round)
        ZStack {
            Circle().stroke(Theme.lineStrong, lineWidth: 2.3 * unit)
            Circle().trim(from: 0, to: used)
                .stroke(Theme.provider(provider.id), style: stroke)
                .rotationEffect(.degrees(-90))
        }
        .frame(width: 17.2 * unit, height: 17.2 * unit)
        .frame(width: size, height: size)
        .overlay {
            Text(provider.id.prefix(1).uppercased())
                .font(.geist(fixed: size > 30 ? 11 : 8, .bold))
                .foregroundStyle(Theme.text3)
        }
        .accessibilityHidden(true)
    }
}
