import HarnessPresentation
import SwiftUI

struct MarkdownText: View {
    @Environment(\.dynamicTypeSize) private var typeSize
    let source: String
    let isArriving: Bool

    var body: some View {
        let blocks = Markdown.blocks(source, isArriving: isArriving)
        VStack(alignment: .leading, spacing: 0) {
            ForEach(blocks.indices, id: \.self) { index in
                row(blocks[index])
                    .padding(.top, index == 0 ? 0 : gap(from: blocks[index - 1], to: blocks[index]))
            }
        }
        .foregroundStyle(Theme.text)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder
    private func row(_ block: Markdown.Block) -> some View {
        switch block {
        case .paragraph(let runs): prose(runs)
        case .heading(let runs): prose(runs, isBold: true).accessibilityAddTraits(.isHeader)
        case .item(let marker, let depth, let runs):
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(marker).type(16).foregroundStyle(Theme.text3)
                prose(runs)
            }
            .padding(.leading, CGFloat(depth) * 18)
            .accessibilityElement(children: .combine)
        case .code(let code):
            Text(code).mono(13.5).lineSpacing(3).foregroundStyle(Theme.text2)
        }
    }

    private func gap(from last: Markdown.Block, to next: Markdown.Block) -> CGFloat {
        if case .item = last, case .item = next { 5 } else { 11 }
    }

    private func prose(_ runs: [Markdown.Run], isBold: Bool = false) -> some View {
        let text = runs.reduce(into: AttributedString()) { text, run in
            var piece = AttributedString(run.text)
            let weight = isBold || run.style.isBold
            piece.font =
                switch (run.style.isCode, run.style.isItalic) {
                case (true, _): .mono(14.5, weight ? .semibold : .regular)
                case (_, true): .oblique(16, weight ? .bold : .regular, typeSize)
                default: .geist(16, weight ? .bold : .regular)
                }
            piece.link = run.style.link
            text += piece
        }
        return Text(text).lineSpacing(4)
    }
}
