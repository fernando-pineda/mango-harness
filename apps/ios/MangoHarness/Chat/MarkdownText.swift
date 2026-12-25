import HarnessPresentation
import SwiftUI

struct MarkdownText: View {
    @Environment(AppModel.self) private var app
    let source: String
    let isArriving: Bool

    var body: some View {
        MarkdownBlocks(blocks: Markdown.blocks(source, isArriving: isArriving), ink: Theme.text)
            .environment(
                \.openURL,
                OpenURLAction { url in
                    if let target = FileTarget.parse(url) {
                        app.viewingFile = target
                        return .handled
                    }
                    return .systemAction
                })
    }
}

private struct MarkdownBlocks: View {
    @Environment(\.dynamicTypeSize) private var typeSize
    let blocks: [Markdown.Block]
    let ink: Color

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(blocks.indices, id: \.self) { index in
                row(blocks[index])
                    .padding(
                        .top, index == 0 ? 0 : gap(from: blocks[index - 1], to: blocks[index]))
            }
        }
        .foregroundStyle(ink)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder
    private func row(_ block: Markdown.Block) -> some View {
        switch block {
        case .paragraph(let runs):
            prose(runs)
        case .heading(let runs):
            prose(runs, isBold: true).accessibilityAddTraits(.isHeader)
        case .item(let marker, let depth, let runs):
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(marker).type(16).foregroundStyle(Theme.text3)
                prose(runs)
            }
            .padding(.leading, CGFloat(depth) * 18)
            .accessibilityElement(children: .combine)
        case .task(let checked, let depth, let runs):
            HStack(alignment: .top, spacing: 8) {
                taskBox(checked)
                prose(runs)
            }
            .padding(.leading, CGFloat(depth) * 18)
            .accessibilityElement(children: .combine)
        case .code(let language, let code):
            codeBlock(code: code, language: language)
        case .quote(let inner):
            MarkdownBlocks(blocks: inner, ink: Theme.text2)
                .padding(.leading, 12)
                .overlay(alignment: .leading) {
                    RoundedRectangle(cornerRadius: 1)
                        .fill(Theme.lineStrong)
                        .frame(width: 2)
                }
                .accessibilityElement(children: .contain)
        case .rule:
            Rectangle()
                .fill(Theme.line)
                .frame(height: 0.5)
                .frame(maxWidth: .infinity)
                .padding(.vertical, 4)
                .accessibilityHidden(true)
        case .table(let align, let head, let rows):
            table(align: align, head: head, rows: rows)
        case .media(let items):
            InlineMediaStripView(
                items: items.map(ChatMediaItem.init(fileMedia:)),
                alignment: .leading)
        }
    }

    private func taskBox(_ checked: Bool) -> some View {
        ZStack {
            RoundedRectangle(cornerRadius: 4)
                .fill(checked ? Theme.blue : Color.clear)
                .overlay {
                    RoundedRectangle(cornerRadius: 4)
                        .stroke(checked ? Theme.blue : Theme.lineStrong, lineWidth: 1)
                }
                .frame(width: 14, height: 14)
            if checked {
                Image(systemName: "checkmark")
                    .font(.system(size: 9, weight: .bold))
                    .foregroundStyle(.white)
            }
        }
        .frame(width: 14, height: 14)
        .padding(.top, 3)
        .accessibilityHidden(true)
    }

    private func codeBlock(code: String, language: String?) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            if let language {
                Text(language).mono(11, .semibold).foregroundStyle(Theme.muted)
                    .accessibilityHidden(true)
            }
            Text(code).mono(13.5).lineSpacing(3).foregroundStyle(Theme.text2)
        }
    }

    private func table(
        align: [Markdown.Alignment], head: [[Markdown.Run]], rows: [[[Markdown.Run]]]
    ) -> some View {
        ScrollView(.horizontal, showsIndicators: false) {
            Grid(alignment: .leading, horizontalSpacing: 0, verticalSpacing: 0) {
                GridRow {
                    ForEach(align.indices, id: \.self) { column in
                        tableCell(
                            head.indices.contains(column) ? head[column] : [],
                            isHeader: true, align: align[column], ink: Theme.text2
                        )
                        .overlay(alignment: .bottom) {
                            Rectangle().fill(Theme.lineStrong).frame(height: 0.5)
                        }
                        .gridColumnAlignment(horizontal(align[column]))
                    }
                }
                ForEach(rows.indices, id: \.self) { rowIndex in
                    GridRow {
                        ForEach(align.indices, id: \.self) { column in
                            tableCell(
                                column < rows[rowIndex].count ? rows[rowIndex][column] : [],
                                isHeader: false, align: align[column], ink: ink
                            )
                            .overlay(alignment: .top) {
                                Rectangle().fill(Theme.lineSoft).frame(height: 0.5)
                            }
                            .gridColumnAlignment(horizontal(align[column]))
                        }
                    }
                }
            }
        }
        .accessibilityElement(children: .contain)
    }

    private func tableCell(
        _ runs: [Markdown.Run], isHeader: Bool, align: Markdown.Alignment, ink: Color
    ) -> some View {
        prose(runs, isBold: isHeader, ink: ink)
            .multilineTextAlignment(textAlignment(align))
            .padding(.horizontal, 10)
            .padding(.vertical, 6)
            .frame(maxWidth: .infinity, alignment: swiftUI(align))
    }

    private func swiftUI(_ align: Markdown.Alignment) -> Alignment {
        switch align {
        case .leading: .leading
        case .center: .center
        case .trailing: .trailing
        }
    }

    private func horizontal(_ align: Markdown.Alignment) -> HorizontalAlignment {
        switch align {
        case .leading: .leading
        case .center: .center
        case .trailing: .trailing
        }
    }

    private func textAlignment(_ align: Markdown.Alignment) -> TextAlignment {
        switch align {
        case .leading: .leading
        case .center: .center
        case .trailing: .trailing
        }
    }

    private func gap(from last: Markdown.Block, to next: Markdown.Block) -> CGFloat {
        if isItem(last), isItem(next) { 5 } else { 11 }
    }

    private func isItem(_ block: Markdown.Block) -> Bool {
        if case .item = block { return true }
        if case .task = block { return true }
        return false
    }

    private func prose(_ runs: [Markdown.Run], isBold: Bool = false, ink: Color? = nil) -> some View {
        let color = ink ?? self.ink
        let text = runs.reduce(into: AttributedString()) { text, run in
            var piece = AttributedString(run.text)
            let weight = isBold || run.style.isBold
            piece.font =
                switch (run.style.isCode, run.style.isItalic) {
                case (true, _): .mono(14.5, weight ? .semibold : .regular)
                case (_, true): .oblique(16, weight ? .bold : .regular, typeSize)
                default: .geist(16, weight ? .bold : .regular)
                }
            if run.style.isCode {
                piece.backgroundColor = Theme.chip
                piece.foregroundColor = color
            }
            if run.style.isStrike {
                piece.strikethroughStyle = .single
            }
            if let link = run.style.link {
                piece.link = link
                piece.foregroundColor = Theme.blue
            }
            text += piece
        }
        return Text(text).foregroundStyle(color).lineSpacing(4)
    }
}
