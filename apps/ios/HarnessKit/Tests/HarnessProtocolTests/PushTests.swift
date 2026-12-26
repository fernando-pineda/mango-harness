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

    @Test func aNotificationOpensItsAgentOrTheChat() {
        let gate: [AnyHashable: Any] = ["open": ["agent": "nori", "gate": "g-1"]]
        #expect(Push.Target(notification: gate) == .agent("nori"))
        #expect(Push.Target(notification: ["open": ["message": "m1"]]) == .chat)
        #expect(Push.Target(notification: [:]) == nil)
    }

    @Test func aNotificationSaysWhoSentIt() {
        #expect(Push.Sender(notification: ["sender": ["agent": "nori"]]) == .agent(shape: "nori"))
        let avatar = ["shape": "bean", "color": "durazno", "expression": "feliz"]
        guard case .chief(let sent) = Push.Sender(notification: ["sender": ["chief": avatar]])
        else {
            Issue.record("the Chief was not read")
            return
        }
        #expect([sent.shape, sent.color, sent.expression] == ["bean", "durazno", "feliz"])
        #expect(Push.Sender(notification: ["sender": [:] as [String: Any]]) == nil)
    }

    @Test func resolvedAndViewedGateNotificationsAreSuppressed() throws {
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
