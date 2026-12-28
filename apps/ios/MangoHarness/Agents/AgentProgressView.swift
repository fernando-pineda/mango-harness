import HarnessPresentation
import SwiftUI

struct AgentProgressPill: View {
    let model: AgentProgressModel
    let isOpen: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 5) {
                if model.isDone {
                    BoardCompletedCheckGlyph(size: 14)
                } else {
                    BoardProgressRingGlyph(
                        fraction: max(model.fraction, 0.18), size: 14, lineWidth: 2.2)
                }
                progressTitle(model)
                    .font(.geist(11.5, .medium))
                    .foregroundStyle(isOpen ? Theme.text : Theme.text2)
                    .lineLimit(1)
                Icon("chevron-down", 11)
                    .foregroundStyle(Theme.text3)
                    .rotationEffect(.degrees(isOpen ? 180 : 0))
            }
            .padding(.horizontal, 8)
            .frame(minHeight: 24)
            .background(isOpen ? Theme.selected : Theme.hover, in: .capsule)
            .contentShape(.capsule.inset(by: -8))
        }
        .buttonStyle(.plain)
        .accessibilityLabel(
            model.isDone ? Text("All steps completed") : Text("\(model.remaining) steps left"))
    }
}

struct AgentProgressPopover: View {
    let model: AgentProgressModel
    let onClose: () -> Void

    var body: some View {
        BoardPopoverSurface(radius: 16, padding: 12, spacing: 8) {
            HStack(spacing: 8) {
                if model.isDone {
                    BoardCompletedCheckGlyph(size: 16)
                } else {
                    BoardProgressRingGlyph(
                        fraction: max(model.fraction, 0.18), size: 16, lineWidth: 2.4)
                }
                progressTitle(model)
                    .boardFont(.body2Medium)
                    .foregroundStyle(Theme.text2)
                Spacer(minLength: 0)
                BoardCloseButton(size: .xs, label: "Minimize progress", action: onClose)
            }

            ScrollView {
                VStack(alignment: .leading, spacing: 3) {
                    ForEach(model.steps) { step in
                        HStack(spacing: 8) {
                            stepBadge(step.state)
                            Text(verbatim: step.label)
                                .boardFont(
                                    step.state == .active ? .body2Medium : .body2Regular
                                )
                                .foregroundStyle(stepColor(step.state))
                                .frame(maxWidth: .infinity, alignment: .leading)
                        }
                        .padding(.horizontal, 6)
                        .padding(.vertical, 5)
                        .background(
                            step.state == .active ? Board.backgroundPrimaryHover : .clear,
                            in: .rect(cornerRadius: 12)
                        )
                    }
                }
            }
            .scrollBounceBehavior(.basedOnSize)
            .frame(maxHeight: 220)
            .fixedSize(horizontal: false, vertical: true)
        }
        .boardPopoverTransition(anchor: .bottom)
    }

    private func stepColor(_ state: AgentProgressModel.StepState) -> Color {
        switch state {
        case .done: Theme.text3
        case .active: Theme.text
        case .pending: Theme.text2
        }
    }

    @ViewBuilder
    private func stepBadge(_ state: AgentProgressModel.StepState) -> some View {
        switch state {
        case .done:
            BoardCompletedCheckGlyph(size: 15)
        case .active:
            BoardProgressRingGlyph(fraction: 0.58, size: 15, lineWidth: 1.8)
        case .pending:
            BoardPendingCircleGlyph(size: 15)
        }
    }
}

private func progressTitle(_ model: AgentProgressModel) -> Text {
    if model.isDone {
        return Text("All steps completed")
    }
    return Text("\(model.remaining) steps left")
}

struct OrangeSpinnerGlyph: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.frozenNow) private var frozenNow
    @State private var spinning = false
    let size: CGFloat
    var lineWidth: CGFloat = 2.0

    var body: some View {
        let shouldAnimate = !reduceMotion && frozenNow == nil
        ZStack {
            Circle()
                .stroke(Theme.orangeSpinner.opacity(0.18), lineWidth: lineWidth)
            Circle()
                .trim(from: 0, to: 0.62)
                .stroke(
                    Theme.orangeSpinner,
                    style: StrokeStyle(lineWidth: lineWidth, lineCap: .round)
                )
                .rotationEffect(.degrees(shouldAnimate ? (spinning ? 360 : 0) : -40))
                .task(id: shouldAnimate) {
                    if shouldAnimate {
                        spinning = false
                        withAnimation(.linear(duration: 0.95).repeatForever(autoreverses: false)) {
                            spinning = true
                        }
                    } else {
                        spinning = false
                    }
                }
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}

struct SubagentsPill: View {
    let model: SubagentsModel
    let isOpen: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 5) {
                if model.activeCount > 0 {
                    OrangeSpinnerGlyph(size: 14, lineWidth: 2.0)
                } else if model.anyFailed {
                    Image(systemName: "xmark.circle.fill")
                        .font(.system(size: 14))
                        .foregroundStyle(Theme.red)
                } else {
                    BoardCompletedCheckGlyph(size: 14)
                }
                subagentsPillTitle(model)
                    .font(.geist(11.5, .medium))
                    .foregroundStyle(isOpen ? Theme.text : Theme.text2)
                    .lineLimit(1)
                Icon("chevron-down", 11)
                    .foregroundStyle(Theme.text3)
                    .rotationEffect(.degrees(isOpen ? 180 : 0))
            }
            .padding(.horizontal, 8)
            .frame(minHeight: 24)
            .background(isOpen ? Theme.selected : Theme.hover, in: .capsule)
            .contentShape(.capsule.inset(by: -8))
        }
        .buttonStyle(.plain)
        .accessibilityLabel(subagentsPillTitle(model))
    }
}

struct SubagentsPopover: View {
    @Environment(\.frozenNow) private var frozenNow
    let model: SubagentsModel
    let onClose: () -> Void

    var body: some View {
        if model.activeCount > 0 {
            Ticking(every: 1) { nowMs in
                popoverContent(nowMs: nowMs)
            }
        } else {
            popoverContent(nowMs: frozenNow ?? Int(Date().timeIntervalSince1970 * 1000))
        }
    }

    private func popoverContent(nowMs: Int) -> some View {
        BoardPopoverSurface(radius: 16, padding: 12, spacing: 8) {
            HStack(spacing: 8) {
                if model.activeCount > 0 {
                    OrangeSpinnerGlyph(size: 16, lineWidth: 2.2)
                } else if model.anyFailed {
                    Image(systemName: "xmark.circle.fill")
                        .font(.system(size: 16))
                        .foregroundStyle(Theme.red)
                } else {
                    BoardCompletedCheckGlyph(size: 16)
                }
                subagentsPopoverTitle(model)
                    .boardFont(.body2Medium)
                    .foregroundStyle(Theme.text2)
                Spacer(minLength: 0)
                BoardCloseButton(size: .xs, label: "Minimize subagents", action: onClose)
            }

            ScrollView {
                VStack(alignment: .leading, spacing: 3) {
                    ForEach(model.items) { item in
                        HStack(alignment: .top, spacing: 8) {
                            itemGlyph(item.state)
                                .padding(.top, 2)
                            VStack(alignment: .leading, spacing: 2) {
                                HStack(spacing: 6) {
                                    Text(verbatim: item.name)
                                        .boardFont(
                                            item.state == .running ? .body2Medium : .body2Regular
                                        )
                                        .foregroundStyle(itemColor(item.state))
                                        .lineLimit(1)
                                    Spacer(minLength: 4)
                                    if item.startedAt > 0 {
                                        Text(
                                            verbatim: formatElapsed(
                                                (item.finishedAt ?? nowMs) - item.startedAt)
                                        )
                                        .mono(10.5)
                                        .foregroundStyle(Theme.text3)
                                    }
                                }
                                itemSubtitle(item)
                                    .type(11.5)
                                    .foregroundStyle(Theme.text3)
                                    .lineLimit(1)
                            }
                        }
                        .padding(.horizontal, 6)
                        .padding(.vertical, 5)
                        .background(
                            item.state == .running ? Board.backgroundPrimaryHover : .clear,
                            in: .rect(cornerRadius: 12)
                        )
                    }
                }
            }
            .scrollBounceBehavior(.basedOnSize)
            .frame(maxHeight: 220)
            .fixedSize(horizontal: false, vertical: true)
        }
        .boardPopoverTransition(anchor: .bottom)
    }

    private func itemColor(_ state: SubagentsModel.ItemState) -> Color {
        switch state {
        case .running: Theme.text
        case .failed: Theme.red
        case .gate: Theme.text2
        case .done: Theme.text3
        }
    }

    @ViewBuilder
    private func itemGlyph(_ state: SubagentsModel.ItemState) -> some View {
        switch state {
        case .running:
            OrangeSpinnerGlyph(size: 15, lineWidth: 1.8)
        case .done:
            BoardCompletedCheckGlyph(size: 15)
        case .gate:
            Circle()
                .stroke(Theme.amber, lineWidth: 1.8)
                .frame(width: 15, height: 15)
        case .failed:
            Image(systemName: "xmark.circle.fill")
                .font(.system(size: 15))
                .foregroundStyle(Theme.red)
        }
    }

    @ViewBuilder
    private func itemSubtitle(_ item: SubagentsModel.Item) -> some View {
        let showTask =
            !item.task.isEmpty
            && item.task.compare(item.name, options: .caseInsensitive) != .orderedSame
        switch item.state {
        case .running:
            if let activity = item.activity {
                if showTask {
                    Text("\(item.task) · \(Text(shortActivityLabel(activity)))")
                } else {
                    Text(shortActivityLabel(activity))
                }
            } else if showTask {
                Text("\(item.task) · \(Text("Working"))")
            } else {
                Text("Working")
            }
        case .done:
            if showTask {
                Text("\(item.task) · \(Text("Finished"))")
            } else {
                Text("Finished")
            }
        case .gate:
            if showTask {
                Text("\(item.task) · \(Text("Needs review"))")
            } else {
                Text("Needs review")
            }
        case .failed:
            if showTask {
                Text("\(item.task) · \(Text("Error"))")
            } else {
                Text("Error")
            }
        }
    }

    private func formatElapsed(_ ms: Int) -> String {
        let secs = max(0, ms) / 1000
        if secs < 60 { return "\(secs)s" }
        let mins = secs / 60
        if mins < 60 { return String(format: "%dm %02ds", mins, secs % 60) }
        return String(format: "%dh %02dm", mins / 60, mins % 60)
    }
}

private func subagentsPillTitle(_ model: SubagentsModel) -> Text {
    let count = model.pillCount
    if count == 1 {
        return Text("1 subagent")
    }
    return Text("\(count) subagents")
}

private func subagentsPopoverTitle(_ model: SubagentsModel) -> Text {
    if model.activeCount > 0 {
        if model.activeCount == 1 {
            return Text("1 active subagent")
        }
        return Text("\(model.activeCount) active subagents")
    }
    if model.items.count == 1 {
        return Text("1 subagent")
    }
    return Text("\(model.items.count) subagents")
}
