import Foundation
import Observation

public enum RecorderPermission: Equatable, Sendable {
    case undetermined
    case denied
    case granted
}

public struct AudioSessionDiagnostics: Equatable, Sendable {
    public let category: String
    public let mode: String
    public let isInputAvailable: Bool
    public let sampleRate: Double
    public let inputPorts: [String]

    public init(
        category: String = "",
        mode: String = "",
        isInputAvailable: Bool = false,
        sampleRate: Double = 0,
        inputPorts: [String] = []
    ) {
        self.category = category
        self.mode = mode
        self.isInputAvailable = isInputAvailable
        self.sampleRate = sampleRate
        self.inputPorts = inputPorts
    }
}

public enum RecorderFailure: Error, Equatable, Sendable {
    case permissionDenied
    case noInputAvailable
    case sessionConfiguration(domain: String, code: Int)
    case sessionActivation(domain: String, code: Int)
    case recorderCreation(domain: String, code: Int)
    case prepareFailed
    case recordStartFailed
    case emptyRecording
    case unreadableRecording(domain: String, code: Int)

    public var stage: String {
        switch self {
        case .permissionDenied: "permission"
        case .noInputAvailable: "input_availability"
        case .sessionConfiguration: "session_category"
        case .sessionActivation: "session_activate"
        case .recorderCreation: "recorder_init"
        case .prepareFailed: "prepare_to_record"
        case .recordStartFailed: "record_start"
        case .emptyRecording: "empty_recording"
        case .unreadableRecording: "read_recording"
        }
    }
}

@MainActor
public protocol AudioRecordingHandle: AnyObject {
    var url: URL { get }
    var isRecording: Bool { get }
    var currentTime: TimeInterval { get }

    func prepareToRecord() -> Bool
    func record(forDuration duration: TimeInterval) -> Bool
    func stop()
    func updateMeters()
    func averagePower() -> Float
}

@MainActor
public protocol AudioRecorderBackend: AnyObject {
    func permissionStatus() -> RecorderPermission
    func requestPermission() async -> Bool
    func configureSession() throws
    func activateSession() throws
    func deactivateSession()
    func isInputAvailable() -> Bool
    func diagnostics() -> AudioSessionDiagnostics
    func makeRecorder(url: URL) throws -> any AudioRecordingHandle
    func readData(at url: URL) throws -> Data
    func removeFile(at url: URL)
    func temporaryRecordingURL() -> URL
    func logFailure(_ failure: RecorderFailure, diagnostics: AudioSessionDiagnostics)
    func logEvent(_ message: String)
}

@MainActor
@Observable
public final class VoiceRecorder {
    public static let barCount = 58
    public static let limit = 300
    public static let meterInterval: Duration = .milliseconds(100)

    public private(set) var isRecording = false
    public private(set) var isStarting = false
    public private(set) var seconds = 0
    public private(set) var levels: [Float] = []

    @ObservationIgnored private let backend: any AudioRecorderBackend
    @ObservationIgnored private let clock: any Clock<Duration>
    @ObservationIgnored private var activeRecorder: (any AudioRecordingHandle)?
    @ObservationIgnored private var meter: Task<Void, Never>?
    @ObservationIgnored private var lastRecordedDuration: TimeInterval = 0

    public init(backend: any AudioRecorderBackend, clock: any Clock<Duration> = ContinuousClock()) {
        self.backend = backend
        self.clock = clock
    }

    public func start() async throws {
        guard !isRecording, !isStarting else { return }
        isStarting = true
        defer { isStarting = false }

        switch backend.permissionStatus() {
        case .denied:
            let failure = RecorderFailure.permissionDenied
            backend.logFailure(failure, diagnostics: backend.diagnostics())
            throw failure
        case .undetermined:
            let granted = await backend.requestPermission()
            try Task.checkCancellation()
            guard granted else {
                let failure = RecorderFailure.permissionDenied
                backend.logFailure(failure, diagnostics: backend.diagnostics())
                throw failure
            }
        case .granted:
            break
        }
        try Task.checkCancellation()

        do {
            try backend.configureSession()
        } catch {
            let failure = Self.mapSessionConfiguration(error)
            backend.logFailure(failure, diagnostics: backend.diagnostics())
            throw failure
        }

        var sessionActivated = false
        var createdURL: URL?
        var createdHandle: (any AudioRecordingHandle)?
        func cleanupOnFailure() {
            createdHandle?.stop()
            if let url = createdURL { backend.removeFile(at: url) }
            if sessionActivated { backend.deactivateSession() }
        }

        do {
            try backend.activateSession()
            sessionActivated = true
        } catch {
            let failure = Self.mapSessionActivation(error)
            backend.logFailure(failure, diagnostics: backend.diagnostics())
            throw failure
        }

        do {
            try Task.checkCancellation()
            guard backend.isInputAvailable() else {
                throw RecorderFailure.noInputAvailable
            }

            let file = backend.temporaryRecordingURL()
            createdURL = file
            let handle: any AudioRecordingHandle
            do {
                handle = try backend.makeRecorder(url: file)
            } catch {
                throw Self.mapRecorderCreation(error)
            }
            createdHandle = handle

            guard handle.prepareToRecord() else {
                throw RecorderFailure.prepareFailed
            }
            guard handle.record(forDuration: TimeInterval(Self.limit)) else {
                throw RecorderFailure.recordStartFailed
            }
            try Task.checkCancellation()

            activeRecorder = handle
            lastRecordedDuration = 0
            levels = []
            seconds = 0
            isRecording = true
            startMetering(handle)
            backend.logEvent("recording started")
        } catch is CancellationError {
            cleanupOnFailure()
            throw CancellationError()
        } catch let failure as RecorderFailure {
            cleanupOnFailure()
            backend.logFailure(failure, diagnostics: backend.diagnostics())
            throw failure
        } catch {
            cleanupOnFailure()
            let failure = Self.mapRecorderCreation(error)
            backend.logFailure(failure, diagnostics: backend.diagnostics())
            throw failure
        }
    }

    public func finish() throws -> QueuedMessage.Content? {
        guard let handle = activeRecorder else { return nil }
        let current = handle.isRecording ? handle.currentTime : lastRecordedDuration
        let duration = max(current, lastRecordedDuration, Double(seconds))
        let url = handle.url
        teardown()
        defer { backend.removeFile(at: url) }

        let data: Data
        do {
            data = try backend.readData(at: url)
        } catch {
            let failure = Self.mapUnreadable(error)
            backend.logFailure(failure, diagnostics: backend.diagnostics())
            throw failure
        }

        guard !data.isEmpty else {
            let failure = RecorderFailure.emptyRecording
            backend.logFailure(failure, diagnostics: backend.diagnostics())
            throw failure
        }

        let durationMs = Int((duration * 1000).rounded())
        backend.logEvent("recording finished (\(data.count) bytes, \(durationMs) ms)")
        return .audio(mime: "audio/mp4", data: data, durationMs: durationMs)
    }

    public func cancel() {
        guard let handle = activeRecorder else { return }
        let url = handle.url
        teardown()
        backend.removeFile(at: url)
        backend.logEvent("recording cancelled")
    }

    public func handleInterruptionBegan() {
        guard let handle = activeRecorder else { return }
        lastRecordedDuration = max(lastRecordedDuration, handle.currentTime)
        let nextSeconds = Int(lastRecordedDuration)
        if nextSeconds != seconds { seconds = nextSeconds }
        if handle.isRecording { handle.stop() }
        meter?.cancel()
        meter = nil
        backend.logEvent("recording interrupted")
    }

    public func handleMediaServicesReset() {
        guard activeRecorder != nil else { return }
        backend.logEvent("media services reset during recording")
        cancel()
    }

    public func handleRecorderFinished(url: URL, successfully: Bool) {
        guard let handle = activeRecorder, handle.url == url else { return }
        lastRecordedDuration = max(lastRecordedDuration, handle.currentTime)
        let nextSeconds = Int(lastRecordedDuration)
        if nextSeconds != seconds { seconds = nextSeconds }
        if !successfully, handle.isRecording { handle.stop() }
        meter?.cancel()
        meter = nil
        backend.logEvent("recorder finished (successfully=\(successfully))")
    }

    public func pose(seconds: Int, levels: [Float]) {
        self.isRecording = true
        self.seconds = seconds
        self.levels = levels
    }

    public static func normalizePower(_ decibels: Float) -> Float {
        guard decibels.isFinite else { return 0 }
        return min(max((decibels + 50) / 50, 0), 1)
    }

    private func startMetering(_ handle: any AudioRecordingHandle) {
        meter?.cancel()
        meter = Task { [weak self] in
            while !Task.isCancelled {
                do {
                    try await self?.clock.sleep(for: Self.meterInterval)
                } catch {
                    return
                }
                guard let self, self.activeRecorder === handle else { return }
                guard handle.isRecording else {
                    self.lastRecordedDuration = max(self.lastRecordedDuration, handle.currentTime)
                    let nextSeconds = Int(self.lastRecordedDuration)
                    if nextSeconds != self.seconds { self.seconds = nextSeconds }
                    return
                }
                handle.updateMeters()
                let level = Self.normalizePower(handle.averagePower())
                if self.levels.count >= Self.barCount { self.levels.removeFirst() }
                self.levels.append(level)
                let current = handle.currentTime
                self.lastRecordedDuration = max(self.lastRecordedDuration, current)
                let nextSeconds = Int(self.lastRecordedDuration)
                if nextSeconds != self.seconds { self.seconds = nextSeconds }
            }
        }
    }

    private func teardown() {
        meter?.cancel()
        meter = nil
        activeRecorder?.stop()
        activeRecorder = nil
        isRecording = false
        seconds = 0
        levels = []
        lastRecordedDuration = 0
        backend.deactivateSession()
    }

    private static func mapSessionConfiguration(_ error: any Error) -> RecorderFailure {
        if let failure = error as? RecorderFailure { return failure }
        let ns = error as NSError
        return .sessionConfiguration(domain: ns.domain, code: ns.code)
    }

    private static func mapSessionActivation(_ error: any Error) -> RecorderFailure {
        if let failure = error as? RecorderFailure { return failure }
        let ns = error as NSError
        return .sessionActivation(domain: ns.domain, code: ns.code)
    }

    private static func mapRecorderCreation(_ error: any Error) -> RecorderFailure {
        if let failure = error as? RecorderFailure { return failure }
        let ns = error as NSError
        return .recorderCreation(domain: ns.domain, code: ns.code)
    }

    private static func mapUnreadable(_ error: any Error) -> RecorderFailure {
        if let failure = error as? RecorderFailure { return failure }
        let ns = error as NSError
        return .unreadableRecording(domain: ns.domain, code: ns.code)
    }
}
