import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

struct UsagePopover: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    var alignment: Alignment = .top
    var edgeInset: CGFloat = 50
    var onClose: (() -> Void)? = nil

    var body: some View {
        let providers = client.workspace.providers.deduplicated
        let isBottom = alignment == .bottom
        ZStack(alignment: alignment) {
            Color.clear
                .contentShape(.rect)
                .onTapGesture {
                    if let onClose {
                        onClose()
                    } else {
                        app.chat.isUsageOpen = false
                    }
                }
                .accessibilityLabel("Close provider usage")
                .accessibilityAddTraits(.isButton)
            BoardPopoverSurface(radius: 20, padding: 14, spacing: 0) {
                HStack(alignment: .firstTextBaseline) {
                    Text("Usage")
                        .boardFont(.headlineMedium)
                        .foregroundStyle(Board.textPrimary)
                    Spacer()
                    Text("Providers · current window")
                        .boardFont(.caption1Regular)
                        .foregroundStyle(Board.textSecondary)
                }
                .padding(.horizontal, 4)
                .padding(.bottom, 8)
                ForEach(providers) { provider in
                    if provider.id != providers.first?.id { BoardHairline() }
                    UsageRow(provider: provider)
                }
            }
            .padding(.horizontal, 12)
            .padding(isBottom ? .bottom : .top, edgeInset)
        }
        .boardPopoverTransition(anchor: isBottom ? .bottom : .top)
    }
}

struct UsageWindowBars: View {
    let providerId: String
    let usage: Providers.Usage
    let now: Int

    private var windows: [Providers.UsageWindow] {
        if usage.windows.isEmpty {
            return [
                Providers.UsageWindow(
                    label: "", usedPct: usage.usedPct, window: usage.window,
                    resetsAt: usage.resetsAt)
            ]
        }
        return usage.windows
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(windows.indices, id: \.self) { index in
                let entry = windows[index]
                let reset: Text? =
                    entry.resetsAt.flatMap { Moment.left(until: $0, now: now) }.map { left in
                        Text("resets in \(left)")
                    }
                BoardUsageWindowBar(
                    providerId: providerId,
                    label: localizedWindowLabel(entry.label, fallback: entry.window),
                    reset: reset,
                    usedPct: entry.usedPct
                )
            }
        }
    }
}

private struct UsageRow: View {
    let provider: Providers.Provider

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 12) {
                UsageRing(provider: provider, size: 32)
                VStack(alignment: .leading, spacing: 1) {
                    HStack(alignment: .firstTextBaseline) {
                        Text(
                            verbatim: provider.label.isEmpty
                                ? Providers.displayLabel(for: provider.id)
                                : Providers.displayLabel(for: provider.label)
                        )
                        .boardFont(.bodyMedium)
                        .foregroundStyle(Board.textPrimary)
                        Spacer()
                        if let usage = provider.usage {
                            Text("\(usage.usedPct)% used")
                                .boardFont(.body2Medium)
                                .foregroundStyle(Board.textSecondary)
                        }
                    }
                    if provider.usage == nil {
                        Ticking(every: 60) { now in
                            provider.windowNote(now: now)
                                .boardFont(.body2Regular)
                                .foregroundStyle(Board.textSecondary)
                        }
                    }
                }
            }
            if let usage = provider.usage {
                Ticking(every: 60) { now in
                    UsageWindowBars(providerId: provider.id, usage: usage, now: now)
                }
                .padding(.leading, 44)
            }
        }
        .padding(.horizontal, 4)
        .padding(.vertical, 10)
        .accessibilityElement(children: .combine)
    }
}

extension Providers.Provider {
    func windowNote(now: Int) -> Text {
        guard let usage else {
            return Text(available ? "No usage data" : "Not available")
        }
        let window = localizedWindowLabel("", fallback: usage.window)
        guard let reset = usage.resetsAt, let left = Moment.left(until: reset, now: now) else {
            return window
        }
        return Text("\(window) · resets in \(left)")
    }
}
