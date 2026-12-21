import Foundation
import HarnessProtocol
import Testing

@testable import HarnessSync

private let environment = ProcessInfo.processInfo.environment

@MainActor
@Suite(
    .enabled(if: environment["MANGO_HARNESS_URL"] != nil), .timeLimit(.minutes(1)))
struct LiveDaemonTests {
    private func owner() throws -> Endpoint {
        let url = try #require(environment["MANGO_HARNESS_URL"].flatMap(URL.init(string:)))
        return Endpoint(url: url, token: environment["MANGO_HARNESS_TOKEN"] ?? "")
    }

    private func connect(_ device: String, to endpoint: Endpoint) throws -> SyncClient {
        let directory = FileManager.default.temporaryDirectory
            .appending(path: "\(device)-\(UUID().uuidString)")
        let client = try SyncClient(
            endpoint: endpoint, build: "ios-test", store: LocalStore(directory: directory))
        client.start()
        return client
    }

    @Test(.enabled(if: environment["MANGO_HARNESS_LINK"] != nil))
    func aPairedPhoneSyncsUntilItIsRevoked() async throws {
        let link = try #require(environment["MANGO_HARNESS_LINK"].flatMap(PairingLink.init))
        let endpoint = try await link.redeem(as: "iPhone de prueba")
        await #expect(throws: PairingError.refused) { try await link.redeem(as: "Otro") }
        let phone = try connect("paired", to: endpoint)
        await until { phone.link == .online && phone.workspace.settings.devices.count == 1 }
        let device = try #require(phone.workspace.settings.devices.first)
        #expect(device.name == "iPhone de prueba")
        try? await phone.perform(.settings(.revokeDevice(id: device.id)))
        await until { phone.link == .unauthorized }
    }

    @Test func twoPhonesShareTheStateOfARealDaemon() async throws {
        let first = try connect("first", to: owner())
        let second = try connect("second", to: owner())
        await until { first.hasState && second.hasState && first.link == .online }
        let id = "ios-\(UUID().uuidString.prefix(8))"
        let project = Settings.Project(
            id: id, name: "iOS", path: "~/code/ios", instructions: "Hola, ñandú")
        try await first.perform(.settings(.upsertProject(project)))
        await until { second.workspace.settings.projects.contains(project) }
        #expect(first.workspace.state == second.workspace.state)

        first.stop()
        try await second.perform(.settings(.removeProject(id: id)))
        first.start()
        await until { !first.workspace.settings.projects.contains(project) }
        await #expect(throws: CommandError.self) {
            try await second.perform(.agents(.approveGate(agent: "none", gate: "none")))
        }
        first.stop()
        second.stop()
    }
}
