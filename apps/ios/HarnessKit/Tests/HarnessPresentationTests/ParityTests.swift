import Foundation
import HarnessProtocol
import Testing

@testable import HarnessPresentation

struct ParityTests {
    @Test func fileTargetParsesLineRangesAndBasenames() {
        let single = FileTarget.parse("file:///Users/dev/app/Sources/ChatView.swift#L42")
        #expect(single?.path == "/Users/dev/app/Sources/ChatView.swift")
        #expect(single?.fileName == "ChatView.swift")
        #expect(single?.lineStart == 42)
        #expect(single?.lineEnd == nil)
        #expect(single?.displayLabel == "ChatView.swift:42")
        #expect(single?.containsLine(42) == true)
        #expect(single?.containsLine(43) == false)

        let ranged = FileTarget.parse("file:///tmp/my%20file.rs#L10-L24")
        #expect(ranged?.path == "/tmp/my file.rs")
        #expect(ranged?.displayLabel == "my file.rs:10-24")
        #expect(ranged?.containsLine(15) == true)
        #expect(ranged?.containsLine(25) == false)

        let emptyFrag = FileTarget.parse("file:///tmp/a.swift#")
        #expect(emptyFrag?.path == "/tmp/a.swift")
        #expect(emptyFrag?.lineStart == nil)

        let dashFrag = FileTarget.parse("file:///tmp/a.swift#-")
        #expect(dashFrag?.path == "/tmp/a.swift")
        #expect(dashFrag?.lineStart == nil)
    }

    @Test func markdownHidesRawFileUrlsBehindBasenameLabels() {
        let blocks = Markdown.blocks("See file:///tmp/demo/App.swift#L12 and [notes](file:///tmp/notes.md)")
        guard case .paragraph(let runs) = blocks.first else {
            Issue.record("expected paragraph")
            return
        }
        let plain = runs.map(\.text).joined()
        #expect(!plain.contains("file://"))
        #expect(plain.contains("App.swift:12"))
        #expect(plain.contains("notes"))
        let links = runs.compactMap(\.style.link)
        #expect(links.count == 2)
        #expect(links[0].scheme == "file")
    }

    @Test func agentProgressTracksOnlyRealPlanSteps() throws {
        var agent = try Wire.decoder().decode(
            Agents.Agent.self,
            from: Data(
                #"{"id":"a1","name":"Milo","folder":"app","provider":"anthropic","task":"Build","status":"running","started_at":1,"output":"","avatar":{"shape":"milo","color":"blue"}}"#
                    .utf8))
        #expect(AgentProgressModel.build(for: agent) == nil)
        agent.plan = [
            .init(title: "Audit", status: .completed),
            .init(title: "Implement", status: .inProgress),
            .init(title: "Verify", status: .pending),
        ]
        let model = try #require(AgentProgressModel.build(for: agent))
        #expect(model.remaining == 2)
        #expect(!model.isDone)
        #expect(model.steps.count == 3)
        #expect(model.steps[0].state == .done)
        #expect(model.steps[1].state == .active)
        #expect(model.steps[2].state == .pending)
    }

    @Test func composerPickerDetectsProjectsMentionsAndCommands() {
        let proj = ComposerPicker.trigger(in: "work on #man")
        #expect(proj?.kind == .project)
        #expect(proj?.query == "man")
        #expect(ComposerPicker.insertProject("mango", in: "work on #man") == "work on #mango ")

        let mention = ComposerPicker.trigger(in: "ask @buil")
        #expect(mention?.kind == .mention)
        #expect(mention?.query == "buil")
        #expect(ComposerPicker.insertMention("Builder", in: "ask @buil") == "ask @Builder ")

        let cmd = ComposerPicker.trigger(in: "/comp")
        #expect(cmd?.kind == .command)
        #expect(cmd?.query == "comp")
        #expect(ComposerPicker.insertCommand("compact", in: "/comp") == "/compact ")
    }

    @Test func composerPickerFiltersBotGroupMentions() throws {
        let sol = try JSONDecoder.harness.decode(
            Agents.Agent.self,
            from: Data(
                """
                {"id":"bot-sol","name":"Sol","folder":"sonata","provider":"google","status":"done",
                 "bot":{"role":"Growth analyst","soul":"","instructions":"","expression":"neutral","notifications":true,"paused":false}}
                """.utf8))
        let vera = try JSONDecoder.harness.decode(
            Agents.Agent.self,
            from: Data(
                """
                {"id":"bot-vera","name":"Vera","folder":"shield","provider":"anthropic","status":"done",
                 "bot":{"role":"Security","soul":"","instructions":"","expression":"neutral","notifications":true,"paused":false}}
                """.utf8))
        let all = ComposerPicker.botGroupMentions(members: [sol, vera], query: "", search: "")
        #expect(all.map(\.name) == ["Sol", "Vera"])
        #expect(all[0].detail == "Growth analyst · #sonata")
        let filtered = ComposerPicker.botGroupMentions(
            members: [sol, vera], query: "so", search: "")
        #expect(filtered.map(\.id) == ["bot-sol"])
    }
}
