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
}
