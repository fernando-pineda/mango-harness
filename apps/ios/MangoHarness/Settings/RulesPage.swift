import HarnessProtocol
import HarnessSync
import SwiftUI

struct RulesPage: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @State private var draft: Settings.Rules?

    var body: some View {
        let saved = client.workspace.settings.rules
        let rules = Binding {
            draft ?? saved
        } set: {
            draft = $0
        }
        SettingsScaffold(title: Text("Rules")) {
            Button("Save") {
                Task {
                    let command = Command.settings(.setRules(rules.wrappedValue))
                    if await app.attempt(command, done: "Changes saved") { draft = nil }
                }
            }
            .buttonStyle(SaveButtonStyle())
        } content: {
            VStack(alignment: .leading, spacing: 16) {
                VStack(alignment: .leading, spacing: 4) {
                    ToggleRow(title: "Override local setup", isOn: rules.overrideLocalSetup)
                    Help(
                        text:
                            "Mango Harness is the single source of truth: ignore local dotfiles, CLAUDE.md and AGENTS.md when launching providers."
                    )
                }
                AreaField(label: "Work rules", text: rules.text, isCode: true)
                VStack(alignment: .leading, spacing: 10) {
                    VStack(alignment: .leading, spacing: 4) {
                        ToggleRow(title: "Auto-compaction", isOn: rules.autoCompact)
                        Help(text: "Compacts the context when it reaches the threshold.")
                    }
                    ThresholdPicker(threshold: rules.compactThresholdPct)
                        .disabled(!rules.wrappedValue.autoCompact)
                }
                Text(
                    "The only context the Chief gets under the hood; the daemon only relays and stores sessions."
                )
                .type(13.5)
                .lineSpacing(3)
                .foregroundStyle(Theme.muted)
                .padding(.leading, 14)
                .overlay(alignment: .leading) {
                    Rectangle().fill(Theme.lineStrong).frame(width: 2)
                }
            }
            .padding(.top, 14)
        }
    }
}

private struct ThresholdPicker: View {
    @Binding var threshold: Int

    var body: some View {
        BoardSegmentedControl(
            label: "Auto-compaction",
            options: [70, 75, 80, 85, 90],
            selection: threshold,
            title: { Text(verbatim: "\($0)%") }
        ) { threshold = $0 }
    }
}
