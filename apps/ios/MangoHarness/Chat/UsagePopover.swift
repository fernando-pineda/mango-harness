import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

struct UsagePopover: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client

    var body: some View {
        let providers = client.workspace.providers.deduplicated
        ZStack(alignment: .top) {
            Color.clear
                .contentShape(.rect)
                .onTapGesture { app.chat.isUsageOpen = false }
                .accessibilityLabel("Close provider usage")
                .accessibilityAddTraits(.isButton)
            VStack(spacing: 0) {
                HStack(alignment: .firstTextBaseline) {
                    Text("Usage").type(16, .bold).foregroundStyle(Theme.text)
                    Spacer()
                    Text("Providers · current window").type(13).foregroundStyle(Theme.muted)
                }
                .padding(.horizontal, 10)
                .padding(.top, 8)
                .padding(.bottom, 6)
                ForEach(providers) { provider in
                    if provider.id != providers.first?.id { Hairline().padding(.horizontal, 10) }
                    UsageRow(provider: provider)
                }
            }
            .padding(8)
            .floating(radius: 16)
            .padding(.horizontal, 12)
            .padding(.top, 48)
        }
        .transition(.opacity)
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
                let pct = min(max(entry.usedPct, 0), 100)
                VStack(alignment: .leading, spacing: 4) {
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
                        localizedWindowLabel(entry.label, fallback: entry.window)
                            .type(12.5, .medium)
                            .foregroundStyle(Theme.text2)
                        if let reset = entry.resetsAt,
                            let left = Moment.left(until: reset, now: now)
                        {
                            Text(verbatim: "·").type(12).foregroundStyle(Theme.muted)
                            Text("resets in \(left)").type(12).foregroundStyle(Theme.muted)
                        }
                        Spacer(minLength: 4)
                        Text("\(pct)% used").mono(11.5).foregroundStyle(Theme.text3)
                    }
                    .lineLimit(1)
                    GeometryReader { geo in
                        ZStack(alignment: .leading) {
                            Capsule().fill(Theme.line)
                            Capsule()
                                .fill(Theme.provider(Providers.canonicalId(providerId)))
                                .frame(width: geo.size.width * CGFloat(pct) / 100)
                        }
                    }
                    .frame(height: 5)
                }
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
                        .type(15.5, .semibold)
                        .foregroundStyle(Theme.text)
                        Spacer()
                        if let usage = provider.usage {
                            Text("\(usage.usedPct)% used").mono(12.5).foregroundStyle(Theme.text2)
                        }
                    }
                    if provider.usage == nil {
                        Ticking(every: 60) { now in
                            provider.windowNote(now: now).type(13).foregroundStyle(Theme.muted)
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
        .padding(.horizontal, 10)
        .padding(.vertical, 9)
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
