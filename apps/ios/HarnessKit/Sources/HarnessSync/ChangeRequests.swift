import Foundation
import HarnessProtocol
import Observation

public struct ChangeRequest: Codable, Equatable, Sendable {
    public enum Hold: Sendable {
        case working, closedGate, changedGate
    }

    public internal(set) var gate: String?
    public internal(set) var content = QueuedMessage.Content.text("")
    public internal(set) var problem: CommandError?
    public internal(set) var isSending = false
    public internal(set) var isOpen = true

    public var isBlank: Bool {
        guard case .text(let note) = content else { return false }
        return Self.trimmed(note).isEmpty
    }

    public func hold(for agent: Agents.Agent) -> Hold? {
        if gate == agent.gateID { return agent.takesMessages ? nil : .working }
        return agent.gateID == nil ? .closedGate : .changedGate
    }

    func isOver(with gate: String?) -> Bool {
        guard case .audio = content, !isSending else { return false }
        return self.gate != nil && gate == nil
    }

    func command(for agent: String) -> Command {
        switch content {
        case .text(let note):
            .agents(.requestChanges(agent: agent, gate: gate, note: Self.trimmed(note)))
        case .audio(let mime, let data, _):
            .agents(
                .requestChangesAudio(
                    agent: agent, gate: gate, mime: mime, dataB64: data.base64EncodedString()))
        }
    }

    private static func trimmed(_ note: String) -> String {
        note.trimmingCharacters(in: .whitespacesAndNewlines)
    }
}

@MainActor
@Observable
public final class ChangeRequests {
    private var requests: [String: ChangeRequest]
    @ObservationIgnored private let store: LocalStore

    init(store: LocalStore) throws {
        self.store = store
        requests = try store.loadRequests().mapValues { saved in
            guard saved.isSending else { return saved }
            var request = saved
            (request.isSending, request.problem, request.isOpen) = (false, .unconfirmed, true)
            return request
        }
    }

    public subscript(agent: String) -> ChangeRequest? { requests[agent] }

    public func open(_ agent: String, gate: String?) throws {
        let saved = requests[agent].flatMap { $0.isOver(with: gate) ? nil : $0 }
        var request = saved ?? ChangeRequest(gate: gate)
        if !request.isSending { request.gate = gate }
        request.isOpen = true
        try keep(request, for: agent)
    }

    public func write(_ content: QueuedMessage.Content, for agent: String) throws {
        guard var request = requests[agent], !request.isSending else { return }
        (request.content, request.problem) = (content, nil)
        try keep(request, for: agent)
    }

    public func close(_ agent: String) throws {
        guard var request = requests[agent] else { return }
        request.isOpen = false
        try keep(request.isBlank ? nil : request, for: agent)
    }

    public func dropBlank(_ agent: String) throws {
        if requests[agent]?.isBlank == true { try keep(nil, for: agent) }
    }

    func begin(_ agent: String) throws -> Command? {
        guard var request = requests[agent], !request.isSending, !request.isBlank else {
            return nil
        }
        (request.isSending, request.problem) = (true, nil)
        try keep(request, for: agent)
        return request.command(for: agent)
    }

    func fail(_ agent: String, with problem: CommandError?) throws {
        guard var request = requests[agent] else { return }
        (request.isSending, request.problem, request.isOpen) = (false, problem, true)
        try keep(request, for: agent)
    }

    func finish(_ agent: String) throws {
        if requests[agent] != nil { try keep(nil, for: agent) }
    }

    func keep(only agents: [Agents.Agent]) throws {
        let gone = Set(requests.keys).subtracting(agents.map(\.id))
        guard !gone.isEmpty else { return }
        for agent in gone { requests[agent] = nil }
        try store.save(requests)
    }

    func release() { requests = [:] }

    private func keep(_ request: ChangeRequest?, for agent: String) throws {
        requests[agent] = request
        try store.save(requests)
    }
}
