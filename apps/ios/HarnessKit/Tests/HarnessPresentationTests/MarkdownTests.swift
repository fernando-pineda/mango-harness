import Foundation
import Testing

@testable import HarnessPresentation

struct MarkdownTests {
    private func run(
        _ text: String, bold: Bool = false, italic: Bool = false, code: Bool = false,
        link: String? = nil
    ) -> Markdown.Run {
        let link = link.flatMap(URL.init(string:))
        return .init(
            text: text, style: .init(isBold: bold, isItalic: italic, isCode: code, link: link))
    }

    private func runs(_ source: String, isArriving: Bool = false) -> [Markdown.Run] {
        guard case .paragraph(let runs)? = Markdown.blocks(source, isArriving: isArriving).first
        else { return [] }
        return runs
    }

    @Test func drawsBoldItalicAndCode() {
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
    }

    @Test(arguments: [
        "2 * 3 * 4", "2*3*4", "2 ** 3 ** 4", "snake_case_name", "src/*.ts y lib/*.ts", "*.ts",
        "un **resto sin cerrar", "un `resto sin cerrar", "a * b", "***", "[x] hecho", "lista[0](1)",
        "[abre](javascript:alert(1))", "[a](/ruta)", "![foto](https://a.mx/b.png)", "~~no~~",
        "src/**/*.ts y lib/**/*.ts", "(src/**, lib/**)", "x**2 + y**2 = z**2",
        "__init__.py",
        "\"*\" y \"*.ts\"", "mh-*-a y mh-*-b", "[](/a)", "~/bin", "| a | b |\n|---|---|", "> cita",
        "#web-app", "<b>hola</b>", "5 < 6 & 7",
    ])
    func leavesTheRestAsWritten(_ source: String) {
        #expect(Markdown.blocks(source) == [.paragraph([run(source)])])
    }

    @Test func escapedMarksAreText() {
        #expect(runs(#"\*no\* C:\Users \[x\](y)"#) == [run(#"*no* C:\Users [x](y)"#)])
    }

    @Test func drawsLinks() {
        #expect(
            runs("Mira [el **PR**](https://a.mx/pull/1_2 \"t\") o https://a.mx/x_y_z.") == [
                run("Mira "), run("el ", link: "https://a.mx/pull/1_2"),
                run("PR", bold: true, link: "https://a.mx/pull/1_2"), run(" o "),
                run("https://a.mx/x_y_z", link: "https://a.mx/x_y_z"), run("."),
            ])
        #expect(runs("[a](mailto:a@a.mx)") == [run("a", link: "mailto:a@a.mx")])
        let wiki = "https://es.wikipedia.org/wiki/A_(b)"
        #expect(runs("(\(wiki))") == [run("("), run(wiki, link: wiki), run(")")])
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
                .code("let a = \"**no**\"\n\n  - ni esto"),
                .paragraph([run("Fin")]),
            ])
    }

    @Test func aNumberInsideAParagraphIsNotAList() {
        #expect(
            Markdown.blocks("Fue en\n2026. Luego\n\n---\nya") == [
                .paragraph([run("Fue en\n2026. Luego")]), .paragraph([run("---\nya")]),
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
            let shown = Markdown.blocks(String(source[..<end]), isArriving: true).map { block in
                switch block {
                case .paragraph(let runs), .heading(let runs), .item(_, _, let runs):
                    runs.map(\.text).joined()
                case .code(let code): code
                }
            }
            #expect(!shown.joined().contains { "*`[]#".contains($0) }, "\(shown)")
        }
        #expect(
            runs("ya **casi", isArriving: true) == [run("ya "), run("casi", bold: true)])
        #expect(runs("un **resto\n\notro", isArriving: true) == [run("un **resto")])
        #expect(runs("![foto](/a", isArriving: true) == [run("![foto](/a")])
        #expect(runs("~500", isArriving: true) == [run("~500")])
    }

    @Test func plainTextHasNoMarks() {
        #expect(
            Markdown.plain("## Plan\n- **uno** `a`\n1. [dos](https://a.mx)")
                == "Plan\n• uno a\n1. dos")
    }
}
