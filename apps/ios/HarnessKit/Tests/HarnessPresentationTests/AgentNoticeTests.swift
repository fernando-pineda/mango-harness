import Foundation
import HarnessProtocol
import Testing

@testable import HarnessPresentation

struct AgentNoticeTests {
    private func decodeNotice(_ json: String) throws -> Agents.AgentCompletionNotice {
        try Wire.decoder().decode(Agents.AgentCompletionNotice.self, from: Data(json.utf8))
    }

    private func decodeAgent(_ json: String) throws -> Agents.Agent {
        try Wire.decoder().decode(Agents.Agent.self, from: Data(json.utf8))
    }

    @Test func kindMapsRunStatus() {
        #expect(AgentNoticePresentation.kind(for: .done) == .done)
        #expect(AgentNoticePresentation.kind(for: .failed) == .failed)
        #expect(AgentNoticePresentation.kind(for: .running) == .running)
    }

    @Test func sentencesInEnglishAndSpanish() {
        #expect(
            AgentNoticePresentation.sentence(kind: .done, name: "Nori", lang: "en")
                == "Task Nori is done"
        )
        #expect(
            AgentNoticePresentation.sentence(kind: .done, name: "Nori", lang: "es")
                == "La tarea Nori está lista"
        )
        #expect(
            AgentNoticePresentation.sentence(kind: .failed, name: "Milo", lang: "en")
                == "Task Milo failed"
        )
        #expect(
            AgentNoticePresentation.sentence(kind: .failed, name: "Milo", lang: "es-MX")
                == "La tarea Milo falló"
        )
        #expect(
            AgentNoticePresentation.sentence(kind: .running, name: "Sol", lang: "en")
                == "Task Sol is running"
        )
        #expect(
            AgentNoticePresentation.sentence(kind: .running, name: "Sol", lang: "es")
                == "La tarea Sol está en curso"
        )
        #expect(
            AgentNoticePresentation.sentence(kind: .message, name: "Luma", lang: "en")
                == "Task Luma sent a message"
        )
        #expect(
            AgentNoticePresentation.sentence(kind: .message, name: "Luma", lang: "ES")
                == "La tarea Luma envió un mensaje"
        )

        // Empty or whitespace-only names omit the name cleanly.
        #expect(
            AgentNoticePresentation.sentence(kind: .done, name: "   ", lang: "en")
                == "Task is done"
        )
        #expect(
            AgentNoticePresentation.sentence(kind: .done, name: "", lang: "es")
                == "La tarea está lista"
        )
        #expect(
            AgentNoticePresentation.sentence(kind: .failed, name: "", lang: "en")
                == "Task failed"
        )
        #expect(
            AgentNoticePresentation.sentence(kind: .failed, name: "", lang: "es")
                == "La tarea falló"
        )
        #expect(
            AgentNoticePresentation.sentence(kind: .running, name: "", lang: "en")
                == "Task is running"
        )
        #expect(
            AgentNoticePresentation.sentence(kind: .running, name: "", lang: "es")
                == "La tarea está en curso"
        )
        #expect(
            AgentNoticePresentation.sentence(kind: .message, name: "", lang: "en")
                == "Task sent a message"
        )
        #expect(
            AgentNoticePresentation.sentence(kind: .message, name: "", lang: "es")
                == "La tarea envió un mensaje"
        )
    }

    @Test func displayNameAndSentenceFallbackToFirstTaskLine() throws {
        let withName = try decodeNotice(
            """
            {"agent_id":"a1","agent_name":"  Nori  ","folder":"sonata","task":"Refactor cache","status":"done","at":1}
            """)
        #expect(AgentNoticePresentation.displayName(for: withName) == "Nori")
        #expect(AgentNoticePresentation.sentence(for: withName, lang: "en") == "Task Nori is done")
        #expect(
            AgentNoticePresentation.sentence(for: withName, lang: "es")
                == "La tarea Nori está lista"
        )

        let withTaskFallback = try decodeNotice(
            """
            {"agent_id":"a2","agent_name":"   ","folder":"sonata","task":"\\n  Audit billing  \\nDetails","status":"failed","at":2}
            """)
        #expect(AgentNoticePresentation.displayName(for: withTaskFallback) == "Audit billing")
        #expect(
            AgentNoticePresentation.sentence(for: withTaskFallback, lang: "en")
                == "Task Audit billing failed"
        )
        #expect(
            AgentNoticePresentation.sentence(for: withTaskFallback, lang: "es")
                == "La tarea Audit billing falló"
        )

        let emptyBoth = try decodeNotice(
            """
            {"agent_id":"a3","agent_name":"","folder":"sonata","task":"\\n   ","status":"running","at":3}
            """)
        #expect(AgentNoticePresentation.displayName(for: emptyBoth) == "")
        #expect(AgentNoticePresentation.sentence(for: emptyBoth, lang: "en") == "Task is running")
        #expect(
            AgentNoticePresentation.sentence(for: emptyBoth, lang: "es")
                == "La tarea está en curso"
        )
    }

    @Test func foldAvatarResolutionPriority() throws {
        let profileById = Settings.AgentProfile(
            id: "prof-1",
            name: "Other",
            avatar: Settings.Avatar(expression: "focused", shape: "cloud", color: "#22aa88")
        )
        let profileByName = Settings.AgentProfile(
            id: "prof-2",
            name: "Nori",
            avatar: Settings.Avatar(expression: "happy", shape: "star", color: "#ff8800")
        )
        let profiles = [profileById, profileByName]

        // 1. Task-specific expression + valid fold shape wins over profileId and name match.
        let withTaskExpr = try decodeAgent(
            """
            {"id":"a-expr","name":"Nori","folder":"sonata","provider":"google","status":"done",
             "profile_id":"prof-1",
             "avatar":{"shape":"flower","color":"  ","expression":"wink"}}
            """)
        let noticeExpr = try decodeNotice(
            """
            {"agent_id":"a-expr","agent_name":"Nori","folder":"sonata","task":"Ship","status":"done","at":1}
            """)
        #expect(
            AgentNoticePresentation.foldAvatar(
                for: noticeExpr, agents: [withTaskExpr], profiles: profiles
            ) == Settings.Avatar(expression: "wink", shape: "flower", color: "#f8c48d")
        )

        // 2. profileId beats foldAvatar without expression.
        let withProfileId = try decodeAgent(
            """
            {"id":"a-prof","name":"Nori","folder":"sonata","provider":"google","status":"done",
             "profile_id":"prof-1",
             "avatar":{"shape":"petal","color":"#112233"}}
            """)
        let noticeProf = try decodeNotice(
            """
            {"agent_id":"a-prof","agent_name":"Nori","folder":"sonata","task":"Ship","status":"done","at":1}
            """)
        #expect(
            AgentNoticePresentation.foldAvatar(
                for: noticeProf, agents: [withProfileId], profiles: profiles
            ) == profileById.avatar
        )

        // 3. foldAvatar without expression beats case-insensitive name match.
        let withFoldOnly = try decodeAgent(
            """
            {"id":"a-fold","name":"nori","folder":"sonata","provider":"google","status":"done",
             "avatar":{"shape":"diamond","color":""}}
            """)
        let noticeFold = try decodeNotice(
            """
            {"agent_id":"a-fold","agent_name":"nori","folder":"sonata","task":"Ship","status":"done","at":1}
            """)
        #expect(
            AgentNoticePresentation.foldAvatar(
                for: noticeFold, agents: [withFoldOnly], profiles: profiles
            ) == Settings.Avatar(expression: "neutral", shape: "diamond", color: "#f8c48d")
        )

        // 4. Case-insensitive agent.name profile match when avatar is not a fold shape.
        let withNameMatch = try decodeAgent(
            """
            {"id":"a-name","name":"nori","folder":"sonata","provider":"google","status":"done",
             "avatar":{"shape":"legacy-bot","color":"#111111"}}
            """)
        let noticeName = try decodeNotice(
            """
            {"agent_id":"a-name","agent_name":"Someone","folder":"sonata","task":"Ship","status":"done","at":1}
            """)
        #expect(
            AgentNoticePresentation.foldAvatar(
                for: noticeName, agents: [withNameMatch], profiles: profiles
            ) == profileByName.avatar
        )

        // 5. Deployed agent with legacy shape and no matching profile falls back safely.
        let legacyOnly = try decodeAgent(
            """
            {"id":"a-legacy","name":"Ghost","folder":"sonata","provider":"google","status":"done",
             "avatar":{"shape":"unknown","color":"  ","expression":"alert"}}
            """)
        let noticeLegacy = try decodeNotice(
            """
            {"agent_id":"a-legacy","agent_name":"Ghost","folder":"sonata","task":"Ship","status":"done","at":1}
            """)
        #expect(
            AgentNoticePresentation.foldAvatar(
                for: noticeLegacy, agents: [legacyOnly], profiles: profiles
            ) == Settings.Avatar(expression: "alert", shape: "pocket", color: "#f8c48d")
        )

        // 6. Missing deployed agent matches profile by case-insensitive notice.agentName.
        let noticeMissingWithProfile = try decodeNotice(
            """
            {"agent_id":"gone-1","agent_name":"  NORI  ","folder":"sonata","task":"Ship","status":"done","at":1}
            """)
        #expect(
            AgentNoticePresentation.foldAvatar(
                for: noticeMissingWithProfile, agents: [], profiles: profiles
            ) == profileByName.avatar
        )

        // 7. Missing deployed agent with no profile match returns safe Fold fallback.
        let noticeMissing = try decodeNotice(
            """
            {"agent_id":"gone-2","agent_name":"Unknown","folder":"sonata","task":"Ship","status":"failed","at":1}
            """)
        #expect(
            AgentNoticePresentation.foldAvatar(
                for: noticeMissing, agents: [], profiles: profiles
            ) == Settings.Avatar(expression: "neutral", shape: "pocket", color: "#f8c48d")
        )
    }
}
