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

    @Test func theGroupChiefAndRosterResolveProfileMembers() throws {
        let json = #"""
            {"agents":{"agents":[
              {"id":"architect-1","name":"Architect","profileId":"architect","status":"running","group":"mango"},
              {"id":"child-1","name":"Child","parent":"architect-1","status":"done"},
              {"id":"builder-1","name":"Builder","profileId":"builder","status":"done"},
              {"id":"outsider","name":"Outsider","status":"done"}
            ],"groups":[
              {"id":"mango","name":"Mango Harness","members":["architect","builder"],"chief":"architect"}
            ]}}
            """#
        let state = try Wire.decoder().decode(WorkspaceState.self, from: Data(json.utf8)).agents
        let group = try #require(state.groups.first)
        #expect(state.groupChief(for: group)?.id == "architect-1")
        #expect(state.ungroupedTopLevel.map(\.id) == ["builder-1", "outsider"])
        #expect(
            Set(state.groupAgents(group).map(\.id))
                == Set(["architect-1", "child-1"]))
        #expect(state.memberAgent("builder")?.id == "builder-1")
        #expect(state.agentIsGroupChief(state.memberAgent("architect")!, group))
        #expect(!state.agentIsGroupChief(state.memberAgent("builder")!, group))
    }
}
