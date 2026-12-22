import HarnessProtocol
import HarnessSync
import SwiftUI

struct ChangeRequestBox: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    let agent: Agents.Agent
    let request: ChangeRequest
    @State private var recorder = Recorder()
    @FocusState private var isTyping: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            if recorder.isRecording {
                RecordingBar(recorder: recorder) {
                    if keepRecording() { send() }
                }
            } else {
                content
                if let problem = request.problem { Failure(text: app.words(for: problem)) }
                if let hold { Text(hold).type(13).foregroundStyle(Theme.amber) }
                toolbar
            }
        }
        .padding(.top, 13)
        .padding(.leading, 16)
        .padding([.trailing, .bottom], 8)
        .floating(radius: 22)
        .padding(.horizontal, 10)
        .padding(.bottom, 10)
        .onAppear { isTyping = request.isBlank }
        .onChange(of: request.problem, initial: true) { _, problem in
            if let problem { announce(app.words(for: problem)) }
        }
        .onChange(of: hold, initial: true) { _, hold in
            if let hold { announce(hold) }
        }
        .onDisappear {
            keepRecording()
            app.save { try client.requests.dropBlank(agent.id) }
        }
    }

    private var hold: String? {
        request.isSending ? nil : request.hold(for: agent).map { app.words($0.reason) }
    }
    private var hint: LocalizedStringKey {
        agent.hasReview ? "What should change" : "Write to \(agent.name)"
    }
    private var sendLabel: LocalizedStringKey {
        agent.hasReview ? "Send changes to \(agent.name)" : "Send to \(agent.name)"
    }
    private var canRecord: Bool { request.isBlank && !app.chat.recorder.isRecording }

    @ViewBuilder
    private var content: some View {
        switch request.content {
        case .text(let note):
            TextField(
                hint,
                text: Binding {
                    note
                } set: {
                    write(.text($0))
                },
                prompt: Text(hint).foregroundStyle(Theme.muted), axis: .vertical
            )
            .type(16)
            .foregroundStyle(Theme.text)
            .lineLimit(1...6)
            .focused($isTyping)
            .disabled(request.isSending)
            .padding(.trailing, 8)
        case .audio(_, _, let durationMs):
            HStack {
                VoiceLength(seconds: durationMs / 1000)
                Spacer(minLength: 0)
                if !request.isSending {
                    IconButton(icon: "close", label: "Discard recording", size: 14) {
                        write(.text(""))
                    }
                }
            }
            .frame(minHeight: 44)
        }
    }

    private var toolbar: some View {
        HStack(spacing: 0) {
            Button("× Cancel") { app.save { try client.requests.close(agent.id) } }
                .buttonStyle(.plain)
                .type(14.5)
                .foregroundStyle(Theme.text3)
                .frame(minHeight: 44)
                .accessibilityLabel("Cancel")
            Spacer(minLength: 8)
            (request.isSending
                ? Text("Waiting for confirmation") : Text("Send to \(agent.name)"))
                .type(13.5)
                .foregroundStyle(Theme.muted)
                .lineLimit(1)
            if canRecord { MicButton(recorder: recorder) { isTyping = false } }
            Button(action: send) {
                Group {
                    if request.isSending {
                        ProgressView().tint(.white)
                    } else {
                        Icon("send", 18).foregroundStyle(.white)
                    }
                }
                .frame(width: 40, height: 40)
                .background(Theme.blueButton, in: .circle)
                .contentShape(.circle.inset(by: -4))
            }
            .buttonStyle(.plain)
            .disabled(request.isSending || hold != nil)
            .accessibilityLabel(sendLabel)
            .padding(.leading, canRecord ? 0 : 14)
        }
    }

    private func announce(_ text: String) {
        AccessibilityNotification.Announcement(text).post()
    }

    private func write(_ content: QueuedMessage.Content) {
        app.save { try client.requests.write(content, for: agent.id) }
    }

    @discardableResult
    private func keepRecording() -> Bool {
        do {
            guard let recording = try recorder.finish() else { return false }
            write(recording)
            return true
        } catch {
            app.notify("Could not read the recording.")
            return false
        }
    }

    private func send() {
        guard hold == nil else { return }
        Task { await app.requestChanges(from: agent) }
    }
}
