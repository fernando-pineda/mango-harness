import HarnessPresentation
import SwiftUI

struct AgentProgressPill: View {
    let model: AgentProgressModel
    let isOpen: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 6) {
                if model.isDone {
                    Icon("check", 12).foregroundStyle(Theme.green)
                } else {
                    ZStack {
                        Circle().stroke(Theme.lineStrong, lineWidth: 2)
                        Circle()
                            .trim(from: 0, to: model.fraction)
                            .stroke(Theme.blue, style: StrokeStyle(lineWidth: 2, lineCap: .round))
                            .rotationEffect(.degrees(-90))
                    }
                    .frame(width: 13, height: 13)
                    .accessibilityHidden(true)
                }
                progressTitle(model)
                    .type(12.5, .medium)
                    .foregroundStyle(isOpen ? Theme.text : Theme.text2)
                    .lineLimit(1)
            }
            .padding(.horizontal, 10)
            .frame(minHeight: 28)
            .background(isOpen ? Theme.selected : Theme.hover, in: .capsule)
            .overlay {
                Capsule().strokeBorder(isOpen ? Theme.lineStrong : Theme.line)
            }
            .contentShape(.capsule.inset(by: -4))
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
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                progressTitle(model)
                    .type(15, .bold)
                    .foregroundStyle(Theme.text)
                Spacer(minLength: 0)
                IconButton(icon: "close", label: "Minimize progress", size: 16, width: 32) {
                    onClose()
                }
            }
            .padding(.trailing, -6)

            GeometryReader { geo in
                ZStack(alignment: .leading) {
                    Capsule().fill(Theme.line)
                    Capsule()
                        .fill(model.isDone ? Theme.green : Theme.blue)
                        .frame(width: geo.size.width * model.fraction)
                }
            }
            .frame(height: 4)

            ScrollView {
                VStack(alignment: .leading, spacing: 9) {
                    ForEach(model.steps) { step in
                        HStack(alignment: .top, spacing: 9) {
                            stepBadge(step.state)
                                .padding(.top, 2)
                            Text(verbatim: step.label)
                                .type(14, step.state == .active ? .semibold : .regular)
                                .foregroundStyle(
                                    step.state == .pending ? Theme.text3 : Theme.text
                                )
                                .strikethrough(step.state == .done, color: Theme.muted)
                                .frame(maxWidth: .infinity, alignment: .leading)
                        }
                    }
                }
            }
            .scrollBounceBehavior(.basedOnSize)
            .frame(maxHeight: 220)
            .fixedSize(horizontal: false, vertical: true)
        }
        .padding(.horizontal, 14)
        .padding(.top, 8)
        .padding(.bottom, 12)
        .floating(radius: 18)
        .transition(.opacity)
    }

    @ViewBuilder
    private func stepBadge(_ state: AgentProgressModel.StepState) -> some View {
        switch state {
        case .done:
            ZStack {
                Circle().fill(Theme.green)
                Icon("check", 8).foregroundStyle(.white)
            }
            .frame(width: 15, height: 15)
        case .active:
            ZStack {
                Circle().fill(Theme.blue.opacity(0.2))
                Circle().fill(Theme.blue).frame(width: 7, height: 7)
            }
            .frame(width: 15, height: 15)
        case .pending:
            Circle()
                .strokeBorder(Theme.lineStrong, lineWidth: 1.4)
                .frame(width: 15, height: 15)
        }
    }
}

private func progressTitle(_ model: AgentProgressModel) -> Text {
    if model.isDone {
        return Text("All steps completed")
    }
    return Text("\(model.remaining) steps left")
}
