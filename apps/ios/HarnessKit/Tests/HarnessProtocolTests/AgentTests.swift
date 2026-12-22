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
}
