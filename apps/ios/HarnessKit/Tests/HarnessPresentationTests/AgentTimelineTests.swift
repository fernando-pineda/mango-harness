import Foundation
import HarnessProtocol
import Testing

@testable import HarnessPresentation

private func makeLine(
    _ id: String,
    sender: Agents.MessageSender = .agent,
    text: String = "hi",
    error: String? = nil,
    scheduledRun: Agents.ScheduledRunNotice? = nil,
    agentCompletion: Agents.AgentCompletionNotice? = nil
) -> AgentChatLine {
    AgentChatLine(
        id: id,
        sender: sender,
        text: text,
        attachments: [],
        error: error,
        scheduledRun: scheduledRun,
        agentCompletion: agentCompletion)
}

private func makeTool(
    _ id: String,
    status: ToolCallStatus = .done,
    startedAt: Int = 1000,
    finishedAt: Int? = 2000,
    afterMessage: String? = nil
) -> AgentToolCall {
    AgentToolCall(
        id: id,
        kind: .running,
        title: "Tool \(id)",
        status: status,
        startedAt: startedAt,
        finishedAt: finishedAt,
        afterMessage: afterMessage)
}

private func makeThinking(
    _ id: String,
    active: Bool = false,
    startedAt: Int = 1000,
    finishedAt: Int? = 1500,
    afterMessage: String? = nil
) -> AgentThinkingSegment {
    AgentThinkingSegment(
        id: id,
        text: "Thought \(id)",
        startedAt: startedAt,
        finishedAt: finishedAt,
        active: active,
        afterMessage: afterMessage)
}

private func decodeAgent(_ json: String) throws -> Agents.Agent {
    try Wire.decoder().decode(Agents.Agent.self, from: Data(json.utf8))
}

private func decodeNotice<T: Decodable>(_ type: T.Type, _ json: String) throws -> T {
    try Wire.decoder().decode(type, from: Data(json.utf8))
}

struct AgentTimelineTests {
    @Test func singleToolAndSingleThinkingStayStandalone() {
        let m1 = makeLine("m1", sender: .owner, text: "go")
        let m2 = makeLine("m2", sender: .agent, text: "done")
        let t1 = makeThinking("t1", startedAt: 100, finishedAt: 200, afterMessage: "m1")
        let c1 = makeTool("c1", startedAt: 300, finishedAt: 400, afterMessage: "m2")
        let activity = AgentActivityResponse(toolCalls: [c1], thinking: [t1])

        let entries = AgentTimeline.build(
            lines: [m1, m2],
            messageIDs: ["m1", "m2"],
            activity: activity,
            agentStatus: .done)

        #expect(entries == [.message(m1), .thinking(t1), .message(m2), .toolCall(c1)])
    }

    @Test func consecutiveToolsAndInterleavedThinkingMergeIntoGroup() {
        let m1 = makeLine("m1", sender: .owner)
        let t1 = makeThinking("t1", startedAt: 100, finishedAt: 200, afterMessage: "m1")
        let c1 = makeTool("c1", status: .done, startedAt: 200, finishedAt: 500, afterMessage: "m1")
        let t2 = makeThinking(
            "t2", active: true, startedAt: 500, finishedAt: nil, afterMessage: "m1")
        let c2 = makeTool(
            "c2", status: .running, startedAt: 600, finishedAt: nil, afterMessage: "m1")
        let c3 = makeTool(
            "c3", status: .failed, startedAt: 650, finishedAt: 700, afterMessage: "m1")
        let activity = AgentActivityResponse(toolCalls: [c3, c1, c2], thinking: [t2, t1])

        let entries = AgentTimeline.build(
            lines: [m1],
            messageIDs: ["m1"],
            activity: activity,
            agentStatus: .running)

        #expect(entries.count == 2)
        guard case .activityGroup(let group) = entries[1] else {
            Issue.record("Expected activityGroup")
            return
        }
        #expect(group.id == "grp:2:m1:t:t1")
        #expect(entries[1].id == "group-grp:2:m1:t:t1")
        #expect(group.items.map(\.id) == [
            "thinking-t1", "tool-c1", "thinking-t2", "tool-c2", "tool-c3",
        ])
        #expect(group.toolCount == 3)
        #expect(group.thinkingCount == 2)
        #expect(group.doneToolCount == 1)
        #expect(group.runningToolCount == 1)
        #expect(group.failedToolCount == 1)
        #expect(group.activeThinkingCount == 1)
        #expect(group.liveCount == 2)
        #expect(group.settledCount == 3)
        #expect(group.isActive)
        #expect(group.glyph == .running)
        #expect(!group.allToolsRunningWithoutFailure)
    }

    @Test func messagesAndNoticesAndErrorsActAsHardBoundaries() throws {
        let scheduled = try decodeNotice(
            Agents.ScheduledRunNotice.self,
            #"{"task_id":"tsk","task_name":"Nightly","run_id":"r1","at":10,"status":"done"}"#)
        let completion = try decodeNotice(
            Agents.AgentCompletionNotice.self,
            #"{"agent_id":"a1","agent_name":"Helper","folder":"app","status":"done","at":20}"#)

        let taskFallback = makeLine("task-0", sender: .chief, text: "Start")
        let owner = makeLine("m-owner", sender: .owner, text: "Wait")
        let chief = makeLine("m-chief", sender: .chief, text: "Note")
        let agentMsg = makeLine("m-agent", sender: .agent, text: "Update")
        let schedLine = makeLine("m-sched", sender: .agent, text: "", scheduledRun: scheduled)
        let compLine = makeLine("m-comp", sender: .agent, text: "", agentCompletion: completion)
        let errLine = makeLine("m-err", sender: .agent, text: "", error: "Boom")
        let answerFallback = makeLine("task-1", sender: .agent, text: "Answer")
        let noteFallback = makeLine("task-note", sender: .agent, text: "Note")

        let lines = [
            taskFallback, owner, chief, agentMsg, schedLine, compLine, errLine, answerFallback,
            noteFallback,
        ]
        let realIDs: Set<String> = ["m-owner", "m-chief", "m-agent", "m-sched", "m-comp", "m-err"]
        let activity = AgentActivityResponse(
            toolCalls: [
                makeTool("h1", startedAt: 10, afterMessage: nil),
                makeTool("h2", startedAt: 20, afterMessage: nil),
                makeTool("t0", startedAt: 25, afterMessage: "task-0"),
                makeTool("o1", startedAt: 30, afterMessage: "m-owner"),
                makeTool("o2", startedAt: 40, afterMessage: "m-owner"),
                makeTool("ch1", startedAt: 50, afterMessage: "m-chief"),
                makeTool("ag1", startedAt: 60, afterMessage: "m-agent"),
                makeTool("sc1", startedAt: 70, afterMessage: "m-sched"),
                makeTool("co1", startedAt: 80, afterMessage: "m-comp"),
                makeTool("er1", startedAt: 90, afterMessage: "m-err"),
                makeTool("t1", startedAt: 100, afterMessage: "task-1"),
                makeTool("tn", startedAt: 110, afterMessage: "task-note"),
            ])

        let entries = AgentTimeline.build(
            lines: lines,
            messageIDs: realIDs,
            activity: activity,
            agentStatus: .done)

        // Head emits right after task-0, keeping distinct synthetic/nil anchors split.
        #expect(entries[0] == .message(taskFallback))
        #expect(entries[1].id == "group-grp:-:c:h1")
        #expect(entries[2].id == "tool-t0")
        #expect(entries[3].id == "tool-t1")
        #expect(entries[4].id == "tool-tn")
        #expect(entries[5] == .message(owner))
        #expect(entries[6].id == "group-grp:7:m-owner:c:o1")
        #expect(entries[7] == .message(chief))
        #expect(entries[8].id == "tool-ch1")
        #expect(entries[9] == .message(agentMsg))
        #expect(entries[10].id == "tool-ag1")
        #expect(entries[11] == .message(schedLine))
        #expect(entries[12].id == "tool-sc1")
        #expect(entries[13] == .message(compLine))
        #expect(entries[14].id == "tool-co1")
        #expect(entries[15] == .message(errLine))
        #expect(entries[16].id == "tool-er1")
        #expect(entries[17] == .message(answerFallback))
        #expect(entries[18] == .message(noteFallback))
    }

    @Test func unloadedAnchorsStaySplitAndPreserveCanonicalGroupIDAfterLoad() {
        let older = makeLine("m-old", sender: .owner, text: "older")
        let newer = makeLine("m-new", sender: .agent, text: "newer")
        let activity = AgentActivityResponse(
            toolCalls: [
                makeTool("a1", startedAt: 10, afterMessage: "m-old"),
                makeTool("a2", startedAt: 20, afterMessage: "m-old"),
                makeTool("b1", startedAt: 30, afterMessage: "m-other"),
                makeTool("b2", startedAt: 40, afterMessage: "m-other"),
            ])

        let beforeLoad = AgentTimeline.build(
            lines: [newer],
            messageIDs: ["m-new"],
            activity: activity,
            agentStatus: .done)
        #expect(beforeLoad.map(\.id) == [
            "group-grp:5:m-old:c:a1",
            "group-grp:7:m-other:c:b1",
            "m-new",
        ])

        let afterLoad = AgentTimeline.build(
            lines: [older, newer],
            messageIDs: ["m-old", "m-new"],
            activity: activity,
            agentStatus: .done)
        #expect(afterLoad.map(\.id) == [
            "group-grp:7:m-other:c:b1",
            "m-old",
            "group-grp:5:m-old:c:a1",
            "m-new",
        ])
    }

    @Test func canonicalGroupIDByteParityVectors() {
        let anchors: [(anchor: String?, expected: String)] = [
            (nil, "grp:-:t:x1"),
            ("m1", "grp:2:m1:t:x1"),
            ("a:b", "grp:3:a:b:t:x1"),
            ("é", "grp:2:é:t:x1"),
        ]
        for vector in anchors {
            let activity = AgentActivityResponse(
                toolCalls: [makeTool("c1", startedAt: 200, afterMessage: vector.anchor)],
                thinking: [makeThinking("x1", startedAt: 100, afterMessage: vector.anchor)])
            let lines = vector.anchor.map { [makeLine($0)] } ?? []
            let messageIDs: Set<String> = vector.anchor.map { [$0] } ?? []
            let entries = AgentTimeline.build(
                lines: lines,
                messageIDs: messageIDs,
                activity: activity,
                agentStatus: .done)
            guard case .activityGroup(let group) = entries.last else {
                Issue.record("Expected group for anchor \(String(describing: vector.anchor))")
                return
            }
            #expect(group.id == vector.expected)
        }
    }

    @Test func effectiveStatusRespectsAgentStatus() {
        #expect(AgentTimeline.effectiveToolStatus(.running, agentStatus: .planning) == .running)
        #expect(AgentTimeline.effectiveToolStatus(.running, agentStatus: .running) == .running)
        #expect(AgentTimeline.effectiveToolStatus(.running, agentStatus: .done) == .done)
        #expect(AgentTimeline.effectiveToolStatus(.running, agentStatus: .gate) == .done)
        #expect(AgentTimeline.effectiveToolStatus(.running, agentStatus: .failed) == .failed)
        #expect(AgentTimeline.effectiveToolStatus(.failed, agentStatus: .done) == .failed)
        #expect(AgentTimeline.effectiveToolStatus(.done, agentStatus: .failed) == .done)

        #expect(AgentTimeline.effectiveThinkingActive(true, agentStatus: .planning))
        #expect(AgentTimeline.effectiveThinkingActive(true, agentStatus: .running))
        #expect(!AgentTimeline.effectiveThinkingActive(true, agentStatus: .done))
        #expect(!AgentTimeline.effectiveThinkingActive(true, agentStatus: .gate))
        #expect(!AgentTimeline.effectiveThinkingActive(true, agentStatus: .failed))
        #expect(!AgentTimeline.effectiveThinkingActive(false, agentStatus: .running))
    }

    @Test func expansionAndPinnedLiveStateMatrix() {
        let settled = AgentActivityGroup(
            id: "g1",
            items: [
                .toolCall(makeTool("c1", status: .done)),
                .toolCall(makeTool("c2", status: .done)),
            ],
            toolCount: 2,
            thinkingCount: 0,
            runningToolCount: 0,
            failedToolCount: 0,
            doneToolCount: 2,
            activeThinkingCount: 0)
        #expect(!settled.effectiveExpanded(override: nil))
        #expect(settled.effectiveExpanded(override: true))
        #expect(!settled.effectiveExpanded(override: false))
        #expect(!settled.showsPinnedLive(effectiveExpanded: false))
        #expect(!settled.showsPinnedLive(effectiveExpanded: true))
        #expect(settled.glyph == .done)

        let allLive = AgentActivityGroup(
            id: "g2",
            items: [
                .toolCall(makeTool("c1", status: .running, finishedAt: nil)),
                .toolCall(makeTool("c2", status: .running, finishedAt: nil)),
            ],
            toolCount: 2,
            thinkingCount: 0,
            runningToolCount: 2,
            failedToolCount: 0,
            doneToolCount: 0,
            activeThinkingCount: 0)
        #expect(allLive.effectiveExpanded(override: nil))
        #expect(!allLive.effectiveExpanded(override: false))
        #expect(!allLive.showsPinnedLive(effectiveExpanded: true))
        #expect(!allLive.showsPinnedLive(effectiveExpanded: false))
        #expect(allLive.allToolsRunningWithoutFailure)
        #expect(allLive.glyph == .running)

        let mixedActive = AgentActivityGroup(
            id: "g3",
            items: [
                .toolCall(makeTool("c1", status: .done)),
                .toolCall(makeTool("c2", status: .running, finishedAt: nil)),
                .thinking(makeThinking("t1", active: true, finishedAt: nil)),
            ],
            toolCount: 2,
            thinkingCount: 1,
            runningToolCount: 1,
            failedToolCount: 0,
            doneToolCount: 1,
            activeThinkingCount: 1)
        #expect(!mixedActive.effectiveExpanded(override: nil))
        #expect(mixedActive.showsPinnedLive(effectiveExpanded: false))
        #expect(!mixedActive.showsPinnedLive(effectiveExpanded: true))
        #expect(
            mixedActive.liveItems(agentStatus: .running).map(\.id) == ["tool-c2", "thinking-t1"])

        let thinkingOnlyActive = AgentActivityGroup(
            id: "g4",
            items: [
                .thinking(makeThinking("t1", active: false)),
                .thinking(makeThinking("t2", active: true, finishedAt: nil)),
            ],
            toolCount: 0,
            thinkingCount: 2,
            runningToolCount: 0,
            failedToolCount: 0,
            doneToolCount: 0,
            activeThinkingCount: 1)
        #expect(thinkingOnlyActive.glyph == .activeThinking)

        let failedGroup = AgentActivityGroup(
            id: "g5",
            items: [
                .toolCall(makeTool("c1", status: .done)),
                .toolCall(makeTool("c2", status: .failed)),
            ],
            toolCount: 2,
            thinkingCount: 0,
            runningToolCount: 0,
            failedToolCount: 1,
            doneToolCount: 1,
            activeThinkingCount: 0)
        #expect(failedGroup.glyph == .failed)

        let settledThinking = AgentActivityGroup(
            id: "g6",
            items: [
                .thinking(makeThinking("t1", active: false)),
                .thinking(makeThinking("t2", active: false)),
            ],
            toolCount: 0,
            thinkingCount: 2,
            runningToolCount: 0,
            failedToolCount: 0,
            doneToolCount: 0,
            activeThinkingCount: 0)
        #expect(settledThinking.glyph == .settledThinking)
    }

    @Test func durationUsesMergedIntervalUnionAndIgnoresInvalidStarts() {
        let parallel = AgentActivityGroup(
            id: "p",
            items: [
                .toolCall(makeTool("c1", startedAt: 1000, finishedAt: 4000)),
                .toolCall(makeTool("c2", startedAt: 2000, finishedAt: 5000)),
            ],
            toolCount: 2,
            thinkingCount: 0,
            runningToolCount: 0,
            failedToolCount: 0,
            doneToolCount: 2,
            activeThinkingCount: 0)
        #expect(parallel.durationMs(nowMs: 10_000, agentStatus: .done) == 4000)

        let withGap = AgentActivityGroup(
            id: "g",
            items: [
                .toolCall(makeTool("c1", startedAt: 1000, finishedAt: 2500)),
                .toolCall(makeTool("c2", startedAt: 5000, finishedAt: 6200)),
                .toolCall(makeTool("c3", startedAt: 0, finishedAt: 9999)),
            ],
            toolCount: 3,
            thinkingCount: 0,
            runningToolCount: 0,
            failedToolCount: 0,
            doneToolCount: 3,
            activeThinkingCount: 0)
        #expect(withGap.durationMs(nowMs: 10_000, agentStatus: .done) == 2700)

        let liveTicking = AgentActivityGroup(
            id: "l",
            items: [
                .toolCall(makeTool("c1", status: .done, startedAt: 1000, finishedAt: 2000)),
                .toolCall(makeTool("c2", status: .running, startedAt: 1500, finishedAt: nil)),
            ],
            toolCount: 2,
            thinkingCount: 0,
            runningToolCount: 1,
            failedToolCount: 0,
            doneToolCount: 1,
            activeThinkingCount: 0)
        #expect(liveTicking.durationMs(nowMs: 4500, agentStatus: .running) == 3500)

        let noTiming = AgentActivityGroup(
            id: "n",
            items: [
                .toolCall(makeTool("c1", startedAt: 0, finishedAt: nil)),
                .toolCall(makeTool("c2", startedAt: -5, finishedAt: 100)),
            ],
            toolCount: 2,
            thinkingCount: 0,
            runningToolCount: 0,
            failedToolCount: 0,
            doneToolCount: 2,
            activeThinkingCount: 0)
        #expect(noTiming.durationMs(nowMs: 5000, agentStatus: .done) == nil)
    }

    @Test func noteRepeatsAnswerStripsAsciiAndUnicodeEllipses() {
        #expect(AgentTimeline.noteRepeatsAnswer("Finished work...", in: "Finished work cleanly"))
        #expect(
            AgentTimeline.noteRepeatsAnswer("Finished work\u{2026}", in: "Finished work cleanly"))
        #expect(
            AgentTimeline.noteRepeatsAnswer("Finished work ... \u{2026}  ", in: "Finished work!"))
        #expect(!AgentTimeline.noteRepeatsAnswer("... \u{2026}", in: "Anything"))
        #expect(!AgentTimeline.noteRepeatsAnswer("Different note", in: "Finished work"))
    }

    @Test func buildLinesUsesNoteRepeatsAnswerForFallbackNote() throws {
        let agent = try decodeAgent(
            #"""
            {
              "id": "a1",
              "name": "Helper",
              "folder": "app",
              "provider": "openai",
              "task": "Check status",
              "status": "done",
              "started_at": 100,
              "answer": "All checks passed cleanly.",
              "inspector": { "kind": "task", "note": "All checks passed…" }
            }
            """#)
        let lines = AgentTimeline.buildLines(for: agent, showTaskFallback: true)
        #expect(lines.map(\.id) == ["task-0", "task-1"])

        let withoutFallback = AgentTimeline.buildLines(for: agent, showTaskFallback: false)
        #expect(withoutFallback.isEmpty)
    }

    @Test(arguments: [
        (400, "0.4s"),
        (9900, "9.9s"),
        (10_000, "10s"),
        (59_000, "59s"),
        (60_000, "1m 00s"),
        (125_000, "2m 05s"),
    ])
    func formatDurationBuckets(ms: Int, expected: String) {
        #expect(AgentTimeline.formatDuration(ms) == expected)
    }

    @Test func edgeCasesTieBreakingEmptyAnchorActiveZeroDurationAndFailedNote() throws {
        // Equal startedAt puts thinking before toolCall, then original index
        let tieActivity = AgentActivityResponse(
            agentId: "a1",
            toolCalls: [
                makeTool("c1", startedAt: 500, finishedAt: 800, afterMessage: ""),
                makeTool("c2", startedAt: 500, finishedAt: 900, afterMessage: nil),
            ],
            thinking: [
                makeThinking("t1", startedAt: 500, finishedAt: 600, afterMessage: ""),
                makeThinking("t2", startedAt: 500, finishedAt: 700, afterMessage: nil),
            ],
            subagentsCount: 0,
            revision: 1)
        let tieTimeline = AgentTimeline.build(
            lines: [],
            messageIDs: [],
            activity: tieActivity,
            agentStatus: .done)
        // Sorted by (500, 0, 0)[""], (500, 0, 1)[nil], (500, 1, 0)[""], (500, 1, 1)[nil] -> 4 singletons
        // because alternating rawAnchor breaks runs between "" and nil!
        #expect(tieTimeline.count == 4)

        // Two items with empty-string anchor "" get grp:0::... (distinct from grp:-:...)
        let emptyAnchor = AgentActivityResponse(
            agentId: "a1",
            toolCalls: [makeTool("c1", startedAt: 500, finishedAt: 800, afterMessage: "")],
            thinking: [makeThinking("t1", startedAt: 500, finishedAt: 600, afterMessage: "")],
            subagentsCount: 0,
            revision: 1)
        let emptyTimeline = AgentTimeline.build(
            lines: [], messageIDs: [], activity: emptyAnchor, agentStatus: .done)
        if case .activityGroup(let group) = emptyTimeline.first {
            #expect(group.id == "grp:0::t:t1")
            #expect(group.items.map(\.rawID) == ["t1", "c1"])
        } else {
            Issue.record("expected empty-anchor group")
        }

        // Active thinking glyph wins over all-failed tools; zero/skew live duration returns 0
        let skewGroup = AgentActivityGroup(
            id: "s",
            items: [
                .toolCall(makeTool("c1", status: .failed, startedAt: 0, finishedAt: nil)),
                .thinking(makeThinking("t1", active: true, startedAt: 5000, finishedAt: nil)),
            ],
            toolCount: 1,
            thinkingCount: 1,
            runningToolCount: 0,
            failedToolCount: 1,
            doneToolCount: 0,
            activeThinkingCount: 1)
        #expect(skewGroup.glyph == .activeThinking)
        #expect(skewGroup.durationMs(nowMs: 5000, agentStatus: .running) == 0)
        #expect(skewGroup.durationMs(nowMs: 4000, agentStatus: .running) == 0)

        // Failed agent fallback task-note populates error and leaves text empty
        let failedAgent = try decodeAgent(
            #"""
            {
              "id": "a2",
              "name": "Helper",
              "folder": "app",
              "provider": "openai",
              "task": "Run checks",
              "status": "failed",
              "started_at": 100,
              "answer": "",
              "inspector": { "kind": "task", "note": "Build failed" }
            }
            """#)
        let failedLines = AgentTimeline.buildLines(for: failedAgent, showTaskFallback: true)
        #expect(failedLines.map(\.id) == ["task-0", "task-note"])
        #expect(failedLines.last?.text == "")
        #expect(failedLines.last?.error == "Build failed")
    }
}
