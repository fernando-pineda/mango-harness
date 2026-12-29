import HarnessProtocol
import SwiftUI

struct AgentThinkingRow: View {
    @Environment(\.frozenNow) private var frozenNow
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    let segment: AgentThinkingSegment
    let isAgentActive: Bool
    let isExpanded: Bool
    let onToggle: () -> Void

    private var hasReasoning: Bool {
        !segment.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    private var isLiveThinking: Bool {
        segment.active && isAgentActive
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if hasReasoning {
                Button(action: onToggle) {
                    headerContent
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(.isButton)
            } else {
                headerContent
            }

            if isExpanded && hasReasoning {
                HStack(alignment: .top, spacing: 7) {
                    Rectangle()
                        .fill(Board.foregroundIconQuaternary)
                        .frame(width: 1)
                        .frame(width: 13)
                        .padding(.vertical, 2)
                        .accessibilityHidden(true)

                    Text(verbatim: segment.text.trimmingCharacters(in: .whitespacesAndNewlines))
                        .type(12)
                        .foregroundStyle(Theme.text3)
                        .fixedSize(horizontal: false, vertical: true)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .padding(.horizontal, 4)
                .padding(.top, 2)
                .padding(.bottom, 6)
                .transition(.opacity)
            }
        }
    }

    @ViewBuilder
    private var headerContent: some View {
        if isLiveThinking && frozenNow == nil && !reduceMotion {
            TimelineView(.periodic(from: .now, by: 0.2)) { timeline in
                let nowMs = Int(timeline.date.timeIntervalSince1970 * 1000)
                let phase = Int((timeline.date.timeIntervalSinceReferenceDate * 5).rounded(.down)) % 3
                headerRow(nowMs: nowMs, twinklePhase: phase)
            }
        } else {
            let nowMs = frozenNow ?? Int(Date().timeIntervalSince1970 * 1000)
            headerRow(nowMs: nowMs, twinklePhase: 0)
        }
    }

    private func headerRow(nowMs: Int, twinklePhase: Int) -> some View {
        HStack(spacing: 7) {
            Image(systemName: "sparkles")
                .font(.system(size: isLiveThinking ? 12.5 : 11.5, weight: .medium))
                .foregroundStyle(
                    isLiveThinking
                        ? Theme.text2.opacity(twinklePhase == 0 ? 1.0 : (twinklePhase == 1 ? 0.65 : 0.42))
                        : Theme.text3
                )
                .frame(width: 13, height: 13)
                .accessibilityHidden(true)

            titleLabel
                .font(.geist(12.5, .medium))
                .foregroundStyle(isLiveThinking ? Theme.text2 : Theme.text3)
                .lineLimit(1)

            if isLiveThinking, segment.startedAt > 0 {
                Text(verbatim: formatActivityDuration(nowMs - segment.startedAt))
                    .mono(11)
                    .foregroundStyle(Theme.text3)
                    .fixedSize()
            }

            if hasReasoning {
                Icon("chevron-right", 12)
                    .foregroundStyle(Theme.text3)
                    .rotationEffect(.degrees(isExpanded ? 90 : 0))
                    .accessibilityHidden(true)
            }

            Spacer(minLength: 0)
        }
        .padding(.vertical, 3)
        .padding(.horizontal, 4)
        .contentShape(.rect)
    }

    private var titleLabel: Text {
        if isLiveThinking {
            return Text("Thinking")
        }
        if let finishedAt = segment.finishedAt, finishedAt > segment.startedAt, segment.startedAt > 0 {
            let dur = formatActivityDuration(finishedAt - segment.startedAt)
            return Text("Thought for \(dur)")
        }
        return Text("Thought")
    }
}

private struct ToolTreeElbow: View {
    let isLast: Bool

    var body: some View {
        GeometryReader { geo in
            Path { path in
                let x: CGFloat = 0.5
                let midY: CGFloat = 11
                let bend: CGFloat = 6
                let reach: CGFloat = 12
                let endY = isLast ? (midY - bend) : geo.size.height
                path.move(to: CGPoint(x: x, y: 0))
                path.addLine(to: CGPoint(x: x, y: max(0, endY)))
                path.move(to: CGPoint(x: x, y: max(0, midY - bend)))
                path.addQuadCurve(
                    to: CGPoint(x: x + bend, y: midY),
                    control: CGPoint(x: x, y: midY)
                )
                path.addLine(to: CGPoint(x: reach, y: midY))
            }
            .stroke(Board.foregroundIconQuaternary, lineWidth: 1)
        }
        .frame(width: 15)
        .accessibilityHidden(true)
    }
}

struct AgentToolCallRow: View {
    let toolCall: AgentToolCall
    let isExpanded: Bool
    let onToggle: () -> Void

    private var isFailed: Bool { toolCall.status == .failed }

    private var primaryTarget: String? {
        if let t = toolCall.target, !t.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return t
        }
        return toolCall.targets.first
    }

    private var extraTargets: [String] {
        toolCall.targets.filter { $0 != primaryTarget }
    }

    private var trimmedDetail: String? {
        let d = toolCall.detail?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        return d.isEmpty ? nil : d
    }

    private var trimmedOutput: String? {
        let o = toolCall.output?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        return o.isEmpty ? nil : o
    }

    private var isExpandable: Bool {
        !extraTargets.isEmpty || trimmedDetail != nil || trimmedOutput != nil
    }

    private var durationLabel: String? {
        guard toolCall.status != .running,
            let finishedAt = toolCall.finishedAt,
            finishedAt > toolCall.startedAt,
            toolCall.startedAt > 0
        else { return nil }
        return formatActivityDuration(finishedAt - toolCall.startedAt)
    }

    private enum DetailEntry: Identifiable {
        case targets([String])
        case detail(String)
        case output(String)

        var id: String {
            switch self {
            case .targets: "targets"
            case .detail: "detail"
            case .output: "output"
            }
        }
    }

    private var detailEntries: [DetailEntry] {
        var rows: [DetailEntry] = []
        if !extraTargets.isEmpty { rows.append(.targets(extraTargets)) }
        if let d = trimmedDetail { rows.append(.detail(d)) }
        if let o = trimmedOutput { rows.append(.output(o)) }
        return rows
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if isExpandable {
                Button(action: onToggle) {
                    headerRow
                }
                .buttonStyle(.plain)
            } else {
                headerRow
            }

            if isExpanded && isExpandable {
                let entries = detailEntries
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(Array(entries.enumerated()), id: \.element.id) { idx, entry in
                        HStack(alignment: .top, spacing: 2) {
                            ToolTreeElbow(isLast: idx + 1 == entries.count)
                            detailView(entry)
                                .padding(.vertical, 3)
                                .frame(maxWidth: .infinity, alignment: .leading)
                        }
                    }
                }
                .padding(.leading, 10)
                .padding(.trailing, 4)
                .padding(.bottom, 4)
                .transition(.opacity)
            }
        }
    }

    @ViewBuilder
    private func detailView(_ entry: DetailEntry) -> some View {
        switch entry {
        case .targets(let targets):
            ScrollView(.horizontal) {
                HStack(spacing: 4) {
                    ForEach(targets, id: \.self) { target in
                        toolTargetChip(target)
                    }
                }
            }
            .scrollIndicators(.hidden)
        case .detail(let detail):
            Text(verbatim: detail)
                .mono(11.5)
                .foregroundStyle(isFailed && trimmedOutput == nil ? Theme.red : Theme.text2)
                .fixedSize(horizontal: false, vertical: true)
        case .output(let output):
            Text(verbatim: output)
                .mono(11)
                .foregroundStyle(isFailed ? Theme.red : Theme.text3)
                .fixedSize(horizontal: false, vertical: true)
        }
    }

    private var headerRow: some View {
        HStack(spacing: 7) {
            statusGlyph
            Image(systemName: kindSymbol)
                .font(.system(size: 11.5, weight: .medium))
                .foregroundStyle(isFailed ? Theme.red : Theme.text3)
                .frame(width: 14, height: 14)
                .accessibilityHidden(true)

            titleText
                .font(.geist(12.5, .medium))
                .foregroundStyle(isFailed ? Theme.red : Theme.text2)
                .lineLimit(1)

            if let primaryTarget {
                toolTargetChip(primaryTarget)
            }

            Spacer(minLength: 4)

            if let durationLabel {
                Text(verbatim: durationLabel)
                    .mono(10.5)
                    .foregroundStyle(Theme.text3)
                    .fixedSize()
            }

            if isExpandable {
                Icon("chevron-right", 12)
                    .foregroundStyle(Theme.text3)
                    .rotationEffect(.degrees(isExpanded ? 90 : 0))
                    .accessibilityHidden(true)
            }
        }
        .padding(.vertical, 3)
        .padding(.horizontal, 4)
        .contentShape(.rect)
    }

    @ViewBuilder
    private var statusGlyph: some View {
        switch toolCall.status {
        case .running:
            OrangeSpinnerGlyph(size: 13, lineWidth: 1.8)
        case .done:
            BoardCompletedCheckGlyph(size: 13)
        case .failed:
            Image(systemName: "xmark.circle.fill")
                .font(.system(size: 13))
                .foregroundStyle(Theme.red)
                .accessibilityHidden(true)
        }
    }

    private var kindSymbol: String {
        switch toolCall.kind {
        case .reading: "doc"
        case .editing: "pencil"
        case .searching: "magnifyingglass"
        case .browsing: "globe"
        case .running: "chevron.left.forwardslash.chevron.right"
        case .delegating: "person.2"
        case .thinking: "sparkles"
        case .replying: "bubble.left"
        }
    }

    private var titleText: Text {
        let trimmed = toolCall.title.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmed.isEmpty {
            return Text(verbatim: trimmed)
        }
        switch toolCall.kind {
        case .reading: return Text("Read file")
        case .editing: return Text("Edit file")
        case .searching: return Text("Search")
        case .browsing: return Text("Browse")
        case .running: return Text("Run command")
        case .delegating: return Text("Subagent")
        case .thinking: return Text("Thinking")
        case .replying: return Text("Reply")
        }
    }

    private func toolTargetChip(_ label: String) -> some View {
        Text(verbatim: label)
            .mono(11)
            .foregroundStyle(Theme.text2)
            .lineLimit(1)
            .padding(.horizontal, 6)
            .padding(.vertical, 1.5)
            .background(Theme.hover, in: .rect(cornerRadius: 5))
            .overlay(
                RoundedRectangle(cornerRadius: 5)
                    .stroke(Board.borderButtonDefault.opacity(0.5), lineWidth: 0.75)
            )
    }
}

private func formatActivityDuration(_ ms: Int) -> String {
    let clamped = max(0, ms)
    if clamped < 10_000 {
        return String(format: "%.1fs", Double(clamped) / 1000.0)
    }
    let secs = clamped / 1000
    if secs < 60 {
        return "\(secs)s"
    }
    return String(format: "%dm %02ds", secs / 60, secs % 60)
}
