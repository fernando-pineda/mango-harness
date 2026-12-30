import Foundation
import HarnessProtocol
import Testing

@testable import HarnessPresentation

struct MessagePreviewTests {
    @Test func stripsHeadingsBoldLinksImagesCodeBlocksAndNewlines() {
        #expect(
            MessagePreview.format(
                "## Daily Recap ###\n\nChecked #sonata and #162.",
                attachmentHint: "Attachment"
            ) == "Daily Recap Checked #sonata and #162."
        )

        #expect(
            MessagePreview.format(
                "Spent **$217.87** on *4 signups*, __note__ _here_, ***both***, ~~old~~, act_1852365662292955 and 2 * 3.",
                attachmentHint: "Attachment"
            )
                == "Spent $217.87 on 4 signups, note here, both, old, act_1852365662292955 and 2 * 3."
        )

        #expect(
            MessagePreview.format(
                "See [**PR #482**](https://github.com/org/repo/pull/482) and [Rust](https://en.wikipedia.org/wiki/Rust_(programming_language)) [NO_REPLY]",
                attachmentHint: "Attachment"
            ) == "See PR #482 and Rust [NO_REPLY]"
        )

        #expect(
            MessagePreview.format(
                "Chart: ![CPA trend](https://cdn.example.com/cpa.png) and ![](https://cdn.example.com/raw.png)",
                attachmentHint: "Attachment"
            ) == "Chart: CPA trend and Attachment"
        )

        #expect(
            MessagePreview.format(
                "![](https://cdn.example.com/raw.png)",
                attachmentHint: "Archivo adjunto"
            ) == "Archivo adjunto"
        )

        #expect(
            MessagePreview.format(
                "Run `cargo test` or ``a `b` c``:\n```rust\nlet total = a * b;\n```\n~~~sh\nnpm test\n~~~",
                attachmentHint: "Attachment"
            ) == "Run cargo test or a `b` c: let total = a * b; npm test"
        )

        #expect(
            MessagePreview.format(
                "> **Note:**\r\n> - [x] First item\r\n> - [ ] Second item\n\n1. Step one\n2)   Step   two\t!",
                attachmentHint: "Attachment"
            ) == "Note: First item Second item Step one Step two !"
        )

        #expect(
            MessagePreview.format(
                "Updated file:///Users/dev/app/src/workspace.rs#L10-L24. Opened file://localhost/tmp/Q4%20Report.pdf?v=2!",
                attachmentHint: "Attachment"
            ) == "Updated workspace.rs. Opened Q4 Report.pdf!"
        )

        #expect(MessagePreview.format("", attachmentHint: "Attachment") == "")
        #expect(MessagePreview.format("   \n\t\r\n  ", attachmentHint: "Attachment") == "")
        #expect(MessagePreview.format("```\n\n```\n---", attachmentHint: "Attachment") == "")

        #expect(
            MessagePreview.format(
                "No faltará `enviará` ni `correrá`, fooba€, y file://localhosté/informe.pdf",
                attachmentHint: "Attachment"
            ) == "No faltará enviará ni correrá, fooba€, y informe.pdf"
        )

        let huge = String(repeating: "word ", count: 1000)
        let bounded = MessagePreview.format(huge, attachmentHint: "Attachment")
        #expect(bounded.count <= MessagePreview.maxPreviewChars)
        #expect(!bounded.isEmpty)
        #expect(!bounded.hasSuffix(" "))

        let manyBrackets = String(repeating: "[", count: 50_000)
        #expect(
            MessagePreview.format(manyBrackets, attachmentHint: "Attachment").count
                == MessagePreview.maxPreviewChars)

        let manyTicks = String(repeating: "`", count: 50_000)
        #expect(MessagePreview.format(manyTicks, attachmentHint: "Attachment") == "")
    }

    @Test func botPreviewFallsBackFromMessagesToAttachmentRoleAndFolder() throws {
        let withMarkdown = try Wire.decoder().decode(
            Agents.Agent.self,
            from: Data(
                """
                {"id":"bot-1","name":"Sol","folder":"sonata","provider":"google","status":"done",
                 "messages":[
                   {"id":"m1","sender":"agent","text":"## Recap\\n**CPA** down 13%","at":1},
                   {"id":"m2","sender":"chief","text":"","at":2}
                 ],
                 "bot":{"role":"Growth analyst","soul":"","instructions":"","expression":"neutral","notifications":true,"paused":false}}
                """.utf8))
        #expect(
            MessagePreview.botPreview(withMarkdown, attachmentHint: "Attachment")
                == "Recap CPA down 13%")

        let withAttachment = try Wire.decoder().decode(
            Agents.Agent.self,
            from: Data(
                """
                {"id":"bot-2","name":"Sol","folder":"sonata","provider":"google","status":"done",
                 "messages":[
                   {"id":"m1","sender":"agent","text":"  ","at":1,
                    "attachments":[{"id":"a1","kind":"image","name":"funnel.png","mime":"image/png","size":123,"path":"/v1/chat/attachments/a1"}]}
                 ],
                 "bot":{"role":"Growth analyst","soul":"","instructions":"","expression":"neutral","notifications":true,"paused":false}}
                """.utf8))
        #expect(
            MessagePreview.botPreview(withAttachment, attachmentHint: "Attachment") == "funnel.png")

        let emptyMessages = try Wire.decoder().decode(
            Agents.Agent.self,
            from: Data(
                """
                {"id":"bot-3","name":"Sol","folder":"sonata","provider":"google","status":"done",
                 "messages":[{"id":"m1","sender":"agent","text":"  \\n  ","at":1}],
                 "bot":{"role":"Growth analyst","soul":"","instructions":"","expression":"neutral","notifications":true,"paused":false}}
                """.utf8))
        #expect(
            MessagePreview.botPreview(emptyMessages, attachmentHint: "Attachment")
                == "Growth analyst")

        let noRole = try Wire.decoder().decode(
            Agents.Agent.self,
            from: Data(
                """
                {"id":"bot-4","name":"Sol","folder":"sonata","provider":"google","status":"done",
                 "messages":[],
                 "bot":{"role":"  ","soul":"","instructions":"","expression":"neutral","notifications":true,"paused":false}}
                """.utf8))
        #expect(MessagePreview.botPreview(noRole, attachmentHint: "Attachment") == "sonata")
    }

    @Test func botPreviewFormatsAgentCompletionNoticesInEnglishAndSpanish() throws {
        let withDoneNotice = try Wire.decoder().decode(
            Agents.Agent.self,
            from: Data(
                """
                {"id":"bot-5","name":"Sol","folder":"sonata","provider":"google","status":"done",
                 "messages":[
                   {"id":"m1","sender":"agent","text":"Earlier update","at":1},
                   {"id":"m2","sender":"chief","text":"","at":2,
                    "agent_completion":{"agent_id":"a1","agent_name":"Nori","folder":"sonata","task":"Ship","status":"done","at":2}}
                 ],
                 "bot":{"role":"Growth analyst","soul":"","instructions":"","expression":"neutral","notifications":true,"paused":false}}
                """.utf8))
        #expect(
            MessagePreview.botPreview(withDoneNotice, attachmentHint: "Attachment")
                == "Task Nori is done"
        )
        #expect(
            MessagePreview.botPreview(withDoneNotice, attachmentHint: "Archivo adjunto", lang: "es")
                == "La tarea Nori está lista"
        )

        let withFailedNotice = try Wire.decoder().decode(
            Agents.Agent.self,
            from: Data(
                """
                {"id":"bot-6","name":"Sol","folder":"sonata","provider":"google","status":"done",
                 "messages":[
                   {"id":"m1","sender":"chief","text":"  ","at":1,
                    "agent_completion":{"agent_id":"a2","agent_name":"Milo","folder":"sonata","task":"Fix CI","status":"failed","at":1}}
                 ],
                 "bot":{"role":"Growth analyst","soul":"","instructions":"","expression":"neutral","notifications":true,"paused":false}}
                """.utf8))
        #expect(
            MessagePreview.botPreview(withFailedNotice, attachmentHint: "Attachment", lang: "en")
                == "Task Milo failed"
        )
        #expect(
            MessagePreview.botPreview(withFailedNotice, attachmentHint: "Archivo adjunto", lang: "es")
                == "La tarea Milo falló"
        )
    }
}
