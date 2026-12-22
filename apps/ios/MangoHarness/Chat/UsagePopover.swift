import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

struct UsagePopover: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client

    var body: some View {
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
                ForEach(client.workspace.providers.providers) { UsageRow(provider: $0) }
            }
            .padding(8)
            .floating(radius: 16)
            .padding(.horizontal, 12)
            .padding(.top, 48)
        }
        .transition(.opacity)
    }
}

private struct UsageRow: View {
    let provider: Providers.Provider

    var body: some View {
        HStack(spacing: 13) {
            UsageRing(provider: provider, size: 36)
            VStack(alignment: .leading, spacing: 1) {
                HStack(alignment: .firstTextBaseline) {
                    Text(provider.id).type(16, .medium).foregroundStyle(Theme.text)
                    Spacer()
                    if let usage = provider.usage {
                        Text("\(usage.usedPct)% used").mono(13).foregroundStyle(Theme.text2)
                    }
                }
                Ticking(every: 60) { now in
                    provider.windowNote(now: now).type(13.5).foregroundStyle(Theme.muted)
                }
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
        let window =
            usage.window == "month" ? Text("Monthly window") : Text("\(usage.window) window")
        guard let reset = usage.resetsAt, let left = Moment.left(until: reset, now: now) else {
            return window
        }
        return Text("\(window) · resets in \(left)")
    }
}
