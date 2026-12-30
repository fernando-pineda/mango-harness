import Foundation
import HarnessProtocol
import Testing

struct AgentTests {
    private func agent(
        _ status: String, parent: String?, inspector: String
    ) throws -> Agents.Agent {
        let parent = parent.map { #""\#($0)""# } ?? "null"
        let json =
            #"{"id":"nori","status":"\#(status)","parent":\#(parent),"inspector":\#(inspector)}"#
        return try Wire.decoder().decode(Agents.Agent.self, from: Data(json.utf8))
    }

    @Test(arguments: [
        ("done", nil, true), ("failed", nil, true), ("planning", nil, false),
        ("running", nil, false), ("done", "milo", false),
    ])
    func onlyAFinishedAgentOfTheOwnerTakesAReply(
        status: String, parent: String?, takesMessages: Bool
    ) throws {
        for inspector in ["null", #"{"kind":"task","note":"Listo"}"#] {
            let agent = try agent(status, parent: parent, inspector: inspector)
            #expect(!agent.hasReview)
            #expect(agent.takesMessages == takesMessages)
        }
    }

    @Test(arguments: [
        #"{"kind":"gate","id":"g-1"}"#, #"{"kind":"pr","number":7}"#,
        #"{"kind":"visual","after":{"path":"a.png"}}"#,
    ])
    func aReviewTakesMessagesInEveryState(inspector: String) throws {
        let agent = try agent("running", parent: "milo", inspector: inspector)
        #expect(agent.hasReview && agent.takesMessages)
    }

    @Test func oldGroupsAndAgentsLoadWithoutChiefOrGroup() throws {
        let group = try Wire.decoder().decode(
            Agents.Group.self,
            from: Data(#"{"id":"mango","name":"Mango","members":["builder"]}"#.utf8))
        #expect(group.chief == nil)
        #expect(group.project == nil)
        let withProject = try Wire.decoder().decode(
            Agents.Group.self,
            from: Data(
                #"{"id":"mango","name":"Mango","project":"medstone","members":["builder"]}"#.utf8))
        #expect(withProject.project == "medstone")
        let agent = try Wire.decoder().decode(
            Agents.Agent.self,
            from: Data(#"{"id":"architect-1","status":"running"}"#.utf8))
        #expect(agent.group == nil)
    }

    @Test func legacyNonBotGroupsNeverHideDeployedAgentsWhileBotGroupsResolveRoster() throws {
        let json = #"""
            {"agents":{"agents":[
              {"id":"architect-1","name":"Architect","profileId":"architect","status":"running","group":"mango"},
              {"id":"child-1","name":"Child","parent":"architect-1","status":"done"},
              {"id":"builder-1","name":"Builder","profileId":"builder","status":"done"},
              {"id":"outsider","name":"Outsider","status":"done"}
            ],"groups":[
              {"id":"mango","name":"Mango Harness","members":["architect","builder"],"chief":"architect","is_bot_group":false}
            ]}}
            """#
        let state = try Wire.decoder().decode(WorkspaceState.self, from: Data(json.utf8)).agents
        let group = try #require(state.groups.first)
        #expect(state.groupChief(for: group) == nil)
        #expect(state.ungroupedTopLevel.map(\.id) == ["architect-1", "builder-1", "outsider"])
        #expect(state.groupAgents(group).isEmpty)
        #expect(state.memberAgent("builder")?.id == "builder-1")
        #expect(!state.agentIsGroupChief(state.memberAgent("architect")!, group))
    }

    @Test func monthlyMultiDayAndEndOfMonthSchedulingMatchesDaemon() throws {
        let sched = Agents.TaskSchedule(
            preset: .monthly,
            days: [30, 15, 30],
            hour: 9,
            minute: 0,
            timezone: "UTC"
        )
        // 2026-02-01T00:00:00Z = 1769904000000
        let feb1 = 1_769_904_000_000
        let feb15 = try #require(sched.nextRunAt(afterMs: feb1))
        let p1 = Agents.TaskSchedule.localParts(atMs: feb15, timezone: "UTC")
        #expect(p1.year == 2026 && p1.month == 2 && p1.day == 15 && p1.hour == 9 && p1.minute == 0)

        // Day 30 in non-leap February 2026 clamps to Feb 28
        let feb28 = try #require(sched.nextRunAt(afterMs: feb15))
        let p2 = Agents.TaskSchedule.localParts(atMs: feb28, timezone: "UTC")
        #expect(p2.year == 2026 && p2.month == 2 && p2.day == 28 && p2.hour == 9 && p2.minute == 0)

        // Next run advances to March 15 without losing day 30
        let mar15 = try #require(sched.nextRunAt(afterMs: feb28))
        let p3 = Agents.TaskSchedule.localParts(atMs: mar15, timezone: "UTC")
        #expect(p3.year == 2026 && p3.month == 3 && p3.day == 15)

        let mar30 = try #require(sched.nextRunAt(afterMs: mar15))
        let p4 = Agents.TaskSchedule.localParts(atMs: mar30, timezone: "UTC")
        #expect(p4.year == 2026 && p4.month == 3 && p4.day == 30)

        // Leap year Feb 2028 clamps 29, 30, 31 to a single Feb 29 run
        let leapSched = Agents.TaskSchedule(
            preset: .monthly,
            days: [29, 30, 31],
            hour: 10,
            minute: 30,
            timezone: "UTC"
        )
        // 2028-02-01T00:00:00Z = 1832976000000
        let feb29 = try #require(leapSched.nextRunAt(afterMs: 1_832_976_000_000))
        let pLeap = Agents.TaskSchedule.localParts(atMs: feb29, timezone: "UTC")
        #expect(
            pLeap.year == 2028 && pLeap.month == 2 && pLeap.day == 29
                && pLeap.hour == 10 && pLeap.minute == 30)
        let mar29 = try #require(leapSched.nextRunAt(afterMs: feb29))
        let pNext = Agents.TaskSchedule.localParts(atMs: mar29, timezone: "UTC")
        #expect(pNext.year == 2028 && pNext.month == 3 && pNext.day == 29)

        // 1ms before scheduled timestamp still returns that timestamp
        #expect(sched.nextRunAt(afterMs: feb15 - 1) == feb15)

        // Negative UTC offset year rollover across UTC midnight (Dec 31 2026 23:30 CDMX = Jan 1 2027 05:30 UTC)
        let cdmxSched = Agents.TaskSchedule(
            preset: .monthly,
            days: [15, 31],
            hour: 23,
            minute: 30,
            timezone: "America/Mexico_City"
        )
        // 2027-01-01T05:00:00Z = 1798779600000 -> 2026-12-31 23:00 CDMX
        let dec31 = try #require(cdmxSched.nextRunAt(afterMs: 1_798_779_600_000))
        let pDec31 = Agents.TaskSchedule.localParts(atMs: dec31, timezone: "America/Mexico_City")
        #expect(pDec31.year == 2026 && pDec31.month == 12 && pDec31.day == 31 && pDec31.hour == 23 && pDec31.minute == 30)
        let jan15 = try #require(cdmxSched.nextRunAt(afterMs: dec31))
        let pJan15 = Agents.TaskSchedule.localParts(atMs: jan15, timezone: "America/Mexico_City")
        #expect(pJan15.year == 2027 && pJan15.month == 1 && pJan15.day == 15)

        // Day 31 tracks 30-day and 31-day months (Mar 31 -> Apr 30 -> May 31)
        let endOfMonth = Agents.TaskSchedule(preset: .monthly, days: [31], hour: 9, minute: 0, timezone: "UTC")
        // 2026-03-31T09:00:00Z = 1774947600000
        let apr30 = try #require(endOfMonth.nextRunAt(afterMs: 1_774_947_600_000))
        let pApr = Agents.TaskSchedule.localParts(atMs: apr30, timezone: "UTC")
        #expect(pApr.year == 2026 && pApr.month == 4 && pApr.day == 30)
        let may31 = try #require(endOfMonth.nextRunAt(afterMs: apr30))
        let pMay = Agents.TaskSchedule.localParts(atMs: may31, timezone: "UTC")
        #expect(pMay.year == 2026 && pMay.month == 5 && pMay.day == 31)

        // Overflow returns nil instead of trapping, and weekdays/interval presets stay intact
        #expect(sched.nextRunAt(afterMs: Int.max) == nil)
        #expect(cdmxSched.nextRunAt(afterMs: Int.min) == nil)
        if let minNext = sched.nextRunAt(afterMs: Int.min) {
            #expect(minNext > Int.min)
        }
        let interval = Agents.TaskSchedule(
            preset: .custom,
            days: [],
            hour: 8,
            minute: 0,
            intervalHours: 4,
            windowStartHour: 8,
            windowEndHour: 20,
            timezone: "CDMX"
        )
        // 2026-12-26T18:30:00Z = 1798309800000 -> 16:00 CDMX = 2026-12-26T22:00:00Z = 1798322400000
        #expect(interval.nextRunAt(afterMs: 1_798_309_800_000) == 1_798_322_400_000)
    }

    @Test func botGroupMembershipAndSupervisorResolveWithoutAgentGroupField() throws {
        let json = #"""
            {"agents":{"agents":[
              {"id":"bot-nora","name":"Nora","status":"done","bot":{"role":"Supervisor"}},
              {"id":"bot-teo","name":"Teo","status":"done","bot":{"role":"Copy"}},
              {"id":"bot-other","name":"Other","status":"done","bot":{"role":"Other"}}
            ],"groups":[
              {"id":"nougat-contenido","name":"Nougat Contenido","members":["bot-nora","bot-teo"],"chief":"bot-nora","is_bot_group":true}
            ]}}
            """#
        let state = try Wire.decoder().decode(WorkspaceState.self, from: Data(json.utf8)).agents
        let group = try #require(state.groups.first)
        let nora = try #require(state.agents.first { $0.id == "bot-nora" })
        let teo = try #require(state.agents.first { $0.id == "bot-teo" })
        let other = try #require(state.agents.first { $0.id == "bot-other" })
        #expect(state.agentInGroup(group, nora))
        #expect(state.agentInGroup(group, teo))
        #expect(!state.agentInGroup(group, other))
        #expect(state.agentIsGroupChief(nora, group))
        #expect(!state.agentIsGroupChief(teo, group))
        #expect(!state.agentIsGroupChief(other, group))
        #expect(state.groupChief(for: group)?.id == "bot-nora")
        #expect(state.agentGroup(nora)?.id == "nougat-contenido")
        #expect(state.agentGroup(teo)?.id == "nougat-contenido")
        #expect(state.agentGroup(other) == nil)
        #expect(Set(state.groupAgents(group).map(\.id)) == Set(["bot-nora", "bot-teo"]))

        // Loose non-bot agents remain outside deployed groups even if name/profile matches.
        let deployedJson = #"""
            {"agents":{"agents":[
              {"id":"loose-arch","name":"Architect","profileId":"architect","status":"running"}
            ],"groups":[
              {"id":"crew","name":"Crew","members":["architect"],"chief":"architect","is_bot_group":false}
            ]}}
            """#
        let deployedState = try Wire.decoder()
            .decode(WorkspaceState.self, from: Data(deployedJson.utf8)).agents
        let crew = try #require(deployedState.groups.first)
        let loose = try #require(deployedState.agents.first)
        #expect(!deployedState.agentInGroup(crew, loose))
        #expect(!deployedState.agentIsGroupChief(loose, crew))
        #expect(deployedState.agentGroup(loose) == nil)
        #expect(deployedState.groupChief(for: crew) == nil)
    }

    @Test func legacyToolCallsDecodeCleanlyAndGroupWorkingBotsReduce() throws {
        let json = #"""
            {"agents":{"agents":[
              {"id":"bot-vera","name":"Vera","status":"running","tool_calls":[{"id":"tc-1","kind":"editing","title":"edit_file","status":"running","started_at":100}],"bot":{"role":"Media"}},
              {"id":"bot-sol","name":"Sol","status":"planning","bot":{"role":"Supervisor"},"messages":[{"id":"m1","sender":"agent","text":"one","at":1},{"id":"m2","sender":"agent","text":"two","at":2},{"id":"m3","sender":"agent","text":"three","at":3}]},
              {"id":"bot-mateo","name":"Mateo","status":"done","bot":{"role":"Copy"}}
            ],"groups":[
              {"id":"growth","name":"Growth","members":["bot-vera","bot-mateo"],"chief":"bot-sol","is_bot_group":true}
            ]}}
            """#
        var state = try Wire.decoder().decode(WorkspaceState.self, from: Data(json.utf8)).agents
        let group = try #require(state.groups.first)
        #expect(state.groupWorkingBots(group).map(\.id) == ["bot-sol", "bot-vera"])

        let boundedJson = #"""
            {"type":"agent_upserted","data":{"id":"bot-sol","name":"Sol","status":"done","bot":{"role":"Supervisor"},"messages":[{"id":"m3","sender":"agent","text":"three","at":3},{"id":"m4","sender":"agent","text":"four","at":4}],"has_more_messages":true,"total_messages":4}}
            """#
        state.apply(try Wire.decoder().decode(Agents.Event.self, from: Data(boundedJson.utf8)))
        let sol = try #require(state.agents.first { $0.id == "bot-sol" })
        #expect(sol.messages.map(\.id) == ["m1", "m2", "m3", "m4"])
        #expect(!sol.hasMoreMessages)
    }

    @Test func taskSpecificAvatarExpressionDecodesAndResolvesFoldAvatar() throws {
        let withExpression = try Wire.decoder().decode(
            Agents.Avatar.self,
            from: Data(##"{"shape":"shield","color":"#a3e0df","expression":"focused"}"##.utf8))
        #expect(withExpression.expression == "focused")
        let fold = try #require(withExpression.foldAvatar)
        #expect(fold.shape == "shield")
        #expect(fold.color == "#a3e0df")
        #expect(fold.expression == "focused")

        let legacyFold = try Wire.decoder().decode(
            Agents.Avatar.self,
            from: Data(##"{"shape":"flower","color":"#f094d0"}"##.utf8))
        #expect(legacyFold.expression == nil)
        let defaultFold = try #require(legacyFold.foldAvatar)
        #expect(defaultFold.shape == "flower")
        #expect(defaultFold.expression == "neutral")

        let legacySprite = try Wire.decoder().decode(
            Agents.Avatar.self,
            from: Data(#"{"shape":"nori","color":"menta"}"#.utf8))
        #expect(legacySprite.foldAvatar == nil)
    }

    @Test func deployedAgentActivityDecodesAndUpdatesCountersCleanly() throws {
        let activityJson = #"""
            {
              "agent_id": "milo",
              "tool_calls": [
                {
                  "id": "tc-1",
                  "kind": "editing",
                  "title": "edit_file",
                  "target": "AgentDetail.swift",
                  "targets": ["AgentDetail.swift"],
                  "detail": "Add thinking and tool rows",
                  "output": "Updated 1 file",
                  "status": "done",
                  "started_at": 1000,
                  "finished_at": 2200,
                  "after_message": "m1"
                }
              ],
              "thinking": [
                {
                  "id": "th-1",
                  "text": "Checking SwiftUI layout parity.",
                  "started_at": 800,
                  "finished_at": 1000,
                  "active": false,
                  "after_message": "m1"
                }
              ],
              "subagents_count": 2,
              "revision": 5
            }
            """#
        let decoded = try Wire.decoder().decode(
            AgentActivityResponse.self, from: Data(activityJson.utf8))
        #expect(decoded.agentId == "milo")
        #expect(decoded.toolCalls.count == 1)
        #expect(decoded.toolCalls[0].status == .done)
        #expect(decoded.toolCalls[0].target == "AgentDetail.swift")
        #expect(decoded.thinking.count == 1)
        #expect(!decoded.thinking[0].active)
        #expect(decoded.subagentsCount == 2)
        #expect(decoded.revision == 5)

        var state = try Wire.decoder().decode(
            WorkspaceState.self,
            from: Data(#"{"agents":{"agents":[{"id":"milo","name":"Milo","status":"running"}]}}"#.utf8)
        ).agents
        let evJson = #"""
            {"type":"agent_activity_updated","data":{"id":"milo","tool_count":3,"thinking_count":2,"activity_rev":6}}
            """#
        state.apply(try Wire.decoder().decode(Agents.Event.self, from: Data(evJson.utf8)))
        let milo = try #require(state.agents.first { $0.id == "milo" })
        #expect(milo.toolCount == 3)
        #expect(milo.thinkingCount == 2)
        #expect(milo.activityRev == 6)
    }

    @Test func autoSortBotsAndGroupsByActivityMatchesRustParityVectors() throws {
        // 1. Pinned vs unpinned isolation + recency descending + member/omitted-chief/child bubbling
        let json = ##"""
        {
            "agents": [
                {"id":"pin-old","name":"Alpha","status":"done","started_at":100,"messages":[{"id":"m1","sender":"agent","text":"old","at":100}],"bot":{"pinned":true}},
                {"id":"pin-new","name":"Beta","status":"done","started_at":50,"finished_at":300,"messages":[{"id":"m2","sender":"agent","text":"mid","at":250}],"bot":{"pinned":true}},
                {"id":"loose-mid","name":"Mid","status":"done","started_at":500,"messages":[{"id":"m3","sender":"agent","text":"mid","at":500}],"bot":{"pinned":false}},
                {"id":"loose-zero","name":"Zero","status":"done","started_at":0,"bot":{"pinned":false}},
                {"id":"loose-neg","name":"Neg","status":"done","started_at":-50,"finished_at":-10,"bot":{"pinned":false}},
                {"id":"member-active","name":"Active","status":"done","started_at":10,"messages":[{"id":"m4","sender":"agent","text":"dm","at":900}],"bot":{"pinned":false}},
                {"id":"chief-omitted","name":"Supervisor","status":"done","started_at":10,"finished_at":950,"bot":{"pinned":false}},
                {"id":"child-1","name":"Child","status":"running","started_at":400,"parent":"pin-old"},
                {"id":"grandchild-1","name":"Grandchild","status":"running","started_at":450,"parent":"child-1"}
            ],
            "groups": [
                {"id":"grp-pin","name":"Pinned Team","members":[],"is_bot_group":true,"pinned":true,"created_at":10,"updated_at":9999,"messages":[{"id":"gm1","sender":{"kind":"owner"},"text":"hello","at":200}]},
                {"id":"grp-member","name":"Member Team","members":["member-active"],"is_bot_group":true,"pinned":false,"created_at":10,"updated_at":100,"messages":[]},
                {"id":"grp-chief","name":"Chief Team","members":["member-active"],"chief":"chief-omitted","is_bot_group":true,"pinned":false,"created_at":10,"updated_at":100,"messages":[]},
                {"id":"grp-empty","name":"Empty Team","members":[],"is_bot_group":true,"pinned":false,"created_at":600,"updated_at":0,"messages":[]}
            ]
        }
        """##
        var state = try Wire.decoder().decode(Agents.State.self, from: Data(json.utf8))

        #expect(
            state.orderedBotItems(pinned: true)
                == [.bot(id: "pin-old"), .bot(id: "pin-new"), .group(id: "grp-pin")]
        )
        #expect(state.orderedPinnedBots().map(\.id) == ["pin-old", "pin-new"])
        #expect(
            state.orderedBotItems(pinned: false)
                == [
                    .group(id: "grp-chief"),
                    .group(id: "grp-member"),
                    .group(id: "grp-empty"),
                    .bot(id: "loose-mid"),
                    .bot(id: "loose-neg"),
                    .bot(id: "loose-zero"),
                ]
        )

        // 2. Streaming text append does NOT reorder; older message upsert does NOT pull down; newer message bubbles up
        let before = state.orderedBotItems(pinned: false)
        state.apply(
            try Wire.decoder().decode(
                Agents.Event.self,
                from: Data(
                    #"{"type":"agent_text_appended","data":{"agent":"loose-mid","id":"m3","text":" delta"}}"#
                        .utf8)))
        state.apply(
            try Wire.decoder().decode(
                Agents.Event.self,
                from: Data(
                    #"{"type":"group_text_appended","data":{"group":"grp-pin","id":"gm1","text":" delta"}}"#
                        .utf8)))
        #expect(state.orderedBotItems(pinned: false) == before)

        let olderEv = try Wire.decoder().decode(
            Agents.Event.self,
            from: Data(
                #"{"type":"agent_message_upserted","data":{"agent":"loose-mid","message":{"id":"m-older","sender":"agent","text":"history","at":50}}}"#
                    .utf8))
        state.apply(olderEv)
        #expect(state.orderedBotItems(pinned: false) == before)

        let newerEv = try Wire.decoder().decode(
            Agents.Event.self,
            from: Data(
                #"{"type":"agent_message_upserted","data":{"agent":"loose-mid","message":{"id":"m-new","sender":"agent","text":"fresh","at":2000}}}"#
                    .utf8))
        state.apply(newerEv)
        #expect(state.orderedBotItems(pinned: false).first == .bot(id: "loose-mid"))

        // 3. Deterministic tie-breakers: saved_order -> kind (Group < Bot) -> ascii_lower(name) -> id
        let tiesJson = ##"""
        {
            "agents": [
                {"id":"bot-b","name":"Helper","status":"done","started_at":100,"bot":{"pinned":false}},
                {"id":"bot-a","name":"Helper","status":"done","started_at":100,"bot":{"pinned":false}},
                {"id":"bot-z","name":"zeta","status":"done","started_at":100,"bot":{"pinned":false}},
                {"id":"bot-alpha","name":"Alpha","status":"done","started_at":100,"bot":{"pinned":false}},
                {"id":"bot-saved","name":"Zzz","status":"done","started_at":100,"bot":{"pinned":false}}
            ],
            "groups": [
                {"id":"grp-z","name":"Zeta Group","members":[],"is_bot_group":true,"pinned":false,"created_at":100,"updated_at":100,"messages":[]}
            ],
            "unpinned_bots_order": [
                {"kind":"bot","id":"bot-saved"}
            ]
        }
        """##
        let ties = try Wire.decoder().decode(Agents.State.self, from: Data(tiesJson.utf8))
        #expect(
            ties.orderedBotItems(pinned: false)
                == [
                    .bot(id: "bot-saved"),
                    .group(id: "grp-z"),
                    .bot(id: "bot-alpha"),
                    .bot(id: "bot-a"),
                    .bot(id: "bot-b"),
                    .bot(id: "bot-z"),
                ]
        )

        // 4. Nested group members: supervisor first, then activity DESC, then member_idx, then name/id
        let nestedJson = ##"""
        {
            "agents": [
                {"id":"b-chief","name":"Chief","status":"done","started_at":10,"bot":{}},
                {"id":"b-old","name":"Old","status":"done","started_at":50,"bot":{}},
                {"id":"b-tie-1","name":"TieSecond","status":"done","started_at":200,"bot":{}},
                {"id":"b-tie-2","name":"TieFirst","status":"done","started_at":200,"bot":{}},
                {"id":"b-hot","name":"Hot","status":"done","started_at":500,"bot":{}}
            ],
            "groups": [
                {"id":"g-team","name":"Team","members":["b-old","b-tie-1","b-tie-2","b-hot"],"chief":"b-chief","is_bot_group":true,"created_at":10,"updated_at":10,"messages":[]}
            ]
        }
        """##
        let nested = try Wire.decoder().decode(Agents.State.self, from: Data(nestedJson.utf8))
        let team = try #require(nested.groups.first)
        #expect(
            nested.orderedGroupMemberBots(team).map(\.id)
                == ["b-chief", "b-hot", "b-tie-1", "b-tie-2", "b-old"]
        )

        // 5. Extreme timestamps & parent cycle guard never overflow or hang
        let extremeJson = ##"""
        {
            "agents": [
                {"id":"cyc-a","name":"A","status":"done","started_at":9223372036854775807,"parent":"cyc-b","bot":{"pinned":false}},
                {"id":"cyc-b","name":"B","status":"done","started_at":-9223372036854775808,"parent":"cyc-a","bot":{"pinned":false}}
            ]
        }
        """##
        let extreme = try Wire.decoder().decode(Agents.State.self, from: Data(extremeJson.utf8))
        #expect(
            extreme.orderedBotItems(pinned: false)
                == [.bot(id: "cyc-a"), .bot(id: "cyc-b")]
        )
    }

    @Test func autoArchivedFinishedDeployedAgentsLeaveActiveListsAndRecoverOnResume() throws {
        var state = try Wire.decoder().decode(
            WorkspaceState.self,
            from: Data(
                #"""
                {"agents":{"agents":[
                  {"id":"bot-sol","name":"Sol","status":"done","bot":{"role":"Growth","paused":false}},
                  {"id":"dep-done","name":"Koda","status":"running"},
                  {"id":"dep-gate","name":"Nori","status":"gate"},
                  {"id":"child-done","name":"Rina","parent":"bot-sol","status":"running"}
                ]}}
                """#.utf8)
        ).agents

        #expect(state.ungroupedTopLevel.map(\.id) == ["dep-done", "dep-gate"])

        // Runtime auto-archives deployed agent on Done and child on Failed while keeping bots & gates active.
        let doneUpsert = #"""
            {"type":"agent_upserted","data":{"id":"dep-done","name":"Koda","status":"done","finished_at":2000,"archived":true}}
            """#
        let childFailedUpsert = #"""
            {"type":"agent_upserted","data":{"id":"child-done","name":"Rina","parent":"bot-sol","status":"failed","finished_at":2100,"archived":true}}
            """#
        state.apply(try Wire.decoder().decode(Agents.Event.self, from: Data(doneUpsert.utf8)))
        state.apply(try Wire.decoder().decode(Agents.Event.self, from: Data(childFailedUpsert.utf8)))

        let depDone = try #require(state.agents.first { $0.id == "dep-done" })
        #expect(depDone.archived)
        #expect(!depDone.recovered)
        #expect(!depDone.isActiveInPanel)
        #expect(state.ungroupedTopLevel.map(\.id) == ["dep-gate"])

        let childDone = try #require(state.agents.first { $0.id == "child-done" })
        #expect(childDone.archived)
        #expect(!childDone.isActiveInPanel)

        let bot = try #require(state.agents.first { $0.id == "bot-sol" })
        #expect(bot.isBot)
        #expect(bot.isActiveInPanel)

        // `mh resume dep-done` sets archived=false, recovered=true so it returns to active lists.
        let resumedUpsert = #"""
            {"type":"agent_upserted","data":{"id":"dep-done","name":"Koda","status":"done","finished_at":2000,"archived":false,"recovered":true}}
            """#
        state.apply(try Wire.decoder().decode(Agents.Event.self, from: Data(resumedUpsert.utf8)))
        let recovered = try #require(state.agents.first { $0.id == "dep-done" })
        #expect(!recovered.archived)
        #expect(recovered.recovered)
        #expect(recovered.isActiveInPanel)
        #expect(state.ungroupedTopLevel.map(\.id) == ["dep-done", "dep-gate"])
    }
}
