import Foundation
import HarnessProtocol
import HarnessTesting
import Testing

@testable import HarnessSync

@MainActor
@Suite(.timeLimit(.minutes(1)))
final class SyncClientTests {
    private let daemon = FakeDaemon()
    private let clock = ManualClock()
    private let directory = FileManager.default.temporaryDirectory
        .appending(path: UUID().uuidString)

    isolated deinit {
        try? FileManager.default.removeItem(at: directory)
    }

    private func launch() throws -> SyncClient {
        let endpoint = Endpoint(url: URL(string: "http://100.64.0.7:4870")!, token: "secret")
        let client = try SyncClient(
            endpoint: endpoint, build: "0.1.0", store: LocalStore(directory: directory),
            transport: daemon, clock: clock, timing: .init())
        client.start()
        return client
    }

    private func online(seq: Int = 1) async throws -> (SyncClient, FakeLink) {
        let client = try launch()
        let link = await daemon.accept()
        _ = await link.hello()
        link.welcome()
        link.snapshot(seq)
        await until { client.link == .online && client.hasState }
        return (client, link)
    }

    private func reconnect(
        _ client: SyncClient, after delay: Duration = .milliseconds(250)
    ) async -> (FakeLink, Sent?) {
        await clock.advance(by: delay)
        let link = await daemon.accept()
        return (link, await link.hello())
    }

    @Test func appliesEventsAfterTheSnapshotEvenWhenTheSequenceJumps() async throws {
        let (client, link) = try await online(seq: 5)
        link.busy(4)
        link.busy(900)
        await until { client.workspace.chat.chiefBusy }
        link.busy(900, false)
        link.busy(901, false)
        await until { !client.workspace.chat.chiefBusy }
        client.stop()
    }

    @Test func resumesFromTheLastEventWithTheSameIdentity() async throws {
        let client = try launch()
        let first = await daemon.accept()
        let hello = await first.hello()
        #expect(hello?.lastSeq == nil)
        first.welcome()
        first.snapshot(5)
        first.busy(8)
        await until { client.workspace.chat.chiefBusy }
        first.drop()
        let (_, resumed) = await reconnect(client)
        #expect(resumed?.lastSeq == 8)
        #expect(resumed?.clientId == hello?.clientId)
        client.stop()
    }

    @Test func aShortDropNeverLooksDisconnected() async throws {
        let (client, link) = try await online()
        link.drop()
        await until { client.link == .connecting }
        let (next, _) = await reconnect(client)
        next.welcome()
        await until { client.link == .online }
        client.stop()
    }

    @Test func saysOfflineOnlyAfterTheGracePeriod() async throws {
        let (client, link) = try await online()
        daemon.refuse(.silent)
        link.drop()
        await until { client.link == .connecting }
        await clock.advance(by: .seconds(3))
        await until { client.link == .offline }
        client.stop()
    }

    @Test func sendsWhatWasWrittenOfflineOnceAndInOrder() async throws {
        let client = try launch()
        try client.say(.text("uno"))
        try client.say(.text("dos"))
        let link = await daemon.accept()
        _ = await link.hello()
        link.welcome()
        #expect(await link.command()?.summary == "1 send uno")
        #expect(await link.command()?.summary == "2 send dos")
        link.reply(1)
        link.reply(2)
        await until { client.outbox.isEmpty }
        client.stop()
    }

    @Test func repeatsAnUnansweredMessageWithTheSameID() async throws {
        let (client, link) = try await online()
        try client.say(.text("una vez"))
        #expect(await link.command()?.summary == "1 send una vez")
        link.drop()
        let (next, _) = await reconnect(client)
        next.welcome()
        #expect(await next.command()?.summary == "1 send una vez")
        client.stop()
    }

    private let recording = QueuedMessage.Content.audio(
        mime: "audio/mp4", data: Data([1, 2, 3]), durationMs: 4200)

    private func reviewing() async throws -> (SyncClient, FakeLink) {
        let (client, link) = try await online()
        link.agent(2, "nori")
        await until { !client.workspace.agents.agents.isEmpty }
        try client.requests.open("nori", gate: "g-1")
        try client.requests.write(recording, for: "nori")
        return (client, link)
    }

    private func relaunched() throws -> ChangeRequest? {
        let client = try launch()
        defer { client.stop() }
        return client.requests["nori"]
    }

    @Test func keepsARecordedChangeRequestUntilTheDaemonConfirms() async throws {
        let (client, link) = try await reviewing()
        let first = Task { try await client.requestChanges(from: "nori") }
        let sent = try #require(await link.command())
        #expect(sent.command?.command.type == "request_changes_audio")
        #expect(sent.command?.command.data?.gate == "g-1")
        #expect(sent.command?.command.data?.dataB64 == "AQID")
        #expect(client.requests["nori"]?.isSending == true)
        #expect(try await !client.requestChanges(from: "nori"))
        try client.requests.close("nori")
        link.reply(try #require(sent.id), error: "no se entendió")
        await #expect(throws: CommandError.rejected("no se entendió")) { try await first.value }
        let kept = try #require(client.requests["nori"])
        #expect(kept.content == recording && kept.problem == .rejected("no se entendió"))
        #expect(kept.isOpen && !kept.isSending)

        let second = Task { try await client.requestChanges(from: "nori") }
        link.reply(try #require(await link.command()?.id))
        #expect(try await second.value)
        #expect(client.requests["nori"] == nil)
        client.stop()
        #expect(try relaunched() == nil)
    }

    @Test func aChangeRequestSurvivesALostLinkAndAClosedApp() async throws {
        let (client, link) = try await reviewing()
        let lost = Task { try await client.requestChanges(from: "nori") }
        _ = await link.command()
        link.drop()
        await #expect(throws: CommandError.unconfirmed) { try await lost.value }
        #expect(client.requests["nori"]?.problem == .unconfirmed)
        await #expect(throws: CommandError.offline) {
            try await client.requestChanges(from: "nori")
        }
        let (next, _) = await reconnect(client)
        next.welcome()
        await until { client.link == .online }
        let closed = Task { try await client.requestChanges(from: "nori") }
        _ = await next.command()
        try client.requests.close("nori")
        client.stop()
        await #expect(throws: CommandError.unconfirmed) { try await closed.value }
        let kept = try #require(try relaunched())
        #expect(kept.content == recording && kept.problem == .unconfirmed)
        #expect(kept.isOpen && !kept.isSending)
    }

    @Test func aChangeRequestNeverOutlivesItsAgentOrTheSession() async throws {
        let (client, link) = try await reviewing()
        link.removeAgent(3, "nori")
        await until { client.workspace.agents.agents.isEmpty }
        await until { client.requests["nori"] == nil }
        link.agent(4, "nori")
        await until { !client.workspace.agents.agents.isEmpty }
        try client.requests.open("nori", gate: "g-2")
        try client.requests.write(recording, for: "nori")
        let pending = Task { try await client.requestChanges(from: "nori") }
        _ = await link.command()
        client.stop()
        try LocalStore(directory: directory).clear()
        await #expect(throws: CommandError.unconfirmed) { try await pending.value }
        #expect(try relaunched() == nil)
    }

    @Test func aSnapshotWithoutTheAgentDeletesItsChangeRequest() async throws {
        let (client, link) = try await reviewing()
        link.drop()
        let (next, _) = await reconnect(client)
        next.welcome()
        next.snapshot(9)
        await until { client.requests["nori"] == nil }
        client.stop()
        #expect(try relaunched() == nil)
    }

    @Test func aClosedChangeRequestKeepsWhatWasWrittenForTheNextGate() async throws {
        let (client, link) = try await online()
        let requests = client.requests
        try requests.open("nori", gate: "g-1")
        #expect(try await !client.requestChanges(from: "nori"))
        try requests.close("nori")
        #expect(requests["nori"] == nil)
        try requests.open("nori", gate: "g-1")
        try requests.write(.text(" falta DELETE "), for: "nori")
        try requests.close("nori")
        try requests.open("nori", gate: "g-2")
        let answer = Task { try await client.requestChanges(from: "nori") }
        let sent = try #require(await link.command())
        #expect(sent.command?.command.data?.gate == "g-2")
        #expect(sent.command?.command.data?.note == "falta DELETE")
        link.reply(try #require(sent.id))
        #expect(try await answer.value)
        client.stop()
    }

    private func hold(in client: SyncClient) -> ChangeRequest.Hold? {
        guard let agent = client.workspace.agents.agents.first else { return nil }
        return client.requests[agent.id]?.hold(for: agent)
    }

    @Test func aRecordedReplyWaitsUntilItsAgentFinishes() async throws {
        let (client, link) = try await online()
        link.agent(2, "nori", status: "done")
        await until { !client.workspace.agents.agents.isEmpty }
        try client.requests.open("nori", gate: nil)
        try client.requests.write(recording, for: "nori")
        #expect(hold(in: client) == nil)
        link.agent(3, "nori", status: "running")
        await until { self.hold(in: client) == .working }
        link.agent(4, "nori", gate: "g-1")
        await until { self.hold(in: client) == .changedGate }
        link.agent(5, "nori", status: "done")
        await until { self.hold(in: client) == nil }

        let reply = Task { try await client.requestChanges(from: "nori") }
        let sent = try #require(await link.command())
        #expect(sent.command?.command.type == "request_changes_audio")
        #expect(sent.command?.command.data?.dataB64 == "AQID")
        #expect(sent.command?.command.data?.gate == nil)
        #expect(client.requests["nori"]?.content == recording)
        link.reply(try #require(sent.id))
        #expect(try await reply.value)
        #expect(client.requests["nori"] == nil)
        client.stop()
    }

    @Test func aRecordingForAClosedGateNeverBecomesAReply() async throws {
        let (client, link) = try await reviewing()
        link.agent(3, "nori", gate: "g-1")
        await until { self.hold(in: client) == nil }
        link.agent(4, "nori", status: "done")
        await until { self.hold(in: client) == .closedGate }
        try client.requests.close("nori")
        #expect(client.requests["nori"]?.content == recording)
        try client.requests.open("nori", gate: nil)
        #expect(client.requests["nori"]?.isBlank == true)
        client.stop()
    }

    @Test func keepsTheQueueAndNeverReusesAnIDAfterRelaunch() async throws {
        let first = try launch()
        try first.say(.text("luego"))
        first.stop()
        let second = try launch()
        #expect(second.outbox.map(\.content) == [.text("luego")])
        try second.say(.text("después"))
        #expect(second.outbox.map(\.id) == [1, 2])
        second.stop()
    }

    @Test func showsWhyAMessageWasRejectedAndRetriesItAsANewOne() async throws {
        let (client, link) = try await online()
        try client.say(.text("hola"))
        _ = await link.command()
        link.reply(1, error: "sin proveedor")
        await until { client.outbox.first?.error == "sin proveedor" }
        try client.retry(client.outbox[0])
        #expect(await link.command()?.summary == "2 send hola")
        client.stop()
    }

    @Test func aRefusedVoiceNoteStaysWithItsReasonUntilTheOwnerSendsItAgain() async throws {
        let (first, link) = try await online()
        try first.say(recording)
        link.reply(try #require(await link.command()?.id), error: "nadie puede oírla")
        await until { first.outbox.first?.error == "nadie puede oírla" }
        first.stop()

        let (second, next) = try await online()
        let kept = try #require(second.outbox.first)
        #expect(kept.content == recording && kept.error == "nadie puede oírla")
        try second.retry(kept)
        let sent = try #require(await next.command())
        #expect(sent.id == 2 && sent.command?.command.type == "send_audio")
        #expect(sent.command?.command.data?.dataB64 == "AQID")
        next.reply(2)
        await until { second.outbox.isEmpty }
        second.stop()
    }

    @Test func anApprovalIsNeverQueued() async throws {
        let client = try launch()
        let approval = Command.agents(.approveGate(agent: "nori", gate: "g-1"))
        await #expect(throws: CommandError.offline) { try await client.perform(approval) }
        let link = await daemon.accept()
        _ = await link.hello()
        link.welcome()
        await until { client.link == .online }
        try client.say(.text("hola"))
        #expect(await link.command()?.command?.command.type == "send")
        client.stop()
    }

    @Test func anApprovalWithoutAnswerIsUnconfirmedAndNotRepeated() async throws {
        let (client, link) = try await online()
        let approval = Task {
            try await client.perform(.agents(.approveGate(agent: "nori", gate: "g-1")))
        }
        #expect(await link.command()?.command?.command.data?.gate == "g-1")
        link.drop()
        await #expect(throws: CommandError.unconfirmed) { try await approval.value }
        let (next, _) = await reconnect(client)
        next.welcome()
        await until { client.link == .online }
        try client.say(.text("hola"))
        #expect(await next.command()?.command?.command.type == "send")
        client.stop()
    }

    @Test func aRejectedCommandCarriesTheReason() async throws {
        let (client, link) = try await online()
        let command = Task { try await client.perform(.connectors(.connect(server: "x"))) }
        _ = await link.command()
        link.reply(1, error: "not found: x")
        await #expect(throws: CommandError.rejected("not found: x")) { try await command.value }
        client.stop()
    }

    @Test func anUnknownEventBeforeSnapshotIsIgnored() async throws {
        let client = try launch()
        let link = await daemon.accept()
        _ = await link.hello()
        link.welcome()
        await until { client.link == .online }
        link.say(#"{"type":"event","seq":3,"event":{"domain":"calendar","event":{"type":"x"}}}"#)
        try client.say(.text("ping"))
        _ = await link.command()
        link.reply(1)
        await until { client.outbox.isEmpty }
        #expect(client.link == .online)
        link.drop()
        let (_, resumed) = await reconnect(client)
        #expect(resumed?.lastSeq == nil)
        client.stop()
    }

    @Test func anUnknownEventAdvancesSequenceAndStaysOnline() async throws {
        let (client, link) = try await online(seq: 5)
        link.say(#"{"type":"event","seq":6,"event":{"domain":"calendar","event":{"type":"x"}}}"#)
        link.say(
            #"{"type":"event","seq":7,"event":{"domain":"agents","event":{"type":"future_tool_call","data":{"agent":"a1"}}}}"#
        )
        link.busy(8)
        await until { client.workspace.chat.chiefBusy }
        #expect(client.link == .online)
        link.say(
            #"{"type":"event","seq":9,"event":{"domain":"agents","event":{"type":"future_tool_call","data":{"agent":"a2"}}}}"#
        )
        link.say(#"{"type":"event","seq":4,"event":{"domain":"calendar","event":{"type":"old"}}}"#)
        try client.say(.text("barrier"))
        _ = await link.command()
        link.reply(1)
        await until { client.outbox.isEmpty }
        try await client.enterBackground()
        let saved = try #require(try LocalStore(directory: directory).loadWorkspace())
        #expect(saved.seq == 9)
        link.drop()
        let (_, resumed) = await reconnect(client)
        #expect(resumed?.lastSeq == 9)
        client.stop()
    }

    @Test func rapidEventsCoalesceWorkspaceSavesAndFlushOnBackground() async throws {
        let (client, link) = try await online(seq: 5)
        let store = try LocalStore(directory: directory)
        await clock.advance(by: .seconds(15))
        for _ in 0..<200 where store.loadWorkspace()?.seq != 5 {
            try await Task.sleep(for: .milliseconds(10))
        }
        #expect(store.loadWorkspace()?.seq == 5)
        link.busy(6, true)
        link.busy(7, false)
        link.agent(8, "nori")
        await until { !client.workspace.agents.agents.isEmpty }
        #expect(clock.isSleeping(for: .seconds(15)))
        #expect(store.loadWorkspace()?.seq == 5)
        await clock.advance(by: .seconds(15))
        for _ in 0..<200 where store.loadWorkspace()?.seq != 8 {
            try await Task.sleep(for: .milliseconds(10))
        }
        #expect(store.loadWorkspace()?.seq == 8)
        link.busy(9, true)
        await until { client.workspace.chat.chiefBusy }
        try await client.enterBackground()
        let saved = try #require(store.loadWorkspace())
        #expect(saved.seq == 9)
        #expect(saved.state.chat.chiefBusy)
        client.stop()
    }

    @Test func aMessageOfANewerDaemonIsIgnored() async throws {
        let (client, link) = try await online(seq: 5)
        link.say(#"{"type":"weather","data":{"sky":"clear"}}"#)
        link.busy(6)
        await until { client.workspace.chat.chiefBusy }
        #expect(client.link == .online)
        client.stop()
    }

    @Test func anotherProtocolKeepsTheLastStateReadOnly() async throws {
        let (client, link) = try await online()
        link.busy(2)
        await until { client.workspace.chat.chiefBusy }
        link.say(#"{"type":"update_required","build":"9.0.0"}"#)
        await until { client.link == .incompatible }
        #expect(client.isReadOnly)
        #expect(client.workspace.chat.chiefBusy)
    }

    @Test func aRevokedTokenStopsTheClient() async throws {
        daemon.refuse(.unauthorized)
        let client = try launch()
        await until { client.link == .unauthorized }
    }

    @Test func comingBackReplacesADeadConnectionWithoutLookingOffline() async throws {
        let (client, link) = try await online()
        link.goSilent()
        try await client.enterBackground()
        let foreground = Task { await client.enterForeground() }
        await clock.advance(by: .milliseconds(1500))
        await foreground.value
        await until { client.link == .connecting }
        let (next, _) = await reconnect(client)
        next.welcome()
        await until { client.link == .online }
        client.stop()
    }

    @Test func tellsTheDaemonWhetherTheOwnerIsLooking() async throws {
        let (client, link) = try await online()
        #expect(await link.next("set_active")?.active == true)
        try await client.enterBackground()
        #expect(await link.next("set_active")?.active == false)
        link.drop()
        let (next, _) = await reconnect(client)
        next.welcome()
        #expect(await next.next("set_active")?.active == false)
        await until { client.link == .online }
        await client.enterForeground()
        #expect(await next.next("set_active")?.active == true)
        client.stop()
    }

    @Test func aDaemonThatStopsAnsweringIsReplaced() async throws {
        let (client, link) = try await online()
        link.goSilent()
        await clock.advance(by: .seconds(10))
        await clock.advance(by: .seconds(30))
        let (next, _) = await reconnect(client)
        next.welcome()
        await until { client.link == .online }
        client.stop()
    }

    @Test func waitsLongerWhileNoSessionProvesHealthy() async throws {
        let (client, first) = try await online()
        first.drop()
        let (second, _) = await reconnect(client)
        second.welcome()
        await until { client.link == .online }
        second.drop()
        let (third, _) = await reconnect(client, after: .milliseconds(500))
        third.welcome()
        await until { client.link == .online }
        await clock.advance(by: .seconds(10))
        await clock.untilSleeping(for: .seconds(10))
        third.drop()
        _ = await reconnect(client)
        client.stop()
    }

    @Test func aDropInTheBackgroundIsNotShownAsOffline() async throws {
        let (client, link) = try await online()
        try await client.enterBackground()
        link.drop()
        await until { client.link == .connecting }
        await clock.untilSleeping(for: .milliseconds(250))
        #expect(!clock.isSleeping(for: .seconds(3)))
        await client.enterForeground()
        await clock.untilSleeping(for: .seconds(3))
        #expect(client.link == .connecting)
        client.stop()
    }

    @Test func aRecordingSurvivesARelaunchAndKeepsItsID() async throws {
        let audio = QueuedMessage.Content.audio(
            mime: "audio/mp4", data: Data([1, 2, 255]), durationMs: 4200)
        let first = try launch()
        _ = await daemon.accept()
        try first.say(audio)
        first.stop()
        let second = try launch()
        let link = await daemon.accept()
        _ = await link.hello()
        link.welcome()
        let sent = await link.command()
        #expect(sent?.id == 1)
        #expect(sent?.command?.command.type == "send_audio")
        #expect(sent?.command?.command.data?.dataB64 == "AQL/")
        second.stop()
    }

    @Test func aForgottenPhoneIgnoresALateSaveAndTakesANewIdentity() async throws {
        let client = try launch()
        let link = await daemon.accept()
        let identity = await link.hello()?.clientId
        link.welcome()
        link.snapshot(5)
        await until { client.hasState }
        try await client.enterBackground()
        client.stop()
        let store = try LocalStore(directory: directory)
        let late = try #require(store.loadWorkspace())
        try store.clear()
        try await store.save(late)
        let next = try launch()
        #expect(!next.hasState)
        let hello = await daemon.accept().hello()
        #expect(hello?.lastSeq == nil)
        #expect(hello?.clientId != identity)
        next.stop()
    }

    @Test func startsAgainAfterStopping() async throws {
        let (client, _) = try await online()
        client.stop()
        client.start()
        let link = await daemon.accept()
        _ = await link.hello()
        link.welcome()
        await until { client.link == .online }
        await client.enterForeground()
        #expect(client.link == .online)
        client.stop()
    }

    @Test func opensWithTheSavedStateAndResumesFromIt() async throws {
        let (first, link) = try await online(seq: 5)
        link.busy(6)
        await until { first.workspace.chat.chiefBusy }
        try await first.enterBackground()
        first.stop()
        let second = try launch()
        #expect(second.hasState)
        #expect(second.workspace.chat.chiefBusy)
        #expect(await daemon.accept().hello()?.lastSeq == 6)
        second.stop()
    }
}
