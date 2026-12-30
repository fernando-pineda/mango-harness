import Foundation
import HarnessProtocol
import Testing

@testable import HarnessPresentation

private let noon = 1_798_372_800_000
private let minute = 60_000

private func calendar(_ offset: Int = 0) -> Calendar {
    var calendar = Calendar(identifier: .gregorian)
    calendar.timeZone = TimeZone(secondsFromGMT: offset * 3600)!
    return calendar
}

struct MomentTests {
    @Test(arguments: [(41, "41s"), (72, "1m 12s"), (124, "2m 04s"), (3798, "1h 03m")])
    func elapsed(seconds: Int, text: String) {
        #expect(Moment.elapsed(from: noon, to: noon + seconds * 1000) == text)
    }

    @Test(arguments: [
        (0, Moment.Age.now), (1, .minutes(1)), (59, .minutes(59)), (125, .hours(2)),
        (4320, .days(3)),
    ])
    func age(minutes: Int, age: Moment.Age) {
        #expect(Moment.age(noon - minutes * minute, now: noon) == age)
    }

    @Test(arguments: [
        (200, Moment.Left.hours(3, minutes: 20)), (12, .minutes(12)), (3000, .days(2, hours: 2)),
        (1, .minutes(1)), (0, nil), (-5, nil),
    ])
    func left(minutes: Int, left: Moment.Left?) {
        #expect(Moment.remaining(until: noon + minutes * minute, now: noon) == left)
    }

    @Test(arguments: [
        (78, 0, Moment.Day.today, "10:42"), (1440, 0, .yesterday, "12:00"),
        (27 * 1440, 0, .earlier, "12:00"), (7 * 60, -6, .yesterday, "23:00"),
        (174, 0, .today, "9:06"),
    ])
    func daysFollowTheLocalClock(minutes: Int, offset: Int, day: Moment.Day, time: String) {
        let at = noon - minutes * minute
        #expect(Moment.day(at, now: noon, calendar: calendar(offset)) == day)
        #expect(Moment.time(at, calendar: calendar(offset)) == time)
    }

    @Test(arguments: [
        (0, Moment.ListBucket.today),
        (90, .today),
        (1440, .yesterday),
        (2 * 1440, .withinWeek),
        (6 * 1440, .withinWeek),
        (7 * 1440, .earlier),
        (20 * 1440, .earlier),
    ])
    func listBucketCategorizesRecentAndOlderDates(minutes: Int, bucket: Moment.ListBucket) {
        let at = noon - minutes * minute
        #expect(Moment.listBucket(at, now: noon, calendar: calendar(0)) == bucket)
    }

    @Test func listDateFormattersRespectLocaleAndCalendar() {
        let cal = calendar(0)
        let en = Locale(identifier: "en_US")
        let es = Locale(identifier: "es_MX")
        let timeEn = Moment.localizedTime(noon - 78 * minute, calendar: cal, locale: en)
        let weekdayEn = Moment.weekdayName(noon - 2 * 1440 * minute, calendar: cal, locale: en)
        let weekdayEs = Moment.weekdayName(noon - 2 * 1440 * minute, calendar: cal, locale: es)
        let dateEn = Moment.shortDate(noon - 10 * 1440 * minute, calendar: cal, locale: en)
        #expect(timeEn.contains("10:42"))
        #expect(!weekdayEn.isEmpty)
        #expect(!weekdayEs.isEmpty)
        #expect(weekdayEn != weekdayEs)
        #expect(!dateEn.isEmpty)
    }
}

private func workspace() throws -> WorkspaceState {
    let agents = [
        ("milo", "kinal-app", "google", "running", "null"),
        ("duna", "kinal-app", "google", "running", #""milo""#),
        ("beto", "aspire-mail", "openai", "planning", "null"),
        ("nori", "shield", "openai", "gate", "null"),
        ("tito", "medstone-web", "google", "done", "null"),
    ].map { id, folder, provider, status, parent in
        #"{"id":"\#(id)","name":"\#(id)","folder":"\#(folder)","provider":"\#(provider)","#
            + #""status":"\#(status)","parent":\#(parent)}"#
    }.joined(separator: ",")
    let projects = ["kinal-web", "shield-ui"].map { #"{"id":"\#($0)"}"# }.joined(separator: ",")
    let browser = #"{"sessions":[{"agent":"milo","controller":"agent"}]}"#
    let json =
        #"{"agents":{"agents":[\#(agents)]},"browser":\#(browser),"#
        + #""settings":{"projects":[\#(projects)]}}"#
    return try Wire.decoder().decode(WorkspaceState.self, from: Data(json.utf8))
}

struct AgentFilterTests {
    @Test func anOpenSessionIsEnoughToWatchTheBrowser() throws {
        let workspace = try workspace()
        let agents = workspace.agents.agents
        let live = agents.filter { $0.hasLiveBrowser(in: workspace.browser) }
        #expect(live.map(\.id) == ["milo"])
    }

    @Test func queryMatchesProviderAndDisplayName() throws {
        let state = try workspace().agents
        var filter = AgentFilter()
        filter.query = "openai"
        #expect(filter.apply(to: state).map(\.id) == ["beto", "nori"])
        filter.query = "google"
        #expect(filter.apply(to: state).map(\.id) == ["milo", "tito"])
    }

    @Test func legacyNonBotGroupsNeverHideDeployedAgentsFromTopLevelList() throws {
        let json = #"""
            {"agents":{"agents":[
              {"id":"milo","name":"Milo","folder":"kinal-app","group":"g","provider":"google","status":"running"},
              {"id":"tito","name":"Tito","folder":"medstone-web","provider":"google","status":"done"}
            ],"groups":[
              {"id":"g","name":"Group","members":["milo","reviewer"],"chief":"milo","is_bot_group":false}
            ]}}
            """#
        let state = try Wire.decoder().decode(WorkspaceState.self, from: Data(json.utf8)).agents
        let filter = AgentFilter()
        #expect(filter.apply(to: state).map(\.id) == ["milo", "tito"])
        #expect(AgentFilter.count(.all, in: state) == 2)
        #expect(AgentFilter.count(provider: "google", in: state) == 2)
        let group = try #require(state.groups.first)
        #expect(GroupRoster.agents(in: group, of: state).isEmpty)
        #expect(GroupRoster.chiefName(for: group, state: state, profiles: []) == "Milo")
    }

    @Test func theGroupDraftNeedsAChiefAmongItsMembers() throws {
        var draft = GroupDraft()
        #expect(draft.problem == .name)
        draft.name = " Mango Harness "
        #expect(draft.problem == .chief)
        draft.toggleMember("reviewer")
        #expect(draft.problem == .chief)
        draft.setChief("reviewer")
        #expect(draft.problem == nil)
        #expect(draft.command != nil)
        draft.toggleMember("reviewer")
        #expect(draft.chief == nil)
        #expect(draft.problem == .chief)
        let existing = try Wire.decoder().decode(
            Agents.Group.self,
            from: Data(
                #"{"id":"mango","name":"Mango","members":["reviewer"],"chief":"reviewer"}"#.utf8))
        draft = GroupDraft(group: existing)
        #expect(draft.problem == nil)
        draft.toggleMember("reviewer")
        #expect(draft.problem == .chief)
    }

    @Test func countsLeaveSubagentsOut() throws {
        let agents = try workspace().agents
        #expect(
            AgentFilter.Status.allCases.map { AgentFilter.count($0, in: agents) } == [4, 2, 1, 1])
        #expect(AgentFilter.count(provider: "google", in: agents) == 2)
    }

    @Test func subagentsStayOutOfFilterSearchGateAndGroupRoster() throws {
        var agents = try workspace().agents
        var deep = agents.agents[1]
        (deep.id, deep.name, deep.parent, deep.status) = ("rolo", "Rolo", "duna", .gate)
        agents.agents.append(deep)
        #expect(agents.subagents(of: "milo").map(\.id) == ["duna", "rolo"])
        #expect(AgentFilter.count(.gate, in: agents) == 1)

        var filter = AgentFilter()
        filter.status = .gate
        #expect(filter.apply(to: agents).map(\.id) == ["nori"])

        filter = AgentFilter()
        filter.query = "duna"
        #expect(filter.apply(to: agents).isEmpty)
        filter.query = "rolo"
        #expect(filter.apply(to: agents).isEmpty)

        let groupJson = #"""
            {"agents":{"agents":[
              {"id":"milo","name":"Milo","folder":"kinal-app","group":"g","provider":"google","status":"done"},
              {"id":"duna","name":"Duna","folder":"kinal-app","parent":"milo","provider":"google","status":"running"}
            ],"groups":[
              {"id":"g","name":"Group","members":["milo"],"chief":"milo","is_bot_group":true}
            ]}}
            """#
        let grouped = try Wire.decoder().decode(WorkspaceState.self, from: Data(groupJson.utf8))
            .agents
        let group = try #require(grouped.groups.first)
        #expect(GroupRoster.agents(in: group, of: grouped).map(\.id) == ["milo"])
        #expect(!GroupRoster.matches(query: "Duna", group: group, state: grouped, profiles: []))
        #expect(GroupRoster.liveAgent(in: group, of: grouped) == nil)

        // Dynamically upserted and orphaned subagents also never appear in the panel filter.
        var dynamic = try workspace()
        let spawnedJson = #"""
            {"id":"pipo-reviewer","name":"Pipo · Code Reviewer","folder":"kinal-app","parent":"milo","provider":"google","status":"running"}
            """#
        let spawned = try Wire.decoder().decode(Agents.Agent.self, from: Data(spawnedJson.utf8))
        dynamic.agents.apply(.agentUpserted(spawned))
        #expect(dynamic.agents.agents.contains { $0.id == "pipo-reviewer" })
        #expect(!AgentFilter().apply(to: dynamic.agents).contains { $0.id == "pipo-reviewer" })

        var orphan = spawned
        (orphan.id, orphan.parent) = ("orphan-sub", "missing-parent")
        dynamic.agents.apply(.agentUpserted(orphan))
        #expect(!dynamic.agents.ungroupedTopLevel.contains { $0.id == "orphan-sub" })
        #expect(!AgentFilter().apply(to: dynamic.agents).contains { $0.id == "orphan-sub" })
    }

    @Test func statusProviderAndQueryCombine() throws {
        let agents = try workspace().agents
        var filter = AgentFilter()
        filter.status = .active
        #expect(filter.apply(to: agents).map(\.id) == ["milo", "beto"])
        filter.provider = "openai"
        #expect(filter.apply(to: agents).map(\.id) == ["beto"])
        filter.query = " ASPIRE "
        #expect(filter.apply(to: agents).map(\.id) == ["beto"])
        filter.query = "shield"
        #expect(filter.apply(to: agents).isEmpty)
    }
}

struct ProjectTagTests {
    @Test(arguments: [
        ("#", ""), ("#kinal-web ", "kinal-web"), ("Revisa #Kin", "kin"), ("hola", nil),
        ("#my_app.v2", "my_app.v2"),
        ("#kinal-web arregla", nil), ("", nil),
    ])
    func findsTheTagBeingTyped(draft: String, query: String?) {
        #expect(ProjectTag.query(in: draft) == query)
    }

    @Test(arguments: [
        ("/srv/kinal-app", "kinal-app"), ("/other/shield-ui/", "shield-ui-2"), ("/", ""),
    ])
    func aNewProjectNeverTakesAnExistingId(path: String, id: String) throws {
        #expect(ProjectTag.unusedId(for: path, in: try workspace().settings.projects) == id)
    }

    @Test func replacesTheTag() {
        #expect(ProjectTag.choose("shield", in: "Mira #sh") == "Mira #shield ")
        #expect(ProjectTag.choose("shield", in: "") == "#shield ")
    }

    @Test func listsTheExactFolderFirstThenItsSiblings() throws {
        let workspace = try workspace()
        #expect(
            ProjectTag.suggestions(for: "kinal-web", search: "", in: workspace)
                == ["kinal-web", "kinal-app"])
        #expect(ProjectTag.suggestions(for: "", search: "ui", in: workspace) == ["shield-ui"])
        #expect(ProjectTag.suggestions(for: "nada", search: "", in: workspace).isEmpty)
    }
}

struct ProseTests {
    @Test func separatesCodeFromText() {
        #expect(
            Prose.runs("Activa `audit` ya") == [
                .init(text: "Activa ", isCode: false), .init(text: "audit", isCode: true),
                .init(text: " ya", isCode: false),
            ])
    }

    @Test func splitsTheAddress() {
        #expect(Prose.address("https://app.kinal.mx/onboarding") == ("app.kinal.mx", "/onboarding"))
        #expect(Prose.address("https://kinal.mx/") == ("kinal.mx", ""))
        #expect(Prose.address("about:blank") == ("about:blank", ""))
    }
}

struct SubagentsPresentationTests {
    @Test func buildsChiefSubagentsModelSortedRunningFirst() {
        let model = SubagentsModel.build(for: [
            Chat.ChiefSubagent(id: "s-done", name: "Audit", task: "Check", status: .done, startedAt: 10),
            Chat.ChiefSubagent(
                id: "s-run", name: "Research", task: "Inspect", status: .running,
                activity: Chat.ChiefActivity(kind: .reading, target: "router.rs"), startedAt: 20),
        ])
        #expect(model?.activeCount == 1)
        #expect(model?.pillCount == 1)
        #expect(model?.items.map(\.id) == ["s-run", "s-done"])
    }

    @Test func botDotStateReflectsActivePausedWorkingAndSubagents() throws {
        let json = #"""
            {"agents":{"agents":[
              {"id":"bot-active","name":"Vera","status":"done","bot":{"role":"Media","paused":false}},
              {"id":"bot-paused","name":"Kira","status":"done","bot":{"role":"Content","paused":true}},
              {"id":"bot-running","name":"Mateo","status":"running","bot":{"role":"Copy","paused":false}},
              {"id":"bot-planning","name":"Luma","status":"planning","bot":{"role":"PM","paused":false}},
              {"id":"bot-sub-run","name":"Sol","status":"done","bot":{"role":"Growth","paused":false}},
              {"id":"bot-sub-nested","name":"Nora","status":"done","bot":{"role":"Lead","paused":false}},
              {"id":"bot-sub-done","name":"Teo","status":"done","bot":{"role":"Ops","paused":false}},
              {"id":"bot-paused-sub","name":"Paz","status":"done","bot":{"role":"Ops","paused":true}},
              {"id":"bot-sub-recovered","name":"Rec","status":"done","bot":{"role":"Ops","paused":false}},
              {"id":"child-run","name":"Koda","parent":"bot-sub-run","status":"running"},
              {"id":"child-mid","name":"Rina","parent":"bot-sub-nested","status":"gate"},
              {"id":"child-leaf","name":"Duna","parent":"child-mid","status":"planning"},
              {"id":"child-done","name":"Paco","parent":"bot-sub-done","status":"done"},
              {"id":"child-failed","name":"Rolo","parent":"bot-sub-done","status":"failed"},
              {"id":"child-archived","name":"Milo","parent":"bot-sub-done","status":"running","archived":true},
              {"id":"child-paused-sub","name":"Tito","parent":"bot-paused-sub","status":"running"},
              {"id":"child-recovered","name":"Brisa","parent":"bot-sub-recovered","status":"running","archived":true,"recovered":true},
              {"id":"cycle-a","name":"A","parent":"cycle-b","status":"running"},
              {"id":"cycle-b","name":"B","parent":"cycle-a","status":"running"}
            ]}}
            """#
        let state = try Wire.decoder().decode(WorkspaceState.self, from: Data(json.utf8)).agents
        let bot: (String) throws -> Agents.Agent = { id in
            try #require(state.bots.first { $0.id == id })
        }

        #expect(state.botDotState(for: try bot("bot-active")) == .active)
        #expect(state.botDotState(for: try bot("bot-paused")) == .inactive)
        #expect(state.botDotState(for: try bot("bot-running")) == .working)
        #expect(state.botDotState(for: try bot("bot-planning")) == .working)
        #expect(state.botDotState(for: try bot("bot-sub-run")) == .working)
        #expect(state.botDotState(for: try bot("bot-sub-nested")) == .working)
        #expect(state.botDotState(for: try bot("bot-sub-done")) == .active)
        #expect(state.botDotState(for: try bot("bot-paused-sub")) == .working)
        #expect(state.botDotState(for: try bot("bot-sub-recovered")) == .working)

        let index = BotsListIndex(state: state)
        for b in state.bots {
            #expect(index.botDotState(for: b) == state.botDotState(for: b))
            #expect(index.isBotWorking(b) == state.isBotWorking(b))
        }
    }

    @Test func markdownAndMessagePreviewCachesReturnIdenticalResults() {
        let sample = "## Status\n\nChecked **pipeline** with `cargo test` — all green."
        #expect(Markdown.blocks(sample) == Markdown.blocks(sample))
        #expect(Markdown.plain(sample) == Markdown.plain(sample))
        #expect(
            MessagePreview.format(sample, attachmentHint: "Attachment")
                == MessagePreview.format(sample, attachmentHint: "Attachment"))
    }
}
