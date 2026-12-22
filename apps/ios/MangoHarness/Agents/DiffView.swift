import HarnessProtocol
import SwiftUI

struct DiffStat: View {
    let additions: Int
    let deletions: Int
    var size: CGFloat = 11.5

    var body: some View {
        HStack(spacing: 7) {
            Text(verbatim: "+\(additions)").foregroundStyle(Theme.green)
            Text(verbatim: "-\(deletions)").foregroundStyle(Theme.red)
        }
        .mono(size)
        .fixedSize()
        .accessibilityElement()
        .accessibilityLabel("Lines added: \(additions), removed: \(deletions)")
    }
}

struct FileDiffView: View {
    let file: Agents.FileDiff
    let isCollapsible: Bool
    @State private var isOpen: Bool

    init(file: Agents.FileDiff, isCollapsible: Bool, isOpen: Bool) {
        self.file = file
        self.isCollapsible = isCollapsible
        _isOpen = State(initialValue: isOpen)
    }

    var body: some View {
        VStack(spacing: 0) {
            if isCollapsible {
                Button {
                    isOpen.toggle()
                } label: {
                    header
                }
                .buttonStyle(.plain)
                .accessibilityValue(isOpen ? "Open" : "Closed")
            } else {
                header
            }
            if isOpen {
                LazyVStack(spacing: 0) {
                    ForEach(file.lines.indices, id: \.self) { DiffLineView(line: file.lines[$0]) }
                }
                .padding(.bottom, 8)
            }
        }
        .background(Theme.drawerCode, in: .rect(cornerRadius: 13))
        .clipShape(.rect(cornerRadius: 13))
        .animation(.easeOut(duration: 0.16), value: isOpen)
    }

    private var header: some View {
        HStack(spacing: 8) {
            if isCollapsible {
                Icon("disclosure", 11)
                    .rotationEffect(.degrees(isOpen ? 90 : 0))
                    .foregroundStyle(Theme.muted)
            } else {
                Icon("file", 13).foregroundStyle(Theme.muted)
            }
            ViewThatFits(in: .horizontal) {
                Text(file.path)
                Text(file.path.split(separator: "/").suffix(2).joined(separator: "/"))
                    .truncationMode(.head)
            }
            .mono(12)
            .foregroundStyle(Theme.text2)
            .lineLimit(1)
            .accessibilityElement()
            .accessibilityLabel(file.path)
            Spacer(minLength: 0)
            DiffStat(additions: file.additions, deletions: file.deletions)
        }
        .padding(.horizontal, 12)
        .frame(minHeight: 44)
        .contentShape(.rect)
    }
}

private struct DiffLineView: View {
    let line: Agents.DiffLine

    private var look: (sign: String, tint: Color, fill: Color, ink: Color) {
        switch line.kind {
        case .context: (" ", .clear, .clear, Theme.text)
        case .add: ("+", Theme.green, Theme.diffAdd, Theme.text)
        case .del: ("-", Theme.red, Theme.diffDelete, Theme.text2)
        case .hunk: (" ", .clear, .clear, Theme.muted)
        }
    }

    var body: some View {
        let look = look
        HStack(alignment: .firstTextBaseline, spacing: 0) {
            number(line.oldNo)
            number(line.newNo)
            Text(look.sign).foregroundStyle(look.tint).frame(width: 13)
            Text(line.text.isEmpty ? " " : line.text)
                .foregroundStyle(look.ink)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .mono(11.2)
        .lineSpacing(3)
        .padding(.vertical, 2)
        .padding(.trailing, 8)
        .background(look.fill, in: .rect)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(Text(verbatim: "\(look.sign) \(line.text)"))
    }

    private func number(_ value: Int?) -> some View {
        Text(value.map(String.init) ?? "")
            .mono(10)
            .foregroundStyle(Theme.muted.opacity(0.85))
            .lineLimit(1)
            .minimumScaleFactor(0.6)
            .padding(.trailing, 5)
            .frame(width: 23, alignment: .trailing)
    }
}
