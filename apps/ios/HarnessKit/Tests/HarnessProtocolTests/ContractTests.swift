import Foundation
import Testing

@testable import HarnessProtocol

@MainActor
struct ContractTests {
    private struct Messages: Decodable {
        let server: [ServerMessage]
    }

    private struct Reducers: Decodable {
        struct Step: Decodable {
            let event: Event
        }

        let start: WorkspaceState
        let steps: [Step]
    }

    private static func contract(_ name: String) throws -> Data {
        let file = try #require(
            Bundle.module.url(forResource: name, withExtension: "json", subdirectory: "Contract"))
        return try Data(contentsOf: file)
    }

    private static func object(_ data: Data) throws -> [String: Any] {
        try #require(JSONSerialization.jsonObject(with: data) as? [String: Any])
    }

    private static func withoutNulls(_ value: Any) -> Any {
        switch value {
        case let object as [String: Any]:
            object.filter { !($0.value is NSNull) }.mapValues(withoutNulls)
        case let array as [Any]: array.map(withoutNulls)
        default: value
        }
    }

    private static func json(_ value: some Encodable) throws -> NSObject {
        let data = try Wire.encoder().encode(value)
        return withoutNulls(try JSONSerialization.jsonObject(with: data)) as! NSObject
    }

    private static func matches(_ mine: Any?, _ rust: Any) -> Bool {
        switch rust {
        case let rust as [String: Any]:
            guard let mine = mine as? [String: Any] else { return false }
            return rust.allSatisfy { matches(mine[$0.key], $0.value) }
        case let rust as [Any]:
            guard let mine = mine as? [Any], mine.count == rust.count else { return false }
            return zip(mine, rust).allSatisfy(matches)
        default: return (mine as? NSObject) == (rust as? NSObject)
        }
    }

    @Test func reducersReachTheSameStateAsRustAfterEveryEvent() throws {
        let data = try Self.contract("reducers")
        let reducers = try Wire.decoder().decode(Reducers.self, from: data)
        let steps = try #require(try Self.object(data)["steps"] as? [[String: Any]])
        let workspace = Workspace()
        #expect(workspace.state == reducers.start)
        for (index, (step, raw)) in zip(reducers.steps, steps).enumerated() {
            workspace.apply(step.event)
            let event = try #require(raw["event"] as? [String: Any])
            let name = try #require(event["domain"] as? String)
            let expected = Self.withoutNulls(try #require(raw["state"]))
            let state = try #require(Self.json(workspace.state) as? [String: Any])
            #expect(Self.matches(state[name], expected), "step \(index): \(event)")
        }
        #expect(steps.count > 50)
    }

    @Test func serverMessagesDecode() throws {
        let messages = try Wire.decoder().decode(Messages.self, from: Self.contract("messages"))
        var seen: [String] = []
        for message in messages.server {
            switch message {
            case .welcome: seen.append("welcome")
            case .updateRequired: seen.append("update")
            case .snapshot(let seq, let state):
                seen.append("snapshot \(seq)")
                #expect(state.settings.chief.avatar.shape == "bean")
            case .event(let seq, _): seen.append("event \(seq)")
            case .unknownEvent(let seq): seen.append("unknown \(seq)")
            case .reply(let id, let error): seen.append("reply \(id) \(error ?? "ok")")
            case .unknown: seen.append("ignored")
            }
        }
        #expect(
            seen == [
                "welcome", "update", "snapshot 41", "event 42", "reply 1 ok",
                "reply 2 not found: nori", "ignored",
            ])
    }

    @Test func commandsMatchTheJSONRustReads() throws {
        let raw = try #require(
            Self.object(Self.contract("messages"))["client"] as? [[String: Any]])
        let samples = raw.compactMap { $0["command"] as? [String: Any] }
        let project = Settings.Project(
            id: "shield", name: "Shield", path: "~/code/shield", instructions: "# Shield")
        let snapshot = try Wire.decoder().decode(Messages.self, from: Self.contract("messages"))
            .server.compactMap { message -> WorkspaceState? in
                if case .snapshot(_, let state) = message { state } else { nil }
            }
        let settings = try #require(snapshot.first).settings
        var general = settings.general
        general.theme = .system
        let commands: [Command] = [
            .chat(.send(text: "#shield agrega la política", replyTo: nil)),
            .chat(
                .sendAudio(
                    mime: "audio/webm;codecs=opus", dataB64: "AAECAw==", durationMs: 4200,
                    replyTo: "m2")),
            .chat(.edit(id: "m1", text: "mejor así")),
            .chat(.regenerate(id: "m2")),
            .chat(.stop),
            .agents(.setEffort(agent: "nori", effort: "high")),
            .agents(.sendMessage(agent: "nori", text: "Looks good, ship it", replyTo: "am-0")),
            .agents(.approveGate(agent: "nori", gate: "g-1")),
            .agents(
                .requestChanges(agent: "nori", gate: "g-1", note: "Falta DELETE solo para admin")),
            .agents(
                .requestChangesAudio(
                    agent: "nori", gate: "g-1", mime: "audio/mp4", dataB64: "AAECAw==")),
            .agents(.stop(agent: "nori")),
            .agents(.dismiss(agent: "nori")),
            .agents(.resume(agent: "nori", text: "Continue")),
            .agents(
                .upsertGroup(
                    id: nil, name: "Release crew", rules: "Coordinate releases cleanly",
                    project: "mango-harness", members: ["reviewer", "builder"], chief: "reviewer")),
            .agents(.removeGroup(id: "release-crew")),
            .agents(.sendGroupMessage(group: "release-crew", text: "Check the PR", replyTo: "gm-1")),
            .agents(
                .sendGroupAudio(
                    group: "release-crew", mime: "audio/mp4", dataB64: "AAECAw==")),
            .agents(
                .upsertBot(
                    .init(
                        name: "Sol", role: "Growth analyst", folder: "sonata", provider: "google",
                        model: "gemini-3-pro", effort: "high", shape: "flower", color: "#b494f0",
                        expression: "neutral", soul: "Direct and concise.", instructions: "",
                        rules: "Stay concise.", notifications: true, pinned: true,
                        selfLearning: true, overrideLocalSetup: true))),
            .agents(.setBotPaused(id: "bot-sol", paused: true)),
            .agents(.setBotNotifications(id: "bot-sol", notifications: false)),
            .agents(.setBotPinned(id: "bot-sol", pinned: true)),
            .agents(.setGroupPinned(id: "bot-group-growth", pinned: true)),
            .agents(.reorderBots(pinned: true, items: [.group(id: "bot-group-growth")])),
            .agents(.assignBotToGroup(bot: "bot-sol", group: "bot-group-growth", position: 0)),
            .agents(.removeBotFromGroup(bot: "bot-sol", group: "bot-group-growth")),
            .agents(.reorderGroupMembers(group: "bot-group-growth", members: ["bot-sol"])),
            .agents(
                .setBotProvider(
                    id: "bot-sol", provider: "google", model: "gemini-3-pro", effort: "high")),
            .agents(
                .upsertBotMemory(
                    bot: "bot-sol", id: nil, text: "Remember Sonata funnel", source: .owner,
                    category: .decision, fromAgent: "analyst")),
            .agents(.removeBotMemory(bot: "bot-sol", id: "bm-1")),
            .agents(
                .upsertBotWiki(
                    bot: "bot-sol", id: nil, title: "Funnel",
                    content: "Activation target is 35%.", updatedBy: "analyst")),
            .agents(.removeBotWiki(bot: "bot-sol", id: "bw-1")),
            .agents(
                .setBotRules(
                    id: "bot-sol", rules: "Always validate data.", overrideLocalSetup: true)),
            .agents(.setBotSelfLearning(id: "bot-sol", enabled: true)),
            .agents(
                .sendBotHandoff(
                    fromBot: "bot-sol", toBot: "bot-vera", text: "Please review Q2 copy.")),
            .agents(
                .upsertScheduledTask(
                    .init(
                        name: "Morning recap", prompt: "Summarize yesterday.",
                        target: .bot(botId: "bot-sol"), agentProfile: "analyst",
                        schedule: .init(
                            preset: .weekdays, days: [0, 1, 2, 3, 4], hour: 9, minute: 0,
                            timezone: "America/Mexico_City"),
                        enabled: true, notify: true))),
            .agents(.setScheduledTaskEnabled(id: "task-morning", enabled: false)),
            .agents(.runScheduledTaskNow(id: "task-morning")),
            .agents(.removeScheduledTask(id: "task-morning")),
            .agents(
                .upsertGroup(
                    id: "bot-group-growth", name: "Growth", rules: "Only mentioned bots reply.",
                    project: "sonata", members: ["bot-sol"], chief: "bot-sol",
                    isBotGroup: true, notifications: false)),
            .agents(
                .upsertScheduledTask(
                    .init(
                        name: "Daily pulse", prompt: "Post daily growth pulse.",
                        target: .group(groupId: "bot-group-growth", assignees: ["bot-sol"]),
                        schedule: .init(
                            preset: .weekdays, days: [0, 1, 2, 3, 4], hour: 9, minute: 0,
                            timezone: "America/Mexico_City"),
                        enabled: true, notify: true))),
            .agents(.removeBot(id: "bot-sol")),
            .providers(.refreshUsage),
            .providers(.syncRegistry),
            .providers(.installRegistryProvider(id: "claude-code")),
            .providers(.updateRegistryProvider(id: "claude-code")),
            .learning(
                .add(
                    store: .memorias, folder: "shield", category: .decision,
                    text: "Use strict RLS policies")),
            .learning(.forget(id: "mem-1")),
            .connectors(.connect(server: "linear")),
            .connectors(
                .connect(
                    server: "slack",
                    credentials: .init(
                        clientId: "id-1", clientSecret: "secret-1", scopes: ["search:read"]))),
            .connectors(
                .completeAuthorization(callbackUrl: "http://127.0.0.1:4870/callback?code=abc")),
            .connectors(.disconnect(server: "linear")),
            .connectors(.addServer(name: nil, target: "https://mcp.example.test")),
            .connectors(
                .addServer(
                    name: "Notas", target: "npx notes-mcp",
                    credentials: .init(
                        token: "token-1", headers: ["X-Api-Key": "key-1"],
                        variables: ["NOTES_TOKEN": "value-1"]))),
            .connectors(.setExposed(server: "slack", exposed: true)),
            .connectors(
                .setToolEnabled(server: "slack", tool: "slack_read_channel", enabled: false)),
            .connectors(
                .upsertWatcher(
                    .init(
                        id: "sentry-prod", name: "Sentry", enabled: true, source: .sentry,
                        connector: "Webhook · prod-errors",
                        filter: "level:fatal OR error.unhandled", events: ["error"], channels: [],
                        debounceSecs: 30, pollSecs: 30,
                        provider: "anthropic", model: "claude-haiku-4.5", effort: "low",
                        routing: .notifyBot, botId: "bot-sol", evaluatorAgent: "triager",
                        summarize: true, updateActiveAgents: true,
                        targetProject: nil,
                        instructions: "Leave a Slack draft if no fix needs delegation.",
                        secret: "whsec-1"))),
            .connectors(.setWatcherEnabled(id: "sentry-prod", enabled: false)),
            .connectors(.removeWatcher(id: "sentry-prod")),
            .browser(.takeControl(agent: "nico")),
            .browser(.releaseControl(agent: "nico")),
            .browser(.navigate(agent: "nico", action: .back)),
            .browser(.close(agent: "nico")),
            .settings(.setGeneral(general)),
            .settings(.setChief(settings.chief)),
            .settings(
                .upsertAgent(
                    .init(
                        id: "builder", name: "Builder",
                        avatar: .init(expression: "happy", shape: "pocket", color: "#a3e0df"),
                        provider: "anthropic", model: "claude-sonnet-4-5", effort: "high",
                        instructions: "Write clean code with tests.", defaultProject: "shield"))),
            .settings(.removeAgent(id: "builder")),
            .settings(.upsertProject(project)),
            .settings(.removeProject(id: "shield")),
            .settings(.setRules(settings.rules)),
            .settings(
                .setProvider(
                    .init(
                        id: "anthropic", enabled: true, command: "claude",
                        defaultModel: "claude-haiku-4.5", defaultEffort: ""))),
            .settings(.setBrowser(.init(sharedProfile: true, homeUrl: "https://example.test"))),
            .settings(.revokeDevice(id: "d-2")),
            .journeys(
                .addComment(
                    journey: "kinal", screen: "cuenta", pinX: 0.25, pinY: 0.75, body: "Más corto")),
            .journeys(.reply(journey: "kinal", comment: "kn-c1", body: "Va")),
            .journeys(.resolve(journey: "kinal", comment: "kn-c1")),
            .journeys(.reopen(journey: "kinal", comment: "kn-c1")),
            .journeys(.deleteComment(journey: "kinal", comment: "kn-c1")),
            .journeys(.sendComments(journey: "kinal")),
            .journeys(.remove(journey: "kinal")),
            .push(.register(device: "d-1", token: "aa11", environment: .production)),
            .push(.unregister(device: "d-1")),
        ]
        for command in commands {
            let sent = try Self.json(command)
            let known = samples.contains { (Self.withoutNulls($0) as! NSObject) == sent }
            #expect(known, "\(sent)")
        }
    }

    @Test func helloAndPresenceMatchTheJSONRustReads() throws {
        let raw = try #require(
            Self.object(Self.contract("messages"))["client"] as? [[String: Any]])
        let hello = ClientMessage.hello(build: "0.1.0", clientID: "phone-1", lastSeq: nil)
        for (message, expected) in [(hello, raw.first), (.setActive(true), raw.last)] {
            let expected = Self.withoutNulls(try #require(expected)) as! NSObject
            #expect(try Self.json(message) == expected)
        }
    }

    @Test func theSavedStateReadsBackEqual() throws {
        let data = try Self.contract("reducers")
        let workspace = Workspace()
        for step in try Wire.decoder().decode(Reducers.self, from: data).steps {
            workspace.apply(step.event)
            let saved = try Wire.encoder().encode(workspace.state)
            #expect(try Wire.decoder().decode(WorkspaceState.self, from: saved) == workspace.state)
        }
    }

    @Test func pushContractPayloadsDecodeOnIOS() throws {
        let raw = try Self.object(Self.contract("push"))
        let cases = try #require(raw["cases"] as? [[String: Any]])
        #expect(cases.count >= 6)
        var names: Set<String> = []
        for entry in cases {
            let name = try #require(entry["name"] as? String)
            names.insert(name)
            let target = try #require(Push.Target(notification: entry), "target for \(name)")
            let sender = try #require(Push.Sender(notification: entry), "sender for \(name)")
            switch name {
            case "chief_reply":
                #expect(target == .chat)
                guard case .chief(let avatar) = sender else {
                    Issue.record("expected chief sender")
                    continue
                }
                #expect(avatar.shape == "bean")
            case "agent_gate":
                #expect(target == .agent("nori"))
                #expect(Push.GateRef(notification: entry) == Push.GateRef(agent: "nori", gate: "g-1"))
                #expect(sender == .agent(shape: "nori", avatar: nil))
            case "agent_gate_profile":
                #expect(target == .agent("builder-1"))
                guard case .agent(let shape, let avatar) = sender else {
                    Issue.record("expected profiled agent sender")
                    continue
                }
                #expect(shape == "tito")
                #expect(avatar?.shape == "pocket")
                #expect(avatar?.color == "#a3e0df")
            case "bot_direct":
                #expect(target == .bot("bot-ops"))
                guard case .bot(let bot) = sender else {
                    Issue.record("expected direct bot sender")
                    continue
                }
                #expect(bot.id == "bot-ops")
                #expect(bot.avatar.shape == "star")
                #expect(bot.avatar.color == "#f29191")
                #expect(bot.avatar.expression == "worried")
                #expect(bot.group == nil)
            case "bot_group":
                #expect(target == .botGroup("grp-growth"))
                guard case .bot(let bot) = sender else {
                    Issue.record("expected group bot sender")
                    continue
                }
                #expect(bot.id == "bot-luna")
                #expect(bot.group == "grp-growth")
                #expect(bot.groupName == "Growth")
                #expect(bot.avatar.shape == "flower")
                #expect(bot.avatar.color == "#b494f0")
                #expect(bot.avatar.expression == "happy")
            case "deployed_group":
                #expect(target == .group("release-crew"))
            default:
                break
            }
        }
        #expect(
            names.isSuperset(of: [
                "chief_reply", "agent_gate", "agent_gate_profile", "bot_direct", "bot_group",
                "deployed_group",
            ]))
    }
}

struct LeniencyTests {
    private func decode(_ json: String) throws -> ServerMessage {
        try Wire.decoder().decode(ServerMessage.self, from: Data(json.utf8))
    }

    @Test(arguments: [
        (#""decision""#, Learning.Category.decision), (#""avoided_mistake""#, .avoidedMistake),
        (#""lesson""#, .lesson), (#""Gotcha""#, .lesson), ("null", .lesson),
    ])
    func anUnknownCategoryIsALesson(category: String, expected: Learning.Category) throws {
        let json =
            #"{"id":"e","store":"wiki","folder":"web","category":\#(category),"#
            + #""text":"t","at":0,"status":"saved"}"#
        let entry = try Wire.decoder().decode(Learning.Entry.self, from: Data(json.utf8))
        #expect(entry.category == expected)
    }

    @Test func anUnknownEventIsRecognizedInsteadOfFailing() throws {
        for event in [
            #"{"domain":"chat","event":{"type":"reaction_added","data":{"id":"m1"}}}"#,
            #"{"domain":"calendar","event":{"type":"x"}}"#,
        ] {
            guard case .unknownEvent(3) = try decode(#"{"type":"event","seq":3,"event":\#(event)}"#)
            else {
                Issue.record("expected an unknown event with seq 3")
                return
            }
        }
    }

    @Test func aSnapshotFromAnotherBuildIgnoresNewFieldsAndDefaultsMissingOnes() throws {
        let message = try decode(
            #"{"type":"snapshot","seq":7,"state":{"chat":{"messages":[{"id":"m1","role":"chief","mood":"calm"}]},"future":{}}}"#
        )
        guard case .snapshot(7, let state) = message else {
            Issue.record("expected a snapshot")
            return
        }
        #expect(state.chat.messages.map(\.text) == [""])
        #expect(state.settings.general.theme == .dark)
    }

    @Test func aWatcherWithoutPollSecsDefaultsToThirtyWhileZeroStaysZero() throws {
        let missing = try Wire.decoder().decode(
            Connectors.Watcher.self, from: Data(#"{"id":"w1"}"#.utf8))
        #expect(missing.pollSecs == 30)
        #expect(missing.updateActiveAgents == true)
        #expect(missing.routedAgent == nil)
        #expect(missing.events.isEmpty)
        #expect(missing.channels.isEmpty)

        let disabled = try Wire.decoder().decode(
            Connectors.Watcher.self,
            from: Data(
                #"{"id":"w2","poll_secs":0,"update_active_agents":false,"routed_agent":"brisa-1"}"#
                    .utf8))
        #expect(disabled.pollSecs == 0)
        #expect(disabled.updateActiveAgents == false)
        #expect(disabled.routedAgent == "brisa-1")

        let configured = try Wire.decoder().decode(
            Connectors.Watcher.self,
            from: Data(
                ##"{"id":"w3","source":"slack","events":["dm","channel_messages"],"channels":["#comsec-shield"]}"##
                    .utf8))
        #expect(configured.events == ["dm", "channel_messages"])
        #expect(configured.channels == ["#comsec-shield"])
    }

    @Test func botNestingOrderNextTaskAndGroupRolesMatchRustRules() throws {
        let json = ##"""
        {
            "agents": [
                {"id":"bot-sol","name":"Sol","folder":"sonata","provider":"google","status":"done","started_at":1,"avatar":{"shape":"flower","color":"#b494f0"},"bot":{"role":"Analyst","pinned":true}},
                {"id":"bot-vera","name":"Vera","folder":"sonata","provider":"google","status":"done","started_at":1,"avatar":{"shape":"petal","color":"#d4ed95"},"bot":{"role":"Buyer","pinned":false}},
                {"id":"bot-kira","name":"Kira","folder":"sonata","provider":"google","status":"done","started_at":1,"avatar":{"shape":"heart","color":"#f3a8cf"},"bot":{"role":"Content","pinned":false}}
            ],
            "groups": [
                {"id":"grp-growth","name":"Growth","members":["bot-sol","bot-vera"],"chief":"bot-sol","is_bot_group":true,"pinned":true,"created_at":1,"updated_at":1,"messages":[]},
                {"id":"grp-product","name":"Product","members":[],"is_bot_group":true,"pinned":false,"created_at":1,"updated_at":1,"messages":[]}
            ],
            "scheduled_tasks": [
                {"id":"t-direct","name":"Direct","prompt":"run","target":{"kind":"bot","bot_id":"bot-sol"},"enabled":true,"next_run_at":500},
                {"id":"t-assigned","name":"Pulse","prompt":"run","target":{"kind":"group","group_id":"grp-growth","assignees":["bot-sol"]},"enabled":true,"next_run_at":300},
                {"id":"t-all","name":"Standup","prompt":"run","target":{"kind":"group","group_id":"grp-growth"},"enabled":true,"next_run_at":400}
            ]
        }
        """##
        var state = try Wire.decoder().decode(Agents.State.self, from: Data(json.utf8))
        #expect(state.looseBots.map(\.id) == ["bot-kira"])
        #expect(state.orderedBotItems(pinned: true) == [.group(id: "grp-growth")])
        #expect(state.orderedBotItems(pinned: false) == [.group(id: "grp-product"), .bot(id: "bot-kira")])

        // Reorder unpinned does not touch pinned
        let ev = try Wire.decoder().decode(
            Agents.Event.self,
            from: Data(
                #"{"type":"bots_order_updated","data":{"pinned":false,"items":[{"kind":"bot","id":"bot-kira"},{"kind":"group","id":"grp-product"}]}}"#
                    .utf8))
        state.apply(ev)
        #expect(state.orderedBotItems(pinned: false) == [.bot(id: "bot-kira"), .group(id: "grp-product")])
        #expect(state.orderedBotItems(pinned: true) == [.group(id: "grp-growth")])

        // Next task considers direct bot, assigned group, and everyone group tasks
        #expect(state.nextTaskForBot("bot-sol")?.id == "t-assigned")
        #expect(state.nextTaskForBot("bot-vera")?.id == "t-all")
        #expect(state.nextTaskForBot("bot-kira") == nil)

        // Roles detection
        let solRoles = state.botGroupRoles(groupId: "grp-growth", botId: "bot-sol")
        #expect(solRoles.hasAny)
        #expect(solRoles.isSupervisor)
        #expect(solRoles.soleAssigneeTasks == ["Pulse"])
        let veraRoles = state.botGroupRoles(groupId: "grp-growth", botId: "bot-vera")
        #expect(!veraRoles.hasAny)

        // Removal prunes persisted order vectors
        state.apply(.agentRemoved(id: "bot-kira"))
        #expect(!state.unpinnedBotsOrder.contains(.bot(id: "bot-kira")))
        state.apply(.groupRemoved(id: "grp-product"))
        #expect(!state.unpinnedBotsOrder.contains(.group(id: "grp-product")))
    }

    @Test func botLearningTasksMatchBotChatAndChildDeployedAgents() throws {
        let agentsJSON = """
        [
            {"id":"bot-sol","name":"Sol","folder":"sonata","provider":"google","task":"Growth","status":"done","started_at":1,"bot":{"role":"Growth"}},
            {"id":"bot-vera","name":"Vera","folder":"sonata","provider":"google","task":"Content","status":"done","started_at":2,"bot":{"role":"Content"}},
            {"id":"koda","name":"Koda","folder":"sonata","provider":"google","task":"SQL","status":"done","started_at":3,"parent":"bot-sol"}
        ]
        """
        let agents = try Wire.decoder().decode([Agents.Agent].self, from: Data(agentsJSON.utf8))
        var learning = Learning.State()
        #expect(!learning.isBotLearning("bot-sol", agents: agents))
        #expect(!learning.isBotLearning("bot-vera", agents: agents))

        func started(_ agent: String) throws -> Learning.Event {
            let payload = """
                {"type":"review_started","data":{"agent":"\(agent)","provider":"google","model":"gemini-3-flash"}}
                """
            return try Wire.decoder().decode(Learning.Event.self, from: Data(payload.utf8))
        }

        learning.apply(try started(Learning.botChatTaskId(for: "bot-sol")))
        #expect(learning.activeTasksCount(forBot: "bot-sol", agents: agents) == 1)
        #expect(learning.isBotLearning("bot-sol", agents: agents))
        #expect(!learning.isBotLearning("bot-vera", agents: agents))
        #expect(learning.activeChiefTasksCount(agents: agents) == 0)

        learning.apply(try started("koda"))
        #expect(learning.activeTasksCount(forBot: "bot-sol", agents: agents) == 2)
        #expect(learning.activeTasksCount(forBot: "bot-vera", agents: agents) == 0)
        #expect(learning.activeChiefTasksCount(agents: agents) == 0)

        learning.apply(try started("chief"))
        #expect(learning.activeChiefTasksCount(agents: agents) == 1)
        learning.apply(.reviewFinished(agent: "chief"))
        #expect(learning.activeChiefTasksCount(agents: agents) == 0)

        learning.apply(.reviewFinished(agent: Learning.botChatTaskId(for: "bot-sol")))
        #expect(learning.activeTasksCount(forBot: "bot-sol", agents: agents) == 1)
        learning.apply(.reviewFinished(agent: "koda"))
        #expect(!learning.isBotLearning("bot-sol", agents: agents))
    }

    @Test func rulesDecodeDefaultsAndPreserveLegacySkillFields() throws {
        let minimal = try Wire.decoder().decode(
            Settings.Rules.self,
            from: Data(#"{"text":"Keep it brief","auto_compact":true,"compact_threshold_pct":80}"#.utf8))
        #expect(minimal.text == "Keep it brief")
        #expect(minimal.skillPath == "")
        #expect(minimal.skillEnabled == false)
        #expect(minimal.autoCompact == true)
        #expect(minimal.compactThresholdPct == 80)
        #expect(minimal.overrideLocalSetup == true)
        #expect(minimal.autoUpdateProviders == true)

        let legacy = try Wire.decoder().decode(
            Settings.Rules.self,
            from: Data(
                #"{"text":"Keep it brief","skill_path":"~/skills/chief/SKILL.md","skill_enabled":true,"auto_compact":true,"compact_threshold_pct":85,"override_local_setup":false}"#
                    .utf8))
        #expect(legacy.skillPath == "~/skills/chief/SKILL.md")
        #expect(legacy.skillEnabled == true)
        #expect(legacy.overrideLocalSetup == false)
        let encoded = try Wire.encoder().encode(legacy)
        let roundtrip = try Wire.decoder().decode(Settings.Rules.self, from: encoded)
        #expect(roundtrip == legacy)
    }

    @Test func agentAndGroupMessagesAndCommandsSupportReplyTo() throws {
        let legacyAgentMsg = try Wire.decoder().decode(
            Agents.Message.self,
            from: Data(#"{"id":"am-1","sender":"owner","text":"hi","at":1}"#.utf8))
        #expect(legacyAgentMsg.replyTo == nil)

        let replyAgentMsg = try Wire.decoder().decode(
            Agents.Message.self,
            from: Data(#"{"id":"am-2","sender":"agent","text":"ok","at":2,"reply_to":"am-1"}"#.utf8))
        #expect(replyAgentMsg.replyTo == "am-1")

        let legacyGroupMsg = try Wire.decoder().decode(
            Agents.GroupMessage.self,
            from: Data(#"{"id":"gm-1","sender":{"kind":"owner"},"text":"hi","at":1}"#.utf8))
        #expect(legacyGroupMsg.replyTo == nil)

        let replyGroupMsg = try Wire.decoder().decode(
            Agents.GroupMessage.self,
            from: Data(
                #"{"id":"gm-2","sender":{"kind":"chief"},"text":"ok","at":2,"reply_to":"gm-1"}"#
                    .utf8))
        #expect(replyGroupMsg.replyTo == "gm-1")

        func encodeData(_ command: Command) throws -> [String: Any] {
            let encoded = try Wire.encoder().encode(command)
            let root = try #require(
                JSONSerialization.jsonObject(with: encoded) as? [String: Any])
            let inner = try #require(root["command"] as? [String: Any])
            return try #require(inner["data"] as? [String: Any])
        }

        let sendMsgWithout = try encodeData(.agents(.sendMessage(agent: "nori", text: "hi")))
        #expect(!sendMsgWithout.keys.contains("reply_to"))
        let sendMsgWith = try encodeData(
            .agents(.sendMessage(agent: "nori", text: "hi", replyTo: "am-1")))
        #expect(sendMsgWith["reply_to"] as? String == "am-1")

        let reqAudioWithout = try encodeData(
            .agents(
                .requestChangesAudio(
                    agent: "nori", gate: nil, mime: "audio/mp4", dataB64: "AAECAw==")))
        #expect(!reqAudioWithout.keys.contains("reply_to"))
        let reqAudioWith = try encodeData(
            .agents(
                .requestChangesAudio(
                    agent: "nori", gate: nil, mime: "audio/mp4", dataB64: "AAECAw==",
                    replyTo: "am-1")))
        #expect(reqAudioWith["reply_to"] as? String == "am-1")

        let sendGroupWithout = try encodeData(
            .agents(.sendGroupMessage(group: "grp-1", text: "hi")))
        #expect(!sendGroupWithout.keys.contains("reply_to"))
        let sendGroupWith = try encodeData(
            .agents(.sendGroupMessage(group: "grp-1", text: "hi", replyTo: "gm-1")))
        #expect(sendGroupWith["reply_to"] as? String == "gm-1")

        let groupAudioWithout = try encodeData(
            .agents(.sendGroupAudio(group: "grp-1", mime: "audio/mp4", dataB64: "AAECAw==")))
        #expect(!groupAudioWithout.keys.contains("reply_to"))
        let groupAudioWith = try encodeData(
            .agents(
                .sendGroupAudio(
                    group: "grp-1", mime: "audio/mp4", dataB64: "AAECAw==", replyTo: "gm-1")))
        #expect(groupAudioWith["reply_to"] as? String == "gm-1")
    }

    @Test func providerUnavailableReasonDecodesLenientlyAndClearsWhenAvailable() throws {
        let legacy = try Wire.decoder().decode(
            Providers.Provider.self,
            from: Data(
                #"{"id":"anthropic","label":"Anthropic","available":true,"models":["claude-sonnet"]}"#
                    .utf8))
        #expect(legacy.unavailableReason == nil)

        let oldCliJSON =
            #"{"id":"google","label":"Google","available":false,"models":[],"unavailable_reason":{"code":"old_cli","reported":"1.0.0","needed":"1.6.1"}}"#
        let oldCli = try Wire.decoder().decode(
            Providers.Provider.self, from: Data(oldCliJSON.utf8))
        #expect(
            oldCli.unavailableReason
                == Providers.UnavailableReason(
                    code: .oldCli, message: nil, reported: "1.0.0", needed: "1.6.1"))
        let encoded = try Wire.encoder().encode(oldCli)
        let roundtrip = try Wire.decoder().decode(Providers.Provider.self, from: encoded)
        #expect(roundtrip == oldCli)

        let unknown = try Wire.decoder().decode(
            Providers.UnavailableReason.self,
            from: Data(#"{"code":"future_reason","message":"  rate limited  "}"#.utf8))
        #expect(unknown.code == .unknown)
        #expect(unknown.message == "  rate limited  ")
        #expect(unknown.safeMessage == "rate limited")

        let nullCode = try Wire.decoder().decode(
            Providers.UnavailableReason.self,
            from: Data(#"{"code":null,"message":"acp: reset"}"#.utf8))
        #expect(nullCode.code == .unknown)
        #expect(nullCode.safeMessage == nil)

        var state = Providers.State()
        let stale = try Wire.decoder().decode(
            Providers.Provider.self,
            from: Data(
                #"{"id":"openai","label":"OpenAI","available":true,"models":["gpt-5"],"unavailable_reason":{"code":"not_supported"}}"#
                    .utf8))
        state.apply(.providerUpserted(stale))
        #expect(state.providers.count == 1)
        #expect(state.providers[0].unavailableReason == nil)
    }

    @Test func providerModelEffortsDecodeRoundTripAndNormalize() throws {
        // Legacy payload without model_efforts defaults to [:] and falls back to efforts / defaultEfforts
        let legacyJSON = ##"""
            {
              "id": "anthropic",
              "label": "Anthropic",
              "available": true,
              "models": ["claude-sonnet-4.6"],
              "efforts": ["low", "medium", "high", "max"],
              "usage": null
            }
            """##
        let legacy = try Wire.decoder().decode(
            Providers.Provider.self, from: Data(legacyJSON.utf8))
        #expect(legacy.modelEfforts.isEmpty)
        #expect(
            legacy.effortsForModel("claude-sonnet-4.6")
                == .fallback(["low", "medium", "high", "max"]))
        #expect(
            legacy.resolvedEfforts(for: "claude-sonnet-4.6")
                == ["low", "medium", "high", "max"])

        let unprobedJSON = ##"""
            {
              "id": "custom",
              "label": "Custom",
              "available": true,
              "models": ["m1"]
            }
            """##
        let unprobed = try Wire.decoder().decode(
            Providers.Provider.self, from: Data(unprobedJSON.utf8))
        #expect(unprobed.modelEfforts.isEmpty)
        #expect(unprobed.resolvedEfforts(for: "m1") == Providers.defaultEfforts)

        // Model IDs with "/", ".", "-", "_" plus empty array [] round-trip cleanly
        let richJSON = ##"""
            {
              "id": "opencode",
              "label": "OpenCode",
              "available": true,
              "models": [
                "opencode/hy4-flash-free",
                "opencode/model_v1",
                "opencode/deepseek-v4.1-flash-free",
                "opencode/big-pickle"
              ],
              "efforts": ["high", "default", "none"],
              "model_efforts": {
                "opencode/hy4-flash-free": ["high", "default", "none"],
                "opencode/model_v1": ["medium", "low"],
                "opencode/deepseek-v4.1-flash-free": ["max", "low", "high"],
                "opencode/big-pickle": []
              }
            }
            """##
        let rich = try Wire.decoder().decode(Providers.Provider.self, from: Data(richJSON.utf8))
        #expect(rich.modelEfforts["opencode/model_v1"] == ["medium", "low"])
        #expect(rich.modelEfforts["opencode/big-pickle"] == [])

        let encoded = try Wire.encoder().encode(rich)
        let rawObject = try #require(
            JSONSerialization.jsonObject(with: encoded) as? [String: Any])
        let rawModelEfforts = try #require(rawObject["model_efforts"] as? [String: [String]])
        #expect(rawModelEfforts["opencode/model_v1"] == ["medium", "low"])
        #expect(rawModelEfforts["opencode/big-pickle"] == [])
        let roundtrip = try Wire.decoder().decode(Providers.Provider.self, from: encoded)
        #expect(roundtrip == rich)

        // Event.providerUpserted and State.deduplicated both normalize efforts & modelEfforts
        let eventJSON = ##"""
            {
              "type": "provider_upserted",
              "data": {
                "id": "fireworks",
                "label": "Fireworks",
                "available": true,
                "models": ["opencode/hy4-flash-free", "opencode/big-pickle"],
                "efforts": ["high", "default", "none", "HIGH", ""],
                "model_efforts": {
                  "opencode/hy4-flash-free": ["high", "default", "none", "HIGH", " "],
                  "opencode/big-pickle": []
                }
              }
            }
            """##
        let event = try Wire.decoder().decode(Providers.Event.self, from: Data(eventJSON.utf8))
        var state = Providers.State()
        state.apply(event)
        #expect(state.providers.count == 1)
        let applied = state.providers[0]
        #expect(applied.id == "opencode")
        #expect(applied.label == "OpenCode")
        #expect(applied.efforts == ["none", "high"])
        #expect(applied.modelEfforts["opencode/hy4-flash-free"] == ["none", "high"])
        #expect(applied.modelEfforts["opencode/big-pickle"] == [])

        var rawState = Providers.State()
        rawState.providers = [rich]
        let deduped = try #require(rawState.deduplicated.first)
        #expect(deduped.efforts == ["none", "high"])
        #expect(deduped.modelEfforts["opencode/hy4-flash-free"] == ["none", "high"])
        #expect(deduped.modelEfforts["opencode/deepseek-v4.1-flash-free"] == ["low", "high", "max"])
        #expect(deduped.modelEfforts["opencode/big-pickle"] == [])
    }
}
