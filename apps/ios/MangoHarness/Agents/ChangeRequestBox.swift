import HarnessProtocol
import SwiftUI

struct ChangeRequest: Equatable {
    let agent: String
    let gate: String?
    var note = ""
}

struct ChangeRequestBox: View {
    @Environment(AppModel.self) private var app
    let agent: Agents.Agent
    @State private var isSending = false
    @FocusState private var isTyping: Bool

    var body: some View {
        let note = Binding {
            app.changeRequest?.note ?? ""
        } set: {
            app.changeRequest?.note = $0
        }
        VStack(alignment: .leading, spacing: 6) {
            TextField(
                "What should change", text: note,
                prompt: Text("What should change").foregroundStyle(Theme.muted), axis: .vertical
            )
            .type(16)
            .foregroundStyle(Theme.text)
            .lineLimit(1...6)
            .focused($isTyping)
            .padding(.trailing, 8)
            HStack(spacing: 0) {
                Button("× Cancel") { app.changeRequest = nil }
                    .buttonStyle(.plain)
                    .type(14.5)
                    .foregroundStyle(Theme.text3)
                    .frame(minHeight: 44)
                    .accessibilityLabel("Cancel")
                Spacer(minLength: 8)
                Text("Send to \(agent.name)").type(13.5).foregroundStyle(Theme.muted)
                    .padding(.trailing, 14)
                Button(action: send) {
                    Icon("send", 18)
                        .foregroundStyle(.white)
                        .frame(width: 40, height: 40)
                        .background(Theme.blueButton, in: .circle)
                        .contentShape(.circle.inset(by: -4))
                }
                .buttonStyle(.plain)
                .disabled(isSending)
                .accessibilityLabel("Send changes to \(agent.name)")
            }
        }
        .padding(.top, 13)
        .padding(.leading, 16)
        .padding([.trailing, .bottom], 8)
        .floating(radius: 22)
        .padding(.horizontal, 10)
        .padding(.bottom, 10)
        .onAppear { isTyping = true }
    }

    private func send() {
        guard let request = app.changeRequest else { return }
        let note = request.note.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !note.isEmpty else { return }
        isSending = true
        Task {
            let sent = await app.attempt(
                .agents(.requestChanges(agent: agent.id, gate: request.gate, note: note)),
                done: "Changes sent to \(agent.name)")
            if sent {
                if app.changeRequest?.agent == agent.id { app.changeRequest = nil }
                app.leave(agent: agent.id)
            }
            isSending = false
        }
    }
}
