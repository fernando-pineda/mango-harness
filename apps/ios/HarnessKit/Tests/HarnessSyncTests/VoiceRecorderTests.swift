import Foundation
import HarnessTesting
import Testing

@testable import HarnessSync

@MainActor
private final class FakeRecordingHandle: AudioRecordingHandle {
    let url: URL
    var isRecording = false
    var currentTime: TimeInterval = 0
    var prepareResult = true
    var recordResult = true
    var powerValues: [Float] = [-25]
    private var powerIndex = 0
    var preparedCount = 0
    var recordedDuration: TimeInterval?
    var stopCount = 0
    var meterUpdates = 0

    init(url: URL) {
        self.url = url
    }

    func prepareToRecord() -> Bool {
        preparedCount += 1
        return prepareResult
    }

    func record(forDuration duration: TimeInterval) -> Bool {
        recordedDuration = duration
        guard recordResult else { return false }
        isRecording = true
        return true
    }

    func stop() {
        stopCount += 1
        isRecording = false
    }

    func updateMeters() {
        meterUpdates += 1
    }

    func averagePower() -> Float {
        guard !powerValues.isEmpty else { return -50 }
        let value = powerValues[min(powerIndex, powerValues.count - 1)]
        powerIndex += 1
        return value
    }
}

@MainActor
private final class FakeRecorderBackend: AudioRecorderBackend {
    var permission: RecorderPermission = .granted
    var requestPermissionResult = true
    var requestPermissionCalls = 0
    var onRequestPermission: (() async -> Bool)?
    var configureError: (any Error)?
    var activateError: (any Error)?
    var inputAvailable = true
    var createError: (any Error)?
    var readError: (any Error)?
    var fileData = Data([0x00, 0x00, 0x00, 0x18, 0x66, 0x74, 0x79, 0x70])
    var handlePrepareResult = true
    var handleRecordResult = true
    var handlePowerValues: [Float] = [-25]
    var sessionDiagnostics = AudioSessionDiagnostics(
        category: "AVAudioSessionCategoryRecord",
        mode: "AVAudioSessionModeDefault",
        isInputAvailable: true,
        sampleRate: 48_000,
        inputPorts: ["MicrophoneBuiltIn"]
    )

    var configureCalls = 0
    var activateCalls = 0
    var deactivateCalls = 0
    var removedURLs: [URL] = []
    var loggedFailures: [RecorderFailure] = []
    var loggedEvents: [String] = []
    var createdHandles: [FakeRecordingHandle] = []

    func permissionStatus() -> RecorderPermission { permission }

    func requestPermission() async -> Bool {
        requestPermissionCalls += 1
        if let onRequestPermission { return await onRequestPermission() }
        return requestPermissionResult
    }

    func configureSession() throws {
        configureCalls += 1
        if let configureError { throw configureError }
    }

    func activateSession() throws {
        activateCalls += 1
        if let activateError { throw activateError }
    }

    func deactivateSession() {
        deactivateCalls += 1
    }

    func isInputAvailable() -> Bool { inputAvailable }

    func diagnostics() -> AudioSessionDiagnostics { sessionDiagnostics }

    func makeRecorder(url: URL) throws -> any AudioRecordingHandle {
        if let createError { throw createError }
        let handle = FakeRecordingHandle(url: url)
        handle.prepareResult = handlePrepareResult
        handle.recordResult = handleRecordResult
        handle.powerValues = handlePowerValues
        createdHandles.append(handle)
        return handle
    }

    func readData(at url: URL) throws -> Data {
        if let readError { throw readError }
        return fileData
    }

    func removeFile(at url: URL) {
        removedURLs.append(url)
    }

    func temporaryRecordingURL() -> URL {
        URL(filePath: "/tmp/voice-test-\(UUID().uuidString).m4a")
    }

    func logFailure(_ failure: RecorderFailure, diagnostics: AudioSessionDiagnostics) {
        loggedFailures.append(failure)
    }

    func logEvent(_ message: String) {
        loggedEvents.append(message)
    }
}

@MainActor
struct VoiceRecorderTests {
    @Test func alreadyDeniedPermissionFailsWithoutActivatingSession() async {
        let backend = FakeRecorderBackend()
        backend.permission = .denied
        let recorder = VoiceRecorder(backend: backend, clock: ManualClock())

        await #expect(throws: RecorderFailure.permissionDenied) {
            try await recorder.start()
        }
        #expect(backend.requestPermissionCalls == 0)
        #expect(backend.configureCalls == 0)
        #expect(backend.activateCalls == 0)
        #expect(!recorder.isRecording)
        #expect(backend.loggedFailures == [.permissionDenied])
    }

    @Test func undeterminedPermissionRefusedByUserThrowsPermissionDenied() async {
        let backend = FakeRecorderBackend()
        backend.permission = .undetermined
        backend.requestPermissionResult = false
        let recorder = VoiceRecorder(backend: backend, clock: ManualClock())

        await #expect(throws: RecorderFailure.permissionDenied) {
            try await recorder.start()
        }
        #expect(backend.requestPermissionCalls == 1)
        #expect(backend.configureCalls == 0)
        #expect(!recorder.isRecording)
    }

    @Test func undeterminedPermissionGrantedStartsRecording() async throws {
        let backend = FakeRecorderBackend()
        backend.permission = .undetermined
        backend.requestPermissionResult = true
        let recorder = VoiceRecorder(backend: backend, clock: ManualClock())

        try await recorder.start()
        #expect(backend.requestPermissionCalls == 1)
        #expect(backend.configureCalls == 1)
        #expect(backend.activateCalls == 1)
        #expect(recorder.isRecording)
        let handle = try #require(backend.createdHandles.first)
        #expect(handle.preparedCount == 1)
        #expect(handle.recordedDuration == TimeInterval(VoiceRecorder.limit))
        recorder.cancel()
    }

    @Test func sessionConfigurationErrorPropagatesDomainAndCode() async {
        let backend = FakeRecorderBackend()
        backend.configureError = NSError(domain: NSOSStatusErrorDomain, code: -50)
        let recorder = VoiceRecorder(backend: backend, clock: ManualClock())

        await #expect(
            throws: RecorderFailure.sessionConfiguration(domain: NSOSStatusErrorDomain, code: -50)
        ) {
            try await recorder.start()
        }
        #expect(backend.activateCalls == 0)
        #expect(backend.deactivateCalls == 0)
        #expect(!recorder.isRecording)
    }

    @Test func sessionActivationErrorDoesNotLeakDeactivate() async {
        let backend = FakeRecorderBackend()
        backend.activateError = NSError(domain: NSOSStatusErrorDomain, code: 561_017_449)
        let recorder = VoiceRecorder(backend: backend, clock: ManualClock())

        await #expect(
            throws: RecorderFailure.sessionActivation(
                domain: NSOSStatusErrorDomain, code: 561_017_449)
        ) {
            try await recorder.start()
        }
        #expect(backend.deactivateCalls == 0)
        #expect(!recorder.isRecording)
    }

    @Test func unavailableInputDeactivatesSessionAndThrowsNoInput() async {
        let backend = FakeRecorderBackend()
        backend.inputAvailable = false
        let recorder = VoiceRecorder(backend: backend, clock: ManualClock())

        await #expect(throws: RecorderFailure.noInputAvailable) {
            try await recorder.start()
        }
        #expect(backend.activateCalls == 1)
        #expect(backend.deactivateCalls == 1)
        #expect(backend.createdHandles.isEmpty)
        #expect(!recorder.isRecording)
    }

    @Test func prepareOrStartFailureCleansUpTempFileAndDeactivatesSession() async {
        let backend = FakeRecorderBackend()
        backend.handlePrepareResult = false
        let recorder = VoiceRecorder(backend: backend, clock: ManualClock())

        await #expect(throws: RecorderFailure.prepareFailed) {
            try await recorder.start()
        }
        #expect(backend.deactivateCalls == 1)
        #expect(backend.removedURLs.count == 1)
        #expect(!recorder.isRecording)

        backend.handlePrepareResult = true
        backend.handleRecordResult = false
        await #expect(throws: RecorderFailure.recordStartFailed) {
            try await recorder.start()
        }
        #expect(backend.deactivateCalls == 2)
        #expect(backend.removedURLs.count == 2)
        #expect(!recorder.isRecording)
    }

    @Test func meteringUpdatesLevelsAndSecondsThenStopsWhenRecorderEnds() async throws {
        let clock = ManualClock()
        let backend = FakeRecorderBackend()
        backend.handlePowerValues = [-50, -25, 0, 10, -.infinity]
        let recorder = VoiceRecorder(backend: backend, clock: clock)

        try await recorder.start()
        let handle = try #require(backend.createdHandles.first)

        for tick in 1...5 {
            handle.currentTime = Double(tick) * 0.5
            await clock.advance(by: VoiceRecorder.meterInterval)
            await until { recorder.levels.count == tick }
        }
        #expect(recorder.levels == [0, 0.5, 1, 1, 0])
        #expect(recorder.seconds == 2)

        // Simulate recorder hitting duration limit and stopping itself.
        handle.currentTime = 300
        handle.isRecording = false
        await clock.advance(by: VoiceRecorder.meterInterval)
        await until { recorder.seconds == 300 }
        #expect(!clock.isSleeping(for: VoiceRecorder.meterInterval))

        let content = try #require(try recorder.finish())
        #expect(content == .audio(mime: "audio/mp4", data: backend.fileData, durationMs: 300_000))
        #expect(!recorder.isRecording)
        #expect(recorder.levels.isEmpty)
        #expect(recorder.seconds == 0)
        #expect(backend.removedURLs == [handle.url])
        #expect(backend.deactivateCalls == 1)
    }

    @Test func cancelStopsRecorderDeletesFileAndDeactivatesSession() async throws {
        let backend = FakeRecorderBackend()
        let recorder = VoiceRecorder(backend: backend, clock: ManualClock())

        try await recorder.start()
        let handle = try #require(backend.createdHandles.first)
        recorder.cancel()

        #expect(!recorder.isRecording)
        #expect(handle.stopCount == 1)
        #expect(backend.removedURLs == [handle.url])
        #expect(backend.deactivateCalls == 1)
        #expect(try recorder.finish() == nil)
    }

    @Test func emptyAudioFileThrowsEmptyRecordingAndCleansUp() async throws {
        let backend = FakeRecorderBackend()
        backend.fileData = Data()
        let recorder = VoiceRecorder(backend: backend, clock: ManualClock())

        try await recorder.start()
        let handle = try #require(backend.createdHandles.first)

        #expect(throws: RecorderFailure.emptyRecording) {
            _ = try recorder.finish()
        }
        #expect(!recorder.isRecording)
        #expect(backend.removedURLs == [handle.url])
        #expect(backend.deactivateCalls == 1)
    }

    @Test func interruptionStopsCaptureButPreservesAudioForFinish() async throws {
        let clock = ManualClock()
        let backend = FakeRecorderBackend()
        let recorder = VoiceRecorder(backend: backend, clock: clock)

        try await recorder.start()
        let handle = try #require(backend.createdHandles.first)
        await clock.untilSleeping(for: VoiceRecorder.meterInterval)
        handle.currentTime = 4.2
        recorder.handleInterruptionBegan()

        #expect(!handle.isRecording)
        #expect(recorder.isRecording)
        #expect(recorder.seconds == 4)
        #expect(!clock.isSleeping(for: VoiceRecorder.meterInterval))

        let content = try #require(try recorder.finish())
        #expect(content == .audio(mime: "audio/mp4", data: backend.fileData, durationMs: 4200))
    }

    @Test func staleRecorderFinishedCallbackDoesNotStopNewRecordingMeter() async throws {
        let clock = ManualClock()
        let backend = FakeRecorderBackend()
        let recorder = VoiceRecorder(backend: backend, clock: clock)

        try await recorder.start()
        let first = try #require(backend.createdHandles.first)
        recorder.cancel()

        try await recorder.start()
        let second = try #require(backend.createdHandles.last)
        #expect(first.url != second.url)
        await clock.untilSleeping(for: VoiceRecorder.meterInterval)

        // Late delegate callback from the cancelled first recorder must be ignored.
        recorder.handleRecorderFinished(url: first.url, successfully: true)
        #expect(clock.isSleeping(for: VoiceRecorder.meterInterval))

        second.currentTime = 1.2
        await clock.advance(by: VoiceRecorder.meterInterval)
        await until { recorder.seconds == 1 }
        #expect(recorder.levels.count == 1)

        // Delegate callback for the active recorder stops metering cleanly.
        second.currentTime = 2.5
        recorder.handleRecorderFinished(url: second.url, successfully: false)
        #expect(recorder.seconds == 2)
        #expect(!second.isRecording)
        #expect(!clock.isSleeping(for: VoiceRecorder.meterInterval))
        recorder.cancel()
    }

    @Test func mediaServicesResetCancelsAndCleansUp() async throws {
        let backend = FakeRecorderBackend()
        let recorder = VoiceRecorder(backend: backend, clock: ManualClock())

        try await recorder.start()
        let handle = try #require(backend.createdHandles.first)
        recorder.handleMediaServicesReset()

        #expect(!recorder.isRecording)
        #expect(handle.stopCount == 1)
        #expect(backend.removedURLs == [handle.url])
        #expect(backend.deactivateCalls == 1)
    }

    @Test func recorderCreationAndReadErrorsCleanUpResources() async throws {
        let backend = FakeRecorderBackend()
        backend.createError = NSError(domain: NSOSStatusErrorDomain, code: -50)
        let recorder = VoiceRecorder(backend: backend, clock: ManualClock())

        await #expect(
            throws: RecorderFailure.recorderCreation(domain: NSOSStatusErrorDomain, code: -50)
        ) {
            try await recorder.start()
        }
        #expect(backend.deactivateCalls == 1)
        #expect(backend.removedURLs.count == 1)

        backend.createError = nil
        backend.readError = NSError(domain: NSCocoaErrorDomain, code: 260)
        try await recorder.start()
        #expect(
            throws: RecorderFailure.unreadableRecording(domain: NSCocoaErrorDomain, code: 260)
        ) {
            _ = try recorder.finish()
        }
        #expect(backend.deactivateCalls == 2)
        #expect(backend.removedURLs.count == 2)
        #expect(!recorder.isRecording)
    }

    @Test func levelsAreCappedAtBarCount() async throws {
        let clock = ManualClock()
        let backend = FakeRecorderBackend()
        backend.handlePowerValues = [-10]
        let recorder = VoiceRecorder(backend: backend, clock: clock)

        try await recorder.start()
        let handle = try #require(backend.createdHandles.first)
        for tick in 1...(VoiceRecorder.barCount + 5) {
            handle.currentTime = Double(tick) * 0.1
            await clock.advance(by: VoiceRecorder.meterInterval)
            while handle.meterUpdates < tick { await Task.yield() }
        }
        #expect(recorder.levels.count == VoiceRecorder.barCount)
        recorder.cancel()
    }

    @Test func doubleStartIsIgnoredWhileStartingOrRecording() async throws {
        let backend = FakeRecorderBackend()
        backend.permission = .undetermined
        let recorder = VoiceRecorder(backend: backend, clock: ManualClock())

        var releasePermission: CheckedContinuation<Bool, Never>?
        backend.onRequestPermission = {
            await withCheckedContinuation { continuation in
                releasePermission = continuation
            }
        }

        let first = Task { try await recorder.start() }
        while releasePermission == nil { await Task.yield() }
        #expect(recorder.isStarting)

        // Second start while first is awaiting permission should be ignored.
        try await recorder.start()
        #expect(backend.requestPermissionCalls == 1)

        releasePermission?.resume(returning: true)
        try await first.value
        #expect(recorder.isRecording)

        // Calling start while already recording is a no-op.
        try await recorder.start()
        #expect(backend.createdHandles.count == 1)
        recorder.cancel()
    }

    @Test func cancellationDuringPermissionRequestLeavesSessionInactive() async {
        let backend = FakeRecorderBackend()
        backend.permission = .undetermined
        let recorder = VoiceRecorder(backend: backend, clock: ManualClock())

        var releasePermission: CheckedContinuation<Bool, Never>?
        backend.onRequestPermission = {
            await withCheckedContinuation { continuation in
                releasePermission = continuation
            }
        }

        let task = Task { try await recorder.start() }
        while releasePermission == nil { await Task.yield() }
        task.cancel()
        releasePermission?.resume(returning: true)

        await #expect(throws: CancellationError.self) {
            try await task.value
        }
        #expect(backend.configureCalls == 0)
        #expect(backend.activateCalls == 0)
        #expect(!recorder.isRecording)
    }

    @Test func normalizePowerClampsToUnitRange() {
        #expect(VoiceRecorder.normalizePower(-80) == 0)
        #expect(VoiceRecorder.normalizePower(-50) == 0)
        #expect(VoiceRecorder.normalizePower(-25) == 0.5)
        #expect(VoiceRecorder.normalizePower(0) == 1)
        #expect(VoiceRecorder.normalizePower(12) == 1)
        #expect(VoiceRecorder.normalizePower(.nan) == 0)
        #expect(VoiceRecorder.normalizePower(-.infinity) == 0)
    }
}
