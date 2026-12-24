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
