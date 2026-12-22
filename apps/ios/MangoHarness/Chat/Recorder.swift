import AVFoundation
import HarnessSync
import Observation

@Observable
final class Recorder {
    static let barCount = 58
    static let limit = 300

    private(set) var isRecording = false
    private(set) var seconds = 0
    private(set) var levels: [Float] = []

    @ObservationIgnored private var recorder: AVAudioRecorder?
    @ObservationIgnored private var meter: Task<Void, any Error>?

    func start() async throws {
        guard await AVAudioApplication.requestRecordPermission() else { throw Denied() }
        try Task.checkCancellation()
        let session = AVAudioSession.sharedInstance()
        try session.setCategory(.record, mode: .spokenAudio)
        try session.setActive(true)
        let file = URL.temporaryDirectory.appending(path: "\(UUID().uuidString).m4a")
        let recorder = try AVAudioRecorder(
            url: file,
            settings: [
                AVFormatIDKey: kAudioFormatMPEG4AAC, AVSampleRateKey: 24_000,
                AVNumberOfChannelsKey: 1, AVEncoderBitRateKey: 24_000,
            ])
        recorder.isMeteringEnabled = true
        guard recorder.record(forDuration: TimeInterval(Self.limit)) else { throw Failed() }
        self.recorder = recorder
        (levels, seconds, isRecording) = ([], 0, true)
        meter = Task {
            while true {
                try await Task.sleep(for: .milliseconds(100))
                recorder.updateMeters()
                let level = max(recorder.averagePower(forChannel: 0) + 50, 0) / 50
                levels = levels.suffix(Self.barCount - 1) + [level]
                if recorder.isRecording { seconds = Int(recorder.currentTime) }
            }
        }
    }

    func finish() throws -> QueuedMessage.Content? {
        guard let recorder else { return nil }
        let duration = recorder.isRecording ? recorder.currentTime : Double(seconds)
        stop()
        defer { try? FileManager.default.removeItem(at: recorder.url) }
        let data = try Data(contentsOf: recorder.url)
        return .audio(mime: "audio/mp4", data: data, durationMs: Int(duration * 1000))
    }

    func cancel() {
        guard let recorder else { return }
        stop()
        try? FileManager.default.removeItem(at: recorder.url)
    }

    private func stop() {
        meter?.cancel()
        recorder?.stop()
        recorder = nil
        isRecording = false
        try? AVAudioSession.sharedInstance().setActive(
            false, options: .notifyOthersOnDeactivation)
    }

    struct Denied: Error {}
    struct Failed: Error {}

    #if DEBUG
        func pose(seconds: Int, levels: [Float]) {
            (isRecording, self.seconds, self.levels) = (true, seconds, levels)
        }
    #endif
}
