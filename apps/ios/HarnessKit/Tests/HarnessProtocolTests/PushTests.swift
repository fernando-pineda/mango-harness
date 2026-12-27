import Foundation
import HarnessProtocol
import Testing

struct PushTests {
    private func profile(_ environment: String?) throws -> Data {
        var entitlements: [String: Any] = ["get-task-allow": false]
        entitlements["aps-environment"] = environment
        let plist = try PropertyListSerialization.data(
            fromPropertyList: ["Entitlements": entitlements], format: .xml, options: 0)
        return Data([0x30, 0x82, 0xff]) + plist + Data([0x00, 0xa0, 0x82])
    }

    @Test(arguments: [
        ("production", Push.Environment.production), ("development", .sandbox), (nil, nil),
    ])
    func theEnvironmentComesFromTheProfile(name: String?, environment: Push.Environment?) throws {
        #expect(Push.Environment(profile: try profile(name)) == environment)
    }

    @Test func aBrokenProfileHasNoEnvironment() {
        #expect(Push.Environment(profile: Data()) == nil)
        #expect(Push.Environment(profile: Data("</plist><?xml".utf8)) == nil)
    }

    @Test func aNotificationOpensItsTarget() {
        let gate: [AnyHashable: Any] = ["open": ["agent": "nori", "gate": "g-1"]]
        #expect(Push.Target(notification: gate) == .agent("nori"))
        #expect(Push.Target(notification: ["open": ["message": "m1"]]) == .chat)
        #expect(
            Push.Target(notification: ["open": ["bot": "bot-ops", "message": "am-1"]])
                == .bot("bot-ops"))
        #expect(
            Push.Target(notification: [
                "open": ["bot_group": "grp-growth", "bot": "bot-luna", "message": "gm-1"]
            ]) == .botGroup("grp-growth"))
        #expect(
            Push.Target(notification: ["open": ["group": "release-crew", "message": "gm-2"]])
                == .group("release-crew"))
        #expect(Push.Target(notification: ["open": ["bot": ""]]) == nil)
        #expect(Push.Target(notification: ["open": ["bot_group": ""]]) == nil)
        #expect(Push.Target(notification: ["open": ["group": ""]]) == nil)
        #expect(Push.Target(notification: [:]) == nil)
    }

    @Test func aNotificationSaysWhoSentIt() {
        #expect(
            Push.Sender(notification: ["sender": ["agent": "nori"]])
                == .agent(shape: "nori", avatar: nil))

        let profileAvatar = ["shape": "pocket", "color": "#a3e0df", "expression": "focused"]
        guard
            case .agent(let agentShape, let agentAvatar) = Push.Sender(notification: [
                "sender": ["agent": "tito", "avatar": profileAvatar]
            ])
        else {
            Issue.record("the profiled agent was not read")
            return
        }
        #expect(agentShape == "tito")
        #expect(agentAvatar?.shape == "pocket")
        #expect(agentAvatar?.color == "#a3e0df")
        #expect(agentAvatar?.expression == "focused")

        let avatar = ["shape": "bean", "color": "durazno", "expression": "feliz"]
        guard case .chief(let sent) = Push.Sender(notification: ["sender": ["chief": avatar]])
        else {
            Issue.record("the Chief was not read")
            return
        }
        #expect([sent.shape, sent.color, sent.expression] == ["bean", "durazno", "feliz"])

        // Direct bot sender with flat avatar fields.
        let flatBot: [String: Any] = [
            "id": "bot-ops",
            "name": "Ops",
            "shape": "star",
            "color": "#f29191",
            "expression": "worried",
        ]
        guard case .bot(let directBot) = Push.Sender(notification: ["sender": ["bot": flatBot]])
        else {
            Issue.record("the direct bot was not read")
            return
        }
        #expect(directBot.id == "bot-ops")
        #expect(directBot.name == "Ops")
        #expect(directBot.avatar.shape == "star")
        #expect(directBot.avatar.color == "#f29191")
        #expect(directBot.avatar.expression == "worried")
        #expect(directBot.group == nil)
        #expect(directBot.groupName == nil)

        // Group bot sender with nested avatar object and group destination metadata.
        let nestedBot: [String: Any] = [
            "id": "bot-luna",
            "name": "Luna",
            "avatar": ["shape": "flower", "color": "#b494f0", "expression": "happy"],
            "group": "grp-growth",
            "group_name": "Growth",
        ]
        guard case .bot(let groupBot) = Push.Sender(notification: ["sender": ["bot": nestedBot]])
        else {
            Issue.record("the group bot was not read")
            return
        }
        #expect(groupBot.id == "bot-luna")
        #expect(groupBot.group == "grp-growth")
        #expect(groupBot.groupName == "Growth")
        #expect(groupBot.avatar.shape == "flower")
        #expect(groupBot.avatar.color == "#b494f0")
        #expect(groupBot.avatar.expression == "happy")

        // Distinct person identifiers prevent Intents avatar cache collisions across bots in a group.
        #expect(
            Push.Sender.bot(directBot).personIdentifier
                != Push.Sender.bot(groupBot).personIdentifier)

        // Empty or invalid senders return nil gracefully.
        #expect(Push.Sender(notification: ["sender": [:] as [String: Any]]) == nil)
        #expect(Push.Sender(notification: ["sender": ["bot": [:] as [String: Any]]]) == nil)
    }

    @Test func resolvedAndViewedNotificationsAreSuppressed() throws {
        let json = """
        {
          "agents": [
            {
              "id": "sonata-1",
              "name": "Sonata",
              "folder": "sonata",
              "provider": "anthropic",
              "status": "gate",
              "inspector": {
                "kind": "gate",
                "id": "g-1",
                "title": "Publish batch",
                "summary": "",
                "facts": [],
                "files": [],
                "requested_at": 1
              }
            },
            {
              "id": "sonata-2",
              "name": "Sonata",
              "folder": "sonata",
              "provider": "anthropic",
              "status": "running"
            }
          ]
        }
        """
        let state = try Wire.decoder().decode(Agents.State.self, from: Data(json.utf8))
        let openPayload: [AnyHashable: Any] = ["open": ["agent": "sonata-1", "gate": "g-1"]]
        let oldGatePayload: [AnyHashable: Any] = ["open": ["agent": "sonata-1", "gate": "g-old"]]
        let resolvedPayload: [AnyHashable: Any] = ["open": ["agent": "sonata-2", "gate": "g-2"]]
        let gonePayload: [AnyHashable: Any] = ["open": ["agent": "missing", "gate": "g-9"]]

        let openRef = Push.GateRef(notification: openPayload)
        #expect(openRef == Push.GateRef(agent: "sonata-1", gate: "g-1"))
        #expect(Push.isGateOpen(openRef!, in: state))
        #expect(!Push.isGateOpen(Push.GateRef(notification: oldGatePayload)!, in: state))
        #expect(!Push.isGateOpen(Push.GateRef(notification: resolvedPayload)!, in: state))
        #expect(!Push.isGateOpen(Push.GateRef(notification: gonePayload)!, in: state))

        // Open gate presents banner unless the owner is already viewing that agent.
        #expect(
            Push.shouldPresent(
                target: .agent("sonata-1"), gateRef: openRef, in: state, hasState: true,
                viewingAgent: nil))
        #expect(
            !Push.shouldPresent(
                target: .agent("sonata-1"), gateRef: openRef, in: state, hasState: true,
                viewingAgent: "sonata-1"))

        // Bot and bot group notifications present unless already viewing that chat.
        #expect(
            Push.shouldPresent(
                target: .bot("bot-ops"), gateRef: nil, in: state, hasState: true,
                viewingAgent: nil, viewingBot: nil))
        #expect(
            !Push.shouldPresent(
                target: .bot("bot-ops"), gateRef: nil, in: state, hasState: true,
                viewingAgent: nil, viewingBot: "bot-ops"))
        #expect(
            Push.shouldPresent(
                target: .botGroup("grp-growth"), gateRef: nil, in: state, hasState: true,
                viewingAgent: nil, viewingBotGroup: nil))
        #expect(
            !Push.shouldPresent(
                target: .botGroup("grp-growth"), gateRef: nil, in: state, hasState: true,
                viewingAgent: nil, viewingBotGroup: "grp-growth"))
        #expect(
            Push.shouldPresent(
                target: .group("release-crew"), gateRef: nil, in: state, hasState: true,
                viewingAgent: nil, viewingGroup: nil))
        #expect(
            !Push.shouldPresent(
                target: .group("release-crew"), gateRef: nil, in: state, hasState: true,
                viewingAgent: nil, viewingGroup: "release-crew"))
        #expect(
            !Push.shouldPresent(
                target: .group("grp-growth"), gateRef: nil, in: state, hasState: true,
                viewingAgent: nil, viewingBotGroup: "grp-growth"))

        // Resolved, older, or removed gates are suppressed once state is loaded.
        #expect(
            !Push.shouldPresent(
                target: .agent("sonata-1"), gateRef: Push.GateRef(notification: oldGatePayload),
                in: state, hasState: true, viewingAgent: nil))
        #expect(
            !Push.shouldPresent(
                target: .agent("sonata-2"), gateRef: Push.GateRef(notification: resolvedPayload),
                in: state, hasState: true, viewingAgent: nil))
        #expect(
            !Push.shouldPresent(
                target: .agent("missing"), gateRef: Push.GateRef(notification: gonePayload),
                in: state, hasState: true, viewingAgent: nil))
        #expect(
            !Push.shouldPresent(
                target: .chat, gateRef: nil, in: state, hasState: true, viewingAgent: nil))

        // Before workspace state arrives, gate notifications still present unless viewed.
        #expect(
            Push.shouldPresent(
                target: .agent("sonata-2"), gateRef: Push.GateRef(notification: resolvedPayload),
                in: .defaultValue, hasState: false, viewingAgent: nil))
        // GateRef without a gate ID matches any open gate on that agent.
        let anyGateOnOpenAgent = Push.GateRef(notification: ["open": ["agent": "sonata-1"]])
        #expect(anyGateOnOpenAgent == Push.GateRef(agent: "sonata-1", gate: nil))
        #expect(Push.isGateOpen(anyGateOnOpenAgent!, in: state))
        // Empty agent strings are rejected by both Target and GateRef.
        let emptyAgentPayload: [AnyHashable: Any] = ["open": ["agent": "", "gate": "g-1"]]
        #expect(Push.Target(notification: emptyAgentPayload) == nil)
        #expect(Push.GateRef(notification: emptyAgentPayload) == nil)
    }
}
