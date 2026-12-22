import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

struct Composer: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @FocusState.Binding var focus: ChatField?
    @State private var isSending = false

    var body: some View {
        let chat = app.chat
        VStack(alignment: .leading, spacing: 5) {
            if chat.recorder.isRecording {
                RecordingBar(recorder: chat.recorder, onSend: sendRecording)
            } else {
                if let editing = chat.editing {
                    EditingLine(editing: editing) { chat.stopEditing() }
                }
                field
                toolbar
            }
        }
        .padding(.top, 13)
        .padding(.leading, 16)
        .padding([.trailing, .bottom], 8)
        .background(Theme.composer, in: .rect(cornerRadius: 24))
        .overlay {
            RoundedRectangle(cornerRadius: 24)
                .strokeBorder(isActive ? Theme.lineStrong : Theme.composerBorder)
        }
        .background {
            if isActive {
                RoundedRectangle(cornerRadius: 28).fill(Theme.focusRing).padding(-4)
            }
        }
        .disabled(client.isReadOnly)
    }

    private var isActive: Bool { focus == .message || app.chat.recorder.isRecording }

    private var field: some View {
        @Bindable var chat = app.chat
        let prompt: LocalizedStringKey = "Talk to Mango Harness or type #"
        return TextField(
            prompt, text: $chat.draft, prompt: Text(prompt).foregroundStyle(Theme.muted),
            axis: .vertical
        )
        .type(16)
        .foregroundStyle(Theme.text)
        .lineLimit(1...7)
        .focused($focus, equals: .message)
        .disabled(isSending)
        .frame(minHeight: 24)
        .padding(.trailing, 8)
        .onChange(of: chat.draft) { old, _ in chat.draftChanged(from: old) }
    }

    private var toolbar: some View {
        HStack(spacing: 0) {
            IconButton(icon: "plus", label: "Insert a project #", size: 18, width: 40) {
                app.chat.startTag()
                focus = .message
            }
            .padding(.leading, -11)
            Text("auto-route").type(13.5).foregroundStyle(Theme.muted).padding(.leading, 1)
            Spacer(minLength: 0)
            MicButton(recorder: app.chat.recorder) { focus = nil }
            Button(action: send) {
                Icon("send", 18)
                    .foregroundStyle(.white)
                    .frame(width: 40, height: 40)
                    .background(Theme.blueButton, in: .circle)
                    .contentShape(.circle.inset(by: -4))
            }
            .buttonStyle(.plain)
            .disabled(isSending)
            .accessibilityLabel("Send message")
        }
        .frame(height: 40)
    }

    private func send() {
        let chat = app.chat
        let text = chat.draft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else {
            focus = .message
            return
        }
        var replyTo: String?
        switch chat.editing {
        case .edit(let quote): return edit(quote, text)
        case .reply(let quote): replyTo = quote.id
        case nil: break
        }
        app.say(.text(text), replyTo: replyTo)
        chat.clear()
    }

    private func edit(_ quote: ChatModel.Quote, _ text: String) {
        isSending = true
        Task {
            let isDone = await app.attempt(.chat(.edit(id: quote.id, text: text)))
            if isDone, app.chat.editing == .edit(quote) { app.chat.stopEditing() }
            isSending = false
        }
    }

    private func sendRecording() {
        var replyTo: String?
        if case .reply(let quote) = app.chat.editing { replyTo = quote.id }
        do {
            guard let audio = try app.chat.recorder.finish() else { return }
            app.say(audio, replyTo: replyTo)
            app.chat.stopEditing()
        } catch {
            app.notify("Could not read the recording.")
        }
    }
}

private struct EditingLine: View {
    let editing: ChatModel.Editing
    let onCancel: () -> Void

    private var parts: (icon: String, title: LocalizedStringKey, text: String) {
        switch editing {
        case .reply(let quote): ("reply", "Reply", quote.text)
        case .edit(let quote): ("edit", "Edit", quote.text)
        }
    }

    var body: some View {
        HStack(spacing: 7) {
            Icon(parts.icon, 14).foregroundStyle(Theme.muted)
            Text(parts.title).type(13, .semibold).foregroundStyle(Theme.text2)
            Text(parts.text).type(13).foregroundStyle(Theme.muted).lineLimit(1)
            Spacer(minLength: 0)
            IconButton(icon: "close", label: "Cancel", size: 14, action: onCancel)
        }
        .frame(height: 26)
    }
}
