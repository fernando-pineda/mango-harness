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
        SettingsScaffold(title: Text("Rules and skill")) {
            Button("Save") {
                Task {
                    let command = Command.settings(.setRules(rules.wrappedValue))
                    if await app.attempt(command, done: "Changes saved") { draft = nil }
                }
            }
            .buttonStyle(SaveButtonStyle())
        } content: {
            VStack(alignment: .leading, spacing: 16) {
                AreaField(label: "Work rules", text: rules.text, isCode: true)
                VStack(alignment: .leading, spacing: 10) {
                    ToggleRow(title: "Main skill", isOn: rules.skillEnabled)
                    SkillPath(path: rules.skillPath)
                }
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

private struct SkillPath: View {
    @Binding var path: String

    var body: some View {
        TextField("Skill path", text: $path, prompt: Text(verbatim: ""))
            .mono(14)
            .foregroundStyle(Theme.text)
            .autocorrectionDisabled()
            .textInputAutocapitalization(.never)
            .padding(.horizontal, 13)
            .frame(minHeight: 46)
            .modifier(FieldBox(radius: 12))
    }
}

private struct ThresholdPicker: View {
    @Binding var threshold: Int

    var body: some View {
        HStack(spacing: 7) {
            ForEach([70, 75, 80, 85, 90], id: \.self) { value in
                let isOn = value == threshold
                Button {
                    threshold = value
                } label: {
                    Text(verbatim: "\(value)%")
                        .type(15, isOn ? .semibold : .medium)
                        .foregroundStyle(isOn ? Theme.text : Theme.text2)
                        .frame(maxWidth: .infinity, minHeight: 42)
                        .background(isOn ? Theme.selected : .clear, in: .rect(cornerRadius: 11))
                        .overlay {
                            RoundedRectangle(cornerRadius: 11)
                                .strokeBorder(isOn ? Theme.lineStrong : Theme.line)
                        }
                        .contentShape(.rect.inset(by: -1))
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(isOn ? .isSelected : [])
            }
        }
    }
}
