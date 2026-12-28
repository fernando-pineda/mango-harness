import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

struct WatchersIndicator: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client

    private var runningCount: Int {
        client.workspace.connectors.watchers.count {
            $0.enabled && ($0.status == .evaluating || $0.status == .debouncing)
        }
    }

    var body: some View {
        let isOpen = app.chat.isWatchersOpen
        Button {
            app.chat.isWatchersOpen.toggle()
            if app.chat.isWatchersOpen {
                app.chat.isLearningOpen = false
                app.chat.isPickerOpen = false
                app.chat.isSubagentsOpen = false
            }
        } label: {
            HStack(spacing: 5) {
                Image(systemName: "clock")
                    .font(.system(size: 12.5, weight: .medium))
                    .foregroundStyle(isOpen || runningCount > 0 ? Board.textPrimary : Board.textSecondary)
                Text("Watchers")
                    .boardFont(.body2Medium)
                    .foregroundStyle(isOpen || runningCount > 0 ? Board.textPrimary : Board.textSecondary)
                if runningCount > 0 {
                    BoardStatusDot(tone: .blue, size: 5)
                }
            }
            .padding(.horizontal, 9)
            .frame(minHeight: 30)
            .background(isOpen ? Board.backgroundPrimaryHover : .clear, in: .capsule)
            .contentShape(.capsule.inset(by: -5))
        }
        .buttonStyle(.plain)
        .accessibilityLabel(
            runningCount > 0
                ? "Watchers, \(runningCount) active"
                : "Watchers")
    }
}

struct WatchersPopover: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client

    private var running: [Connectors.Watcher] {
        client.workspace.connectors.watchers.filter {
            $0.enabled && ($0.status == .evaluating || $0.status == .debouncing)
        }
    }

    var body: some View {
        BoardPopoverSurface(radius: 20, padding: 14, spacing: 0) {
            HStack(spacing: 8) {
                Image(systemName: "clock")
                    .font(.system(size: 14, weight: .medium))
                    .foregroundStyle(Board.foregroundIconSecondary)
                Text("Watchers")
                    .boardFont(.headlineMedium)
                    .foregroundStyle(Board.textPrimary)
                Spacer(minLength: 0)
                Button("Manage") {
                    app.chat.isWatchersOpen = false
                    app.connectorsTab = 1
                    app.settingsPath = [.connectors]
                    app.sheet = .settings
                }
                .buttonStyle(BoardLinkButtonStyle(kind: .primary, size: .small))
                BoardCloseButton(size: .xs, label: "Close watchers") {
                    app.chat.isWatchersOpen = false
                }
            }

            BoardHairline().padding(.vertical, 10)

            if running.isEmpty {
                HStack(spacing: 8) {
                    Image(systemName: "clock")
                        .font(.system(size: 13.5))
                        .foregroundStyle(Board.foregroundIconTertiary)
                    Text("No watchers running right now.")
                        .boardFont(.bodyRegular)
                        .foregroundStyle(Board.textSecondary)
                }
                .padding(.vertical, 4)
            } else {
                VStack(spacing: 0) {
                    ForEach(running) { watcher in
                        if watcher.id != running.first?.id { BoardHairline() }
                        HStack(spacing: 10) {
                            ProviderBadge(providerId: watcher.provider, size: 16)
                            VStack(alignment: .leading, spacing: 2) {
                                Text(verbatim: watcher.name)
                                    .boardFont(.bodyMedium)
                                    .foregroundStyle(Board.textPrimary)
                                    .lineLimit(1)
                                detailView(watcher)
                                    .boardFont(.caption1Regular)
                                    .foregroundStyle(Board.textSecondary)
                                    .lineLimit(1)
                            }
                            Spacer(minLength: 0)
                            BoardStatusDot(tone: .blue)
                        }
                        .padding(.vertical, 8)
                    }
                }
            }
        }
        .boardPopoverTransition(anchor: .bottom)
    }

    private func detailView(_ watcher: Connectors.Watcher) -> Text {
        let info = client.workspace.providers.providers.first {
            Providers.canonicalId($0.id) == Providers.canonicalId(watcher.provider)
        }
        let modelPart: String
        if !watcher.model.trimmingCharacters(in: .whitespaces).isEmpty {
            modelPart = info?.displayName(for: watcher.model) ?? watcher.model
        } else if !watcher.provider.trimmingCharacters(in: .whitespaces).isEmpty {
            modelPart = Providers.displayLabel(for: watcher.provider)
        } else {
            modelPart = watcher.connector
        }
        let effortTrimmed = watcher.effort.trimmingCharacters(in: .whitespaces)
        if effortTrimmed.isEmpty {
            return Text(verbatim: modelPart)
        }
        return Text(verbatim: modelPart) + Text(verbatim: " · ") + Text(effortLabel(effortTrimmed))
    }
}
