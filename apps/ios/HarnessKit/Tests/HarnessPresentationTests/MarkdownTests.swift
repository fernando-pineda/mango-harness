import Foundation
import Testing

@testable import HarnessPresentation

struct MarkdownTests {
    private func run(
        _ text: String, bold: Bool = false, italic: Bool = false, code: Bool = false,
        link: String? = nil, strike: Bool = false
    ) -> Markdown.Run {
        let link = link.flatMap(URL.init(string:))
        return .init(
            text: text,
            style: .init(
                isBold: bold, isItalic: italic, isCode: code, link: link, isStrike: strike))
    }

    private func runs(_ source: String, isArriving: Bool = false) -> [Markdown.Run] {
        guard case .paragraph(let runs)? = Markdown.blocks(source, isArriving: isArriving).first
        else { return [] }
        return runs
    }

    private func visible(_ blocks: [Markdown.Block]) -> [String] {
        blocks.flatMap { block -> [String] in
            switch block {
            case .paragraph(let runs), .heading(let runs):
                return [runs.map(\.text).joined()]
            case .item(_, _, let runs), .task(_, _, let runs):
                return [runs.map(\.text).joined()]
            case .code(_, let code):
                return [code]
            case .quote(let inner):
                return visible(inner)
            case .rule:
                return []
            case .table(_, let head, let rows):
                return ([head] + rows).flatMap { $0.map { $0.map(\.text).joined() } }
            case .media(let items):
                return items.map(\.displayName)
            }
        }
    }

    @Test func drawsBoldItalicCodeAndStrike() {
        #expect(
            runs("**Frida** espera *tu* _visto_ en `a**b**.ts`.") == [
                run("Frida", bold: true), run(" espera "), run("tu", italic: true), run(" "),
                run("visto", italic: true), run(" en "), run("a**b**.ts", code: true), run("."),
            ])
        #expect(
            runs("**uno *dos*** ***tres*** **`cuatro`**") == [
                run("uno ", bold: true), run("dos", bold: true, italic: true), run(" "),
                run("tres", bold: true, italic: true), run(" "),
                run("cuatro", bold: true, code: true),
            ])
        #expect(runs("**Nota:**listo") == [run("Nota:", bold: true), run("listo")])
        #expect(runs("~~no~~ y ~5~") == [run("no", strike: true), run(" y ~5~")])
        #expect(runs("~500") == [run("~500")])
    }

    @Test(arguments: [
        "2 * 3 * 4", "2*3*4", "2 ** 3 ** 4", "snake_case_name", "src/*.ts y lib/*.ts", "*.ts",
        "un **resto sin cerrar", "un `resto sin cerrar", "a * b", "***x", "[x] hecho",
        "lista[0](1)", "[abre](javascript:alert(1))", "[a](/ruta)", "![otra](b.png)",
        "~5~", "~500", "src/**/*.ts y lib/**/*.ts", "(src/**, lib/**)", "x**2 + y**2 = z**2",
        "__init__.py", "\"*\" y \"*.ts\"", "mh-*-a y mh-*-b", "[](/a)", "~/bin",
        "a | b y c ~ d", "#web-app", "<b>hola</b>", "<javascript:alert(1)>", "5 < 6 & 7",
    ])
    func leavesTheRestAsWritten(_ source: String) {
        #expect(Markdown.blocks(source) == [.paragraph([run(source)])])
    }

    @Test func escapedMarksAreText() {
        #expect(runs(#"\*no\* C:\Users \[x\](y)"#) == [run(#"*no* C:\Users [x](y)"#)])
    }

    @Test func drawsLinksAndAutolinks() {
        #expect(
            runs("Mira [el **PR**](https://a.mx/pull/1_2 \"t\") o https://a.mx/x_y_z.") == [
                run("Mira "), run("el ", link: "https://a.mx/pull/1_2"),
                run("PR", bold: true, link: "https://a.mx/pull/1_2"), run(" o "),
                run("https://a.mx/x_y_z", link: "https://a.mx/x_y_z"), run("."),
            ])
        #expect(runs("[a](mailto:a@a.mx)") == [run("a", link: "mailto:a@a.mx")])
        let wiki = "https://es.wikipedia.org/wiki/A_(b)"
        #expect(runs("(\(wiki))") == [run("("), run(wiki, link: wiki), run(")")])
        #expect(
            runs("mira www.ejemplo.com/a y <https://a.mx/b>") == [
                run("mira "), run("www.ejemplo.com/a", link: "http://www.ejemplo.com/a"),
                run(" y "), run("https://a.mx/b", link: "https://a.mx/b"),
            ])
        #expect(
            runs("mira <mailto:a@a.mx> y <frida@a.mx>") == [
                run("mira "), run("mailto:a@a.mx", link: "mailto:a@a.mx"), run(" y "),
                run("frida@a.mx", link: "mailto:frida@a.mx"),
            ])
    }

    @Test func drawsHeadingsListsAndCode() {
        let source = """
            ## Plan *corto* ##
            Primero:
            - uno
              sigue
            - dos
                1. dentro
                2. otra
            * tres

            3. sigue el número
            ```swift
            let a = "**no**"

              - ni esto
            ```
            Fin
            """
        #expect(
            Markdown.blocks(source) == [
                .heading([run("Plan "), run("corto", italic: true)]),
                .paragraph([run("Primero:")]),
                .item(marker: "•", depth: 0, [run("uno\nsigue")]),
                .item(marker: "•", depth: 0, [run("dos")]),
                .item(marker: "1.", depth: 1, [run("dentro")]),
                .item(marker: "2.", depth: 1, [run("otra")]),
                .item(marker: "•", depth: 0, [run("tres")]),
                .item(marker: "3.", depth: 0, [run("sigue el número")]),
                .code(
                    language: "swift", "let a = \"**no**\"\n\n  - ni esto"),
                .paragraph([run("Fin")]),
            ])
    }

    @Test func drawsTablesWithAlignmentAndInlineFormat() {
        let source = """
            | Name | Score | Status |
            |:-----|:-----:|-------:|
            | **alpha** | `98` | [ok](https://a.mx) |
            | beta | 100 | - |
            """
        #expect(
            Markdown.blocks(source) == [
                .table(
                    align: [.leading, .center, .trailing],
                    head: [[run("Name")], [run("Score")], [run("Status")]],
                    rows: [
                        [
                            [run("alpha", bold: true)], [run("98", code: true)],
                            [run("ok", link: "https://a.mx")],
                        ],
                        [[run("beta")], [run("100")], [run("-")]],
                    ])
            ])
        #expect(
            Markdown.blocks("a | b\n--- | ---\n1 | 2") == [
                .table(
                    align: [.leading, .leading],
                    head: [[run("a")], [run("b")]],
                    rows: [[[run("1")], [run("2")]]])
            ])
        #expect(Markdown.plain("| a | b |\n|---|---|\n| 1 | 2 |") == "a\tb\n1\t2")
        #expect(
            Markdown.blocks("| a | b |\n|---|---|\n| 1 |") == [
                .table(
                    align: [.leading, .leading], head: [[run("a")], [run("b")]],
                    rows: [[[run("1")]]])
            ])
    }

    @Test func drawsQuotesRulesTasksAndNestedContent() {
        #expect(
            Markdown.blocks("> cita **fuerte**\n> - uno\n> - dos") == [
                .quote([
                    .paragraph([run("cita "), run("fuerte", bold: true)]),
                    .item(marker: "•", depth: 0, [run("uno")]),
                    .item(marker: "•", depth: 0, [run("dos")]),
                ])
            ])
        #expect(
            Markdown.blocks("> > dentro") == [
                .quote([.quote([.paragraph([run("dentro")])])])
            ])
        #expect(
            Markdown.blocks("> cita\nusa a->b") == [
                .quote([.paragraph([run("cita\nusa a->b")])])
            ])
        #expect(runs("a \\| b") == [run("a | b")])
        #expect(
            Markdown.blocks("a\n\n---\n\nb") == [
                .paragraph([run("a")]), .rule, .paragraph([run("b")]),
            ])
        #expect(Markdown.blocks("***") == [.rule])
        #expect(
            Markdown.blocks("- [ ] uno\n- [x] dos\n  - [ ] tres") == [
                .task(checked: false, depth: 0, [run("uno")]),
                .task(checked: true, depth: 0, [run("dos")]),
                .task(checked: false, depth: 1, [run("tres")]),
            ])
        #expect(
            Markdown.blocks("- [ ] uno\n- [X] dos") == [
                .task(checked: false, depth: 0, [run("uno")]),
                .task(checked: true, depth: 0, [run("dos")]),
            ])
        #expect(
            Markdown.blocks("```\nlet a = 1\n```") == [
                .code(language: nil, "let a = 1")
            ])
        #expect(
            Markdown.blocks("~~~python\nprint(1)\n~~~") == [
                .code(language: "python", "print(1)")
            ])
        #expect(Markdown.blocks("```swift\nlet a = 1\n```") == [.code(language: "swift", "let a = 1")])
    }

    @Test func aNumberInsideAParagraphIsNotAList() {
        #expect(
            Markdown.blocks("Fue en\n2026. Luego\n\n---\nya") == [
                .paragraph([run("Fue en\n2026. Luego")]), .rule, .paragraph([run("ya")]),
            ])
        #expect(
            Markdown.blocks("antes\n---\ndespués") == [
                .paragraph([run("antes\n---\ndespués")])
            ])
    }

    @Test func neverShowsAMarkWhileTheTextArrives() {
        let source = """
            ## **Plan** con `steps.ts`
            **Dos
            líneas** y **Frida** abrió *un gate* en `steps.ts`, mira [el PR](https://a.mx/1).
            - **uno**
            1. `dos`
            ```ts
            const a = 1
            ```
            """
        for end in source.indices {
            let shown = visible(Markdown.blocks(String(source[..<end]), isArriving: true))
            #expect(!shown.joined().contains { "*`[]#".contains($0) }, "\(shown)")
        }
        #expect(
            runs("ya **casi", isArriving: true) == [run("ya "), run("casi", bold: true)])
        #expect(runs("un **resto\n\notro", isArriving: true) == [run("un **resto")])
        #expect(runs("![foto](/a", isArriving: true) == [run("![foto](/a")])
        #expect(runs("~500", isArriving: true) == [run("~500")])
        #expect(
            runs("~~casi", isArriving: true) == [run("casi", strike: true)])
    }

    @Test func neverShowsMarksWhileTablesQuotesAndTasksArrive() {
        let source = "| Caso | Antes | Ahora |\n|---|:---:|---:|\n| **uno** | `1` | ~~no~~ |\n\n> cita **fuerte**\n- [ ] pendiente\n- [x] listo\n\n---\n"
        for end in source.indices {
            let shown = visible(Markdown.blocks(String(source[..<end]), isArriving: true))
            #expect(!shown.joined().contains { "*`[]#~|>".contains($0) }, "\(shown)")
        }
        let complete = Markdown.blocks(source)
        #expect(complete.contains { if case .table = $0 { return true } else { return false } })
        #expect(complete.contains { if case .quote = $0 { return true } else { return false } })
        #expect(complete.contains { if case .task = $0 { return true } else { return false } })
        #expect(complete.contains { if case .rule = $0 { return true } else { return false } })
    }

    @Test func plainTextHasNoMarks() {
        #expect(
            Markdown.plain("## Plan\n- **uno** `a`\n1. [dos](https://a.mx)")
                == "Plan\n• uno a\n1. dos")
        #expect(
            Markdown.plain("| a | **b** |\n|---|---|\n| `1` | ~~2~~ |")
                == "a\tb\n1\t2")
        #expect(
            Markdown.plain("> cita\n- [x] listo") == "cita\n• listo")
        #expect(Markdown.plain("a\n\n---\n\nb") == "a\nb")
    }

    @Test func extractsInlineFileMediaWithoutLeakingRawFileUrls() {
        let source = """
            Preview ready:
            ![](file:///Users/demo/mockups/contact-sheet.png)
            Watch [clip.mp4](file:///Users/demo/recordings/clip.mp4) or open file:///Users/demo/specs/brief.pdf.
            Code literal: `![](file:///Users/demo/ignored.png)`
            """
        let blocks = Markdown.blocks(source)
        let mediaItems = blocks.flatMap { block -> [InlineFileMedia] in
            if case .media(let items) = block { return items }
            return []
        }
        #expect(mediaItems.compactMap { $0.target?.path } == [
            "/Users/demo/mockups/contact-sheet.png",
            "/Users/demo/recordings/clip.mp4",
            "/Users/demo/specs/brief.pdf",
        ])
        #expect(mediaItems.map(\.kind) == [.image, .video, .pdf])
        let shown = visible(blocks).joined(separator: "\n")
        #expect(!shown.contains("file:///Users/demo/mockups"))
        #expect(MediaKind.fromExtension("voice.mp3") == .audio)
        #expect(MediaKind.fromExtension("vector.svg") == .image)
        #expect(MediaKind.classify(name: "blob", mime: "application/pdf") == .pdf)

        let spaced = Markdown.blocks("![](<file:///Users/demo/My Shot.png>)")
        #expect(spaced == [.media([
            InlineFileMedia(
                target: FileTarget(path: "/Users/demo/My Shot.png"),
                alt: nil,
                kind: .image
            )
        ])])

        let indented = Markdown.blocks("    ![](file:///Users/demo/code.png)")
        #expect(!indented.contains { if case .media = $0 { return true } else { return false } })

        let quoted = Markdown.blocks("> Watch [clip.mp4](file:///Users/demo/clip.mp4)")
        guard case .quote(let inner) = quoted.first else {
            Issue.record("expected quote block")
            return
        }
        #expect(inner.contains { if case .media = $0 { return true } else { return false } })
    }

    @Test func extractsRemoteMarkdownImagesWithoutAffectingWebLinksOrCode() {
        let source = """
            ### Colony Flow! · [App Store](https://apps.apple.com/us/app/id1)
            ![Colony Flow 1](https://cdn.example.com/7.png/600x900bb.jpg)
            ![Colony Flow 2](https://cdn.example.com/9.png/600x900bb.jpg)

            Inline ![hero](https://cdn.example.com/hero.webp) and `![code](https://cdn.example.com/code.png)`.
            """
        let blocks = Markdown.blocks(source)
        let mediaBlocks = blocks.compactMap { block -> [InlineFileMedia]? in
            if case .media(let items) = block { return items }
            return nil
        }
        #expect(mediaBlocks.count == 2)
        #expect(mediaBlocks[0].compactMap { $0.remoteURL?.absoluteString } == [
            "https://cdn.example.com/7.png/600x900bb.jpg",
            "https://cdn.example.com/9.png/600x900bb.jpg",
        ])
        #expect(mediaBlocks[0].map(\.displayName) == ["Colony Flow 1", "Colony Flow 2"])
        #expect(mediaBlocks[1].compactMap { $0.remoteURL?.absoluteString } == [
            "https://cdn.example.com/hero.webp",
        ])
        let shown = visible(blocks).joined(separator: "\n")
        #expect(!shown.contains("![Colony Flow 1]"))
        #expect(shown.contains("App Store"))
        #expect(shown.contains("![code](https://cdn.example.com/code.png)"))

        // Streaming trailing partial remote image waits until complete.
        let arriving = Markdown.blocks(
            "![Colony Flow 1](https://cdn.example.com/7.png", isArriving: true)
        #expect(!arriving.contains { if case .media = $0 { return true } else { return false } })

        // Reject userinfo, control chars, and encoded // local paths.
        #expect(InlineFileMedia.parseRemoteImageURL("https://user:pass@example.com/a.png") == nil)
        #expect(InlineFileMedia.parseRemoteImageURL("https://example.com/\u{07}a.png") == nil)
        #expect(InlineFileMedia.parseLocalMediaPath("/%2Fevil.com/x.png") == nil)
        #expect(
            InlineFileMedia.parseLocalMediaPath("/Users/demo/shot.png")?.path
                == "/Users/demo/shot.png")
    }
}
