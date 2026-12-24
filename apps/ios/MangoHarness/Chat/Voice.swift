import HarnessPresentation
import HarnessSync
import SwiftUI

struct MicButton: View {
    @Environment(AppModel.self) private var app
    let recorder: Recorder
    let onStart: () -> Void
    @State private var starting: Task<Void, Never>?

    var body: some View {
        IconButton(icon: "mic", label: "Record audio") {
            guard starting == nil, !recorder.isStarting, !recorder.isRecording else { return }
            starting = Task {
                defer { starting = nil }
                do {
                    try await recorder.start()
                    onStart()
                } catch is CancellationError {
                } catch RecorderFailure.permissionDenied {
                    app.notify("Allow the microphone in Settings to record.")
                } catch RecorderFailure.noInputAvailable {
                    app.notify("No microphone is available.")
                } catch {
                    app.notify("Could not record.")
                }
            }
        }
        .disabled(starting != nil || recorder.isStarting)
        .onDisappear {
            starting?.cancel()
            starting = nil
        }
    }
}

struct VoiceLength: View {
    let seconds: Int

    var body: some View {
        HStack(spacing: 6) {
            Icon("mic", 14)
            Text(Moment.stopwatch(seconds)).mono(13)
        }
        .foregroundStyle(Theme.text3)
        .accessibilityElement()
        .accessibilityLabel("Voice message, \(seconds) seconds")
    }
}

struct RecordingBar: View {
    let recorder: Recorder
    let onSend: () -> Void

    var body: some View {
        RecordingLine(recorder: recorder)
        HStack {
            Button("Cancel") { recorder.cancel() }
                .buttonStyle(.plain)
                .type(15, .medium)
                .foregroundStyle(Theme.text2)
                .frame(minHeight: 44)
            Spacer()
            Button(action: onSend) {
                HStack(spacing: 7) {
                    Icon("send", 18)
                    Text("Send audio").type(15, .semibold)
                }
                .foregroundStyle(.white)
                .padding(.leading, 13)
                .padding(.trailing, 16)
                .frame(minHeight: 40)
                .background(Theme.blueButton, in: .capsule)
            }
            .buttonStyle(.plain)
        }
    }
}

private struct RecordingLine: View {
    let recorder: Recorder

    var body: some View {
        HStack(spacing: 9) {
            Dot(color: Theme.red, size: 9)
            Text(Moment.stopwatch(recorder.seconds)).mono(15).foregroundStyle(Theme.text)
            HStack(spacing: 2.5) {
                ForEach(0..<Recorder.barCount, id: \.self) { index in
                    let level = index < recorder.levels.count ? recorder.levels[index] : nil
                    Capsule()
                        .fill(level == nil ? Theme.lineStrong : Theme.text3)
                        .frame(width: 2, height: level.map { 3 + 18 * CGFloat($0) } ?? 3)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .frame(height: 22)
            .clipped()
        }
        .padding(.trailing, 8)
        .frame(height: 24)
        .accessibilityElement()
        .accessibilityLabel("Recording, \(recorder.seconds) seconds")
    }
}
