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
            }
        } label: {
            HStack(spacing: 5) {
                Image(systemName: "clock")
                    .font(.system(size: 12.5, weight: .medium))
                    .foregroundStyle(isOpen || runningCount > 0 ? Theme.text : Theme.text2)
                Text("Watchers")
                    .type(12.5, .medium)
                    .foregroundStyle(isOpen || runningCount > 0 ? Theme.text : Theme.text2)
                if runningCount > 0 {
                    Dot(color: Theme.blue, size: 5)
                }
            }
            .padding(.horizontal, 9)
            .frame(minHeight: 30)
            .background(isOpen ? Theme.hover : .clear, in: .capsule)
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
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 8) {
                Image(systemName: "clock")
                    .font(.system(size: 14, weight: .medium))
                    .foregroundStyle(Theme.text3)
                Text("Watchers").type(16, .bold).foregroundStyle(Theme.text)
                Spacer(minLength: 0)
                Button("Manage") {
                    app.chat.isWatchersOpen = false
                    app.connectorsTab = 1
                    app.settingsPath = [.connectors]
                    app.sheet = .settings
                }
                .buttonStyle(.plain)
                .type(13.5, .medium)
                .foregroundStyle(Theme.blue)
                IconButton(icon: "close", label: "Close watchers", size: 17, width: 34) {
                    app.chat.isWatchersOpen = false
                }
            }
            .padding(.trailing, -6)

            Hairline().padding(.vertical, 6)

            if running.isEmpty {
                HStack(spacing: 8) {
                    Image(systemName: "clock")
                        .font(.system(size: 13.5))
                        .foregroundStyle(Theme.muted)
                    Text("No watchers running right now.")
                        .type(14)
                        .foregroundStyle(Theme.text3)
                }
                .padding(.vertical, 8)
            } else {
                VStack(spacing: 0) {
                    ForEach(running) { watcher in
                        if watcher.id != running.first?.id { Hairline() }
                        HStack(spacing: 10) {
                            ProgressView()
                                .controlSize(.small)
                            VStack(alignment: .leading, spacing: 2) {
                                Text(verbatim: watcher.name)
                                    .type(14.5, .semibold)
                                    .foregroundStyle(Theme.text)
                                    .lineLimit(1)
                                detailView(watcher)
                                    .type(12.5)
                                    .foregroundStyle(Theme.text3)
                                    .lineLimit(1)
                            }
                            Spacer(minLength: 0)
                        }
                        .padding(.vertical, 8)
                    }
                }
            }
        }
        .padding(.horizontal, 14)
        .padding(.top, 6)
        .padding(.bottom, 10)
        .floating(radius: 18)
        .transition(.opacity)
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
