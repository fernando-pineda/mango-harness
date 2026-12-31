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

    @Test func composerPickerMentionsIgnoreLegacySavedAgentProfiles() throws {
        let workspace = try Wire.decoder().decode(
            WorkspaceState.self,
            from: Data(
                """
                {
                  "settings": {
                    "agents": [
                      {"id":"reviewer","name":"Reviewer","provider":"anthropic","model":"claude-opus-4.6","effort":"high"}
                    ]
                  },
                  "agents": {
                    "agents": [
                      {"id":"milo","name":"Milo","folder":"kinal-web","provider":"anthropic","status":"running"},
                      {"id":"bot-sol","name":"Sol","folder":"sonata","provider":"google","status":"done",
                       "bot":{"role":"Growth","soul":"","instructions":"","expression":"neutral","notifications":true,"paused":false}}
                    ]
                  }
                }
                """.utf8))
        let all = ComposerPicker.mentions(for: "", in: workspace)
        #expect(all.map(\.name) == ["Milo", "Sol"])
        let filtered = ComposerPicker.mentions(for: "rev", in: workspace)
        #expect(filtered.isEmpty)
    }

    @Test func composerPickerFiltersBotGroupMentions() throws {
        let sol = try Wire.decoder().decode(
            Agents.Agent.self,
            from: Data(
                """
                {"id":"bot-sol","name":"Sol","folder":"sonata","provider":"google","status":"done",
                 "bot":{"role":"Growth analyst","soul":"","instructions":"","expression":"neutral","notifications":true,"paused":false}}
                """.utf8))
        let vera = try Wire.decoder().decode(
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

    @Test func compactBotGroupAvatarStackFitsInsideRowColumn() {
        let zero = GroupAvatarStackMetrics.totalWidth(
            memberCount: 0, itemSize: 22, overlapRatio: 0.48)
        let one = GroupAvatarStackMetrics.totalWidth(
            memberCount: 1, itemSize: 22, overlapRatio: 0.48)
        let three = GroupAvatarStackMetrics.totalWidth(
            memberCount: 3, itemSize: 22, overlapRatio: 0.48)
        let many = GroupAvatarStackMetrics.totalWidth(
            memberCount: 7, itemSize: 22, overlapRatio: 0.48)
        let headerThree = GroupAvatarStackMetrics.totalWidth(
            memberCount: 3, itemSize: 24, overlapRatio: 0.44)
        #expect(zero == 22)
        #expect(one == 22)
        #expect(three <= 46)
        #expect(many == three)
        #expect(headerThree > 50 && headerThree <= 52)
    }

    @Test func chatScrollStickinessDetectsBottomAndScrolledUpStates() {
        // Short conversation shorter than viewport is always near bottom.
        #expect(
            ChatScrollStickiness.isNearBottom(
                contentHeight: 200, contentInsetBottom: 0, offsetY: 0, containerHeight: 600))
        // Tall conversation scrolled to bottom.
        #expect(
            ChatScrollStickiness.isNearBottom(
                contentHeight: 2000, contentInsetBottom: 0, offsetY: 1400, containerHeight: 600))
        // Exact threshold boundary (64pt vs 64.01pt).
        #expect(
            ChatScrollStickiness.isNearBottom(
                contentHeight: 2000, contentInsetBottom: 0, offsetY: 1336, containerHeight: 600))
        #expect(
            !ChatScrollStickiness.isNearBottom(
                contentHeight: 2000, contentInsetBottom: 0, offsetY: 1335.99, containerHeight: 600))
        // Non-zero bottom content inset shifts maxY down.
        #expect(
            !ChatScrollStickiness.isNearBottom(
                contentHeight: 2000, contentInsetBottom: 80, offsetY: 1400, containerHeight: 600))
        #expect(
            ChatScrollStickiness.isNearBottom(
                contentHeight: 2000, contentInsetBottom: 80, offsetY: 1440, containerHeight: 600))
        // Overscroll at top (negative offsetY) in tall content is not near bottom.
        #expect(
            !ChatScrollStickiness.isNearBottom(
                contentHeight: 2000, contentInsetBottom: 0, offsetY: -40, containerHeight: 600))
        // Zero-height container before initial layout.
        #expect(
            !ChatScrollStickiness.isNearBottom(
                contentHeight: 500, contentInsetBottom: 0, offsetY: 0, containerHeight: 0))
        // User scrolled up well past threshold should not be yanked back.
        #expect(
            !ChatScrollStickiness.isNearBottom(
                contentHeight: 2000, contentInsetBottom: 0, offsetY: 800, containerHeight: 600))
        // Content growth while pinned to bottom re-anchors; never re-anchors while scrolled up or dragging.
        #expect(
            ChatScrollStickiness.shouldReanchor(
                previousContainerHeight: 600, containerHeight: 600,
                previousContentHeight: 900, contentHeight: 2400,
                isPinnedToBottom: true, isUserScrolling: false))
        #expect(
            !ChatScrollStickiness.shouldReanchor(
                previousContainerHeight: 600, containerHeight: 600,
                previousContentHeight: 900, contentHeight: 2400,
                isPinnedToBottom: false, isUserScrolling: false))
        #expect(
            !ChatScrollStickiness.shouldReanchor(
                previousContainerHeight: 600, containerHeight: 600,
                previousContentHeight: 900, contentHeight: 2400,
                isPinnedToBottom: true, isUserScrolling: true))
        // Container height growth (e.g. composer shrinking after send or keyboard dismiss) also reanchors.
        #expect(
            ChatScrollStickiness.shouldReanchor(
                previousContainerHeight: 380, containerHeight: 540,
                previousContentHeight: 2400, contentHeight: 2400,
                isPinnedToBottom: true, isUserScrolling: false))
        // Distance-aware reanchor prevents feedback loops when already settled at bottom,
        // recovers from unexpected jump-to-top drift while pinned, and respects loading older history.
        #expect(
            ChatScrollStickiness.distanceFromBottom(
                contentHeight: 2000, contentInsetBottom: 0, offsetY: 1400, containerHeight: 600)
                == 0)
        #expect(
            ChatScrollStickiness.distanceFromBottom(
                contentHeight: 2000, contentInsetBottom: 0, offsetY: 0, containerHeight: 600)
                == 1400)
        #expect(
            ChatScrollStickiness.distanceFromBottom(
                contentHeight: .nan, contentInsetBottom: 0, offsetY: 0, containerHeight: 600)
                == .infinity)
        #expect(
            !ChatScrollStickiness.isNearBottom(
                contentHeight: .nan, contentInsetBottom: 0, offsetY: 0, containerHeight: 600))
        #expect(
            !ChatScrollStickiness.shouldReanchor(
                previousContainerHeight: 600, containerHeight: 600,
                previousContentHeight: 2000, contentHeight: 2080,
                distanceFromBottom: 1,
                isPinnedToBottom: true, isUserScrolling: false))
        #expect(
            ChatScrollStickiness.shouldReanchor(
                previousContainerHeight: 600, containerHeight: 600,
                previousContentHeight: 2000, contentHeight: 2000,
                distanceFromBottom: 1400,
                isPinnedToBottom: true, isUserScrolling: false))
        #expect(
            !ChatScrollStickiness.shouldReanchor(
                previousContainerHeight: 600, containerHeight: 600,
                previousContentHeight: 2000, contentHeight: 2400,
                distanceFromBottom: 1400,
                isPinnedToBottom: true, isUserScrolling: false, isLoadingOlder: true))
    }

    @Test func botFormattingAvoidsDoubleHashAndEmptyRoleDot() {
        #expect(BotFormatting.folderTag("sonata") == "#sonata")
        #expect(BotFormatting.folderTag("#sonata") == "#sonata")
        #expect(BotFormatting.folderTag("#") == nil)
        #expect(BotFormatting.folderTag("#   ") == nil)
        #expect(BotFormatting.folderTag("   ") == nil)
        #expect(
            BotFormatting.memberSubtitle(role: "Growth analyst", folder: "sonata")
                == "Growth analyst · #sonata")
        #expect(BotFormatting.memberSubtitle(role: "", folder: "sonata") == "#sonata")
        #expect(BotFormatting.memberSubtitle(role: nil, folder: "#shield") == "#shield")
    }

    @Test func generalSettingsDefaultsFilterLearningProvidersAndAutofillOnEnable() throws {
        let providers = try [
            Wire.decoder().decode(
                Providers.Provider.self,
                from: Data(
                    #"{"id":"google","label":"Google","available":true,"models":["gemini-3-flash","gemini-3-pro"]}"#
                        .utf8)),
            Wire.decoder().decode(
                Providers.Provider.self,
                from: Data(
                    #"{"id":"openai","label":"OpenAI","available":true,"models":[]}"#.utf8)),
            Wire.decoder().decode(
                Providers.Provider.self,
                from: Data(
                    #"{"id":"opencode","label":"OpenCode","available":true,"models":["fireworks-ai/deepseek-v4-flash"]}"#
                        .utf8)),
        ]
        let settings = try Wire.decoder().decode(
            Settings.State.self,
            from: Data(
                """
                {
                  "providers": [
                    {"id":"google","enabled":true,"default_model":"gemini-3-flash","default_effort":"high"},
                    {"id":"openai","enabled":true,"default_model":"","default_effort":"high"},
                    {"id":"opencode","enabled":true,"default_model":"fireworks-ai/deepseek-v4-flash","default_effort":"high"}
                  ]
                }
                """.utf8))
        #expect(
            SettingsDefaults.learningProviderIds(providers: providers, settings: settings)
                == ["google", "opencode"])

        let chief = try Wire.decoder().decode(
            Settings.Chief.self,
            from: Data(
                #"{"self_learning":{"enabled":false,"provider":"","model":"stale-model"}}"#.utf8))
        let enabled = SettingsDefaults.togglingLearning(
            chief, enabled: true, providers: providers, settings: settings)
        #expect(enabled.selfLearning.enabled)
        #expect(enabled.selfLearning.provider == "google")
        #expect(enabled.selfLearning.model == "gemini-3-flash")

        let switched = SettingsDefaults.selectingLearningProvider(
            enabled, providerId: "opencode", providers: providers, settings: settings)
        #expect(switched.selfLearning.provider == "opencode")
        #expect(switched.selfLearning.model == "fireworks-ai/deepseek-v4-flash")
    }

    @Test func perModelEffortsMatchIssue219OpenCodeModelsAndReconcile() throws {
        #expect(
            Providers.normalizeEfforts([
                "xhigh", "minimal", "none", "max", "medium", "low", "high", "persistent",
                "ultra", "default", "HIGH", "",
            ])
                == [
                    "none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra",
                    "persistent",
                ])
        #expect(
            Providers.normalizeEfforts(["custom-b", "high", "custom-a", "default", "none"])
                == ["none", "high", "custom-b", "custom-a"])

        let opencodeJSON = ##"""
            {
              "id": "opencode",
              "label": "OpenCode",
              "available": true,
              "models": [
                "opencode/hy4-flash-free",
                "opencode/deepseek-v4.1-flash-free",
                "opencode/crux-alpha-free",
                "opencode/muse-ember-1.1-free",
                "opencode/nemotron-3.5-super-vl-free",
                "opencode/big-pickle"
              ],
              "efforts": ["high", "none"],
              "model_efforts": {
                "opencode/hy4-flash-free": ["high", "none", "default"],
                "opencode/deepseek-v4.1-flash-free": ["max", "low", "high"],
                "opencode/crux-alpha-free": ["max", "none", "low", "medium", "high", "xhigh"],
                "opencode/muse-ember-1.1-free": ["minimal", "low", "medium", "high", "xhigh", "max"],
                "opencode/nemotron-3.5-super-vl-free": ["none", "minimal", "low", "medium", "high", "xhigh"],
                "opencode/big-pickle": []
              }
            }
            """##
        let decoded = try Wire.decoder().decode(
            Providers.Provider.self, from: Data(opencodeJSON.utf8))
        var state = Providers.State()
        state.apply(.providerUpserted(decoded))
        let opencode = try #require(state.providers.first)

        #expect(opencode.efforts == ["none", "high"])
        #expect(
            opencode.resolvedEfforts(for: "opencode/hy4-flash-free") == ["none", "high"])
        #expect(
            opencode.resolvedEfforts(for: "opencode/deepseek-v4.1-flash-free")
                == ["low", "high", "max"])
        #expect(
            opencode.resolvedEfforts(for: "opencode/crux-alpha-free")
                == ["none", "low", "medium", "high", "xhigh", "max"])
        #expect(
            opencode.resolvedEfforts(for: "opencode/muse-ember-1.1-free")
                == ["minimal", "low", "medium", "high", "xhigh", "max"])
        #expect(
            opencode.resolvedEfforts(for: "opencode/nemotron-3.5-super-vl-free")
                == ["none", "minimal", "low", "medium", "high", "xhigh"])
        #expect(opencode.effortsForModel("opencode/big-pickle") == .known([]))
        #expect(opencode.resolvedEfforts(for: "opencode/big-pickle").isEmpty)
        #expect(!opencode.supportsEffort("high", for: "opencode/big-pickle"))
        #expect(opencode.reconcileEffort("high", for: "opencode/big-pickle") == nil)

        // Switching hy4-flash-free ("none") -> deepseek clears unsupported "none", keeps "high"
        #expect(opencode.reconcileEffort("none", for: "opencode/deepseek-v4.1-flash-free") == nil)
        #expect(
            opencode.reconcileEffort("HIGH", for: "opencode/deepseek-v4.1-flash-free") == "high")

        // Suffix-stripped and unique basename matching
        #expect(
            opencode.resolvedEfforts(for: "opencode/deepseek-v4.1-flash-free[high]")
                == ["low", "high", "max"])
        #expect(opencode.resolvedEfforts(for: "hy4-flash-free") == ["none", "high"])
        #expect(opencode.resolvedEfforts(for: "hy4-flash-free-high") == ["none", "high"])

        // Ambiguous basename and trailing slash fall back to provider-wide efforts
        let ambiguousJSON = ##"""
            {
              "id": "opencode",
              "label": "OpenCode",
              "available": true,
              "efforts": ["low", "medium"],
              "model_efforts": {
                "a/shared": ["high"],
                "b/shared": ["max"],
                "a/trailing/": ["none"]
              }
            }
            """##
        let ambiguous = try Wire.decoder().decode(
            Providers.Provider.self, from: Data(ambiguousJSON.utf8))
        #expect(ambiguous.effortsForModel("shared") == .fallback(["low", "medium"]))
        #expect(ambiguous.effortsForModel("trailing") == .fallback(["low", "medium"]))

        // Unprobed provider (efforts: [], modelEfforts: [:]) uses defaultEfforts and keeps saved effort
        let unprobed = try Wire.decoder().decode(
            Providers.Provider.self,
            from: Data(#"{"id":"custom","label":"Custom","available":true,"models":["m1"]}"#.utf8))
        #expect(unprobed.resolvedEfforts(for: "m1") == ["low", "medium", "high", "xhigh"])
        #expect(unprobed.reconcileEffort("max", for: "m1") == "max")
        #expect(Providers.resolvedEfforts(for: "m1", provider: nil) == Providers.defaultEfforts)
        #expect(Providers.reconcileEffort("max", for: "m1", provider: nil) == "max")
        #expect(Providers.reconcileEffort("  ", for: "m1", provider: nil) == nil)

        // Probed provider whose default model has no effort options hides effort for ""
        let defaultEmptyJSON = ##"""
            {
              "id": "opencode",
              "label": "OpenCode",
              "available": true,
              "models": ["opencode/big-pickle"],
              "efforts": [],
              "model_efforts": {
                "opencode/big-pickle": []
              }
            }
            """##
        let defaultEmpty = try Wire.decoder().decode(
            Providers.Provider.self, from: Data(defaultEmptyJSON.utf8))
        #expect(defaultEmpty.effortsForModel("") == .known([]))
        #expect(defaultEmpty.resolvedEfforts(for: "").isEmpty)
        #expect(defaultEmpty.reconcileEffort("high", for: "") == nil)
    }
}
