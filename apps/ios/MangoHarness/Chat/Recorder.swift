import AVFoundation
import HarnessSync
import OSLog
import Observation

@Observable
final class Recorder {
    static let barCount = VoiceRecorder.barCount
    static let limit = VoiceRecorder.limit

    private let core: VoiceRecorder
    @ObservationIgnored private let backend: AVFoundationRecorderBackend
    @ObservationIgnored private let observer: SessionObserver

    var isRecording: Bool { core.isRecording }
    var isStarting: Bool { core.isStarting }
    var seconds: Int { core.seconds }
    var levels: [Float] { core.levels }

    init() {
        let backend = AVFoundationRecorderBackend()
        let core = VoiceRecorder(backend: backend)
        let observer = SessionObserver(core: core)
        backend.onRecorderFinished = { [weak core] url, successfully in
            core?.handleRecorderFinished(url: url, successfully: successfully)
        }
        self.backend = backend
        self.core = core
        self.observer = observer
    }

    func start() async throws {
        try await core.start()
    }

    func finish() throws -> QueuedMessage.Content? {
        try core.finish()
    }

    func cancel() {
        core.cancel()
    }

    #if DEBUG
        func pose(seconds: Int, levels: [Float]) {
            core.pose(seconds: seconds, levels: levels)
        }
    #endif
}

private final class AVAudioRecorderHandle: NSObject, AudioRecordingHandle, AVAudioRecorderDelegate {
    private let recorder: AVAudioRecorder
    private let onFinished: @MainActor (Bool) -> Void

    init(recorder: AVAudioRecorder, onFinished: @escaping @MainActor (Bool) -> Void) {
        self.recorder = recorder
        self.onFinished = onFinished
        super.init()
        recorder.delegate = self
        recorder.isMeteringEnabled = true
    }

    var url: URL { recorder.url }
    var isRecording: Bool { recorder.isRecording }
    var currentTime: TimeInterval { recorder.currentTime }

    func prepareToRecord() -> Bool { recorder.prepareToRecord() }

    func record(forDuration duration: TimeInterval) -> Bool {
        recorder.record(forDuration: duration)
    }

    func stop() { recorder.stop() }

    func updateMeters() { recorder.updateMeters() }

    func averagePower() -> Float { recorder.averagePower(forChannel: 0) }

    nonisolated func audioRecorderDidFinishRecording(
        _ recorder: AVAudioRecorder, successfully flag: Bool
    ) {
        let callback = onFinished
        Task { @MainActor in callback(flag) }
    }

    nonisolated func audioRecorderEncodeErrorDidOccur(
        _ recorder: AVAudioRecorder, error: (any Error)?
    ) {
        let ns = error as NSError?
        let domain = ns?.domain ?? "unknown"
        let code = ns?.code ?? 0
        Task { @MainActor in
            AVFoundationRecorderBackend.logger.error(
                "audio recorder encode error domain=\(domain, privacy: .public) code=\(code)")
            self.onFinished(false)
        }
    }
}

private final class AVFoundationRecorderBackend: AudioRecorderBackend {
    static let logger = Logger(subsystem: "app.mango.harness.ios", category: "Recorder")

    static let settings: [String: Any] = [
        AVFormatIDKey: Int(kAudioFormatMPEG4AAC),
        AVSampleRateKey: 44_100,
        AVNumberOfChannelsKey: 1,
        AVEncoderAudioQualityKey: AVAudioQuality.medium.rawValue,
    ]

    var onRecorderFinished: ((URL, Bool) -> Void)?

    func permissionStatus() -> RecorderPermission {
        switch AVAudioApplication.shared.recordPermission {
        case .granted: .granted
        case .denied: .denied
        case .undetermined: .undetermined
        @unknown default: .undetermined
        }
    }

    func requestPermission() async -> Bool {
        await AVAudioApplication.requestRecordPermission()
    }

    func configureSession() throws {
        let session = AVAudioSession.sharedInstance()
        do {
            try session.setCategory(.record, mode: .default, options: [.allowBluetoothHFP])
        } catch {
            let ns = error as NSError
            Self.logger.warning(
                "audio session category with BluetoothHFP failed domain=\(ns.domain, privacy: .public) code=\(ns.code); retrying without BluetoothHFP"
            )
            try session.setCategory(.record, mode: .default, options: [])
        }
    }

    func activateSession() throws {
        try AVAudioSession.sharedInstance().setActive(true)
    }

    func deactivateSession() {
        do {
            try AVAudioSession.sharedInstance().setActive(
                false, options: .notifyOthersOnDeactivation)
        } catch {
            let ns = error as NSError
            Self.logger.debug(
                "audio session deactivation failed domain=\(ns.domain, privacy: .public) code=\(ns.code)"
            )
        }
    }

    func isInputAvailable() -> Bool {
        AVAudioSession.sharedInstance().isInputAvailable
    }

    func diagnostics() -> AudioSessionDiagnostics {
        let session = AVAudioSession.sharedInstance()
        return AudioSessionDiagnostics(
            category: session.category.rawValue,
            mode: session.mode.rawValue,
            isInputAvailable: session.isInputAvailable,
            sampleRate: session.sampleRate,
            inputPorts: session.currentRoute.inputs.map(\.portType.rawValue)
        )
    }

    func makeRecorder(url: URL) throws -> any AudioRecordingHandle {
        let recorder = try AVAudioRecorder(url: url, settings: Self.settings)
        return AVAudioRecorderHandle(recorder: recorder) { [weak self] successfully in
            self?.onRecorderFinished?(url, successfully)
        }
    }

    func readData(at url: URL) throws -> Data {
        try Data(contentsOf: url)
    }

    func removeFile(at url: URL) {
        try? FileManager.default.removeItem(at: url)
    }

    func temporaryRecordingURL() -> URL {
        URL.temporaryDirectory.appending(path: "\(UUID().uuidString).m4a")
    }

    func logFailure(_ failure: RecorderFailure, diagnostics: AudioSessionDiagnostics) {
        let ports = diagnostics.inputPorts.joined(separator: ",")
        switch failure {
        case .sessionConfiguration(let domain, let code),
            .sessionActivation(let domain, let code),
            .recorderCreation(let domain, let code),
            .unreadableRecording(let domain, let code):
            Self.logger.error(
                "recorder failed stage=\(failure.stage, privacy: .public) domain=\(domain, privacy: .public) code=\(code) category=\(diagnostics.category, privacy: .public) mode=\(diagnostics.mode, privacy: .public) inputAvailable=\(diagnostics.isInputAvailable) sampleRate=\(diagnostics.sampleRate) inputs=\(ports, privacy: .public)"
            )
        case .permissionDenied, .noInputAvailable, .prepareFailed, .recordStartFailed,
            .emptyRecording:
            Self.logger.error(
                "recorder failed stage=\(failure.stage, privacy: .public) category=\(diagnostics.category, privacy: .public) mode=\(diagnostics.mode, privacy: .public) inputAvailable=\(diagnostics.isInputAvailable) sampleRate=\(diagnostics.sampleRate) inputs=\(ports, privacy: .public)"
            )
        }
    }

    func logEvent(_ message: String) {
        Self.logger.info("\(message, privacy: .public)")
    }
}

private final class SessionObserver {
    nonisolated(unsafe) private var tokens: [any NSObjectProtocol] = []

    init(core: VoiceRecorder) {
        let center = NotificationCenter.default
        tokens.append(
            center.addObserver(
                forName: AVAudioSession.interruptionNotification,
                object: AVAudioSession.sharedInstance(),
                queue: .main
            ) { [weak core] notification in
                let rawType =
                    (notification.userInfo?[AVAudioSessionInterruptionTypeKey] as? NSNumber)?
                    .uintValue
                guard rawType == AVAudioSession.InterruptionType.began.rawValue else { return }
                Task { @MainActor in core?.handleInterruptionBegan() }
            })
        tokens.append(
            center.addObserver(
                forName: AVAudioSession.mediaServicesWereResetNotification,
                object: AVAudioSession.sharedInstance(),
                queue: .main
            ) { [weak core] _ in
                Task { @MainActor in core?.handleMediaServicesReset() }
            })
    }

    deinit {
        for token in tokens { NotificationCenter.default.removeObserver(token) }
    }
}
