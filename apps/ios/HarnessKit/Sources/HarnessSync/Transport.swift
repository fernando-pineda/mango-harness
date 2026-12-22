import Foundation

public enum TransportError: Error, Equatable {
    case unauthorized
    case refused(Int)
    case silent
}

public protocol Connection: Sendable {
    func send(_ text: String) async throws
    func receive() async throws -> Data
    func ping() async throws
    func close()
}

public protocol Transport: Sendable {
    func connect(_ request: URLRequest) async throws -> any Connection
}

public struct WebSocketTransport: Transport {
    private static let maximumMessageSize = 256 << 20

    public init() {}

    public func connect(_ request: URLRequest) async throws -> any Connection {
        let opening = Opening()
        let session = URLSession(configuration: .ephemeral, delegate: opening, delegateQueue: nil)
        let task = session.webSocketTask(with: request)
        task.maximumMessageSize = Self.maximumMessageSize
        try await withTaskCancellationHandler {
            try await opening.opened(task)
        } onCancel: {
            task.cancel()
        }
        return WebSocketConnection(session: session, task: task)
    }
}

private final class Opening: NSObject, URLSessionWebSocketDelegate, Sendable {
    private let (outcome, report) = AsyncThrowingStream<Void, any Error>.makeStream()

    func opened(_ task: URLSessionWebSocketTask) async throws {
        task.resume()
        for try await _ in outcome { return }
        throw CancellationError()
    }

    func urlSession(
        _ session: URLSession, webSocketTask: URLSessionWebSocketTask,
        didOpenWithProtocol protocol: String?
    ) {
        report.yield()
    }

    func urlSession(
        _ session: URLSession, task: URLSessionTask, didCompleteWithError error: (any Error)?
    ) {
        let status = (task.response as? HTTPURLResponse)?.statusCode
        switch status {
        case 401?: report.finish(throwing: TransportError.unauthorized)
        case let status? where status != 101:
            report.finish(throwing: TransportError.refused(status))
        default: report.finish(throwing: error)
        }
        session.finishTasksAndInvalidate()
    }
}

private struct WebSocketConnection: Connection {
    let session: URLSession
    let task: URLSessionWebSocketTask

    func send(_ text: String) async throws {
        try await task.send(.string(text))
    }

    func receive() async throws -> Data {
        switch try await task.receive() {
        case .string(let text): Data(text.utf8)
        case .data(let data): data
        @unknown default: throw URLError(.cannotDecodeContentData)
        }
    }

    func ping() async throws {
        try await withTaskCancellationHandler {
            let (pong, report) = AsyncThrowingStream<Void, any Error>.makeStream()
            task.sendPing { report.finish(throwing: $0) }
            for try await _ in pong {}
            try Task.checkCancellation()
        } onCancel: {
            close()
        }
    }

    func close() {
        session.invalidateAndCancel()
    }
}

public func within<Value: Sendable>(
    _ limit: Duration, on clock: any Clock<Duration>,
    _ work: @escaping @Sendable () async throws -> Value
) async throws -> Value {
    try await withThrowingTaskGroup(of: Value.self) { group in
        group.addTask { try await work() }
        group.addTask {
            try await clock.sleep(for: limit)
            throw TransportError.silent
        }
        defer { group.cancelAll() }
        guard let first = try await group.next() else { throw TransportError.silent }
        return first
    }
}
