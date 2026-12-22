import HarnessProtocol
import HarnessSync
import SwiftUI

struct ChiefPage: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @State private var draft: Settings.Chief?

    var body: some View {
        let saved = client.workspace.settings.chief
        let chief = Binding {
            draft ?? saved
        } set: {
            draft = $0
        }
        let providers = client.workspace.providers.providers
        SettingsScaffold(title: Text("Main agent")) {
            Button("Save") {
                Task {
                    let command = Command.settings(.setChief(chief.wrappedValue))
                    if await app.attempt(command, done: "Changes saved") { draft = nil }
                }
            }
            .buttonStyle(SaveButtonStyle())
        } content: {
            VStack(spacing: 0) {
                ExpressionWheel(avatar: chief.avatar)
                ShapeRow(avatar: chief.avatar).padding(.top, 2)
                PaintRow(avatar: chief.avatar).padding(.top, 4)
            }
            .frame(maxWidth: .infinity)
            .padding(.top, 12)
            VStack(alignment: .leading, spacing: 16) {
                HStack(alignment: .top, spacing: 12) {
                    LineField(label: "Name", text: chief.name)
                    ChoiceField(
                        label: "Default provider", options: providers.map(\.id),
                        selection: chief.provider)
                }
                VStack(alignment: .leading, spacing: 7) {
                    AreaField(label: "Global instructions", text: chief.instructions)
                    Help(
                        text: "Plain text · applies to every conversation and agent.")
                }
                Hairline().padding(.vertical, 4)
                VStack(alignment: .leading, spacing: 14) {
                    VStack(alignment: .leading, spacing: 7) {
                        ToggleRow(title: "Self-learning", isOn: chief.selfLearning.enabled)
                        Help(
                            text:
                                "Reviews mistakes after each task and improves memories and wiki in the background."
                        )
                    }
                    HStack(alignment: .top, spacing: 12) {
                        ChoiceField(
                            label: "Provider", options: providers.map(\.id),
                            selection: Binding {
                                chief.wrappedValue.selfLearning.provider
                            } set: { id in
                                chief.wrappedValue.selfLearning.provider = id
                                chief.wrappedValue.selfLearning.model =
                                    providers.first { $0.id == id }?.models.first ?? ""
                            })
                        ChoiceField(
                            label: "Model",
                            options: providers.first {
                                $0.id == chief.wrappedValue.selfLearning.provider
                            }?.models ?? [],
                            selection: chief.selfLearning.model)
                    }
                }
            }
            .padding(.top, 22)
        }
    }
}

private struct ExpressionWheel: View {
    @Binding var avatar: Settings.Avatar

    var body: some View {
        let paint = ChiefArt.paint(avatar.color)
        ZStack {
            ChiefAvatar(avatar: avatar, size: 152)
            ForEach(ChiefArt.expressions.indices, id: \.self) { index in
                let expression = ChiefArt.expressions[index]
                let isOn = ChiefArt.expression(avatar.expression) == expression.id
                let angle = Angle.degrees(-90 + Double(index) * 360 / 15)
                Button {
                    avatar.expression = expression.id
                } label: {
                    Image(decorative: "chief-face-\(expression.id)")
                        .resizable()
                        .foregroundStyle(ChiefArt.ink)
                        .frame(width: 37, height: 37)
                        .frame(width: 40, height: 40)
                        .background { PaintFill(paint: paint).clipShape(.circle) }
                        .overlay {
                            if isOn {
                                Circle().inset(by: -3).stroke(Theme.text3, lineWidth: 2)
                            }
                        }
                        .contentShape(.circle.inset(by: -6))
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Expression: \(Text(expression.label))")
                .accessibilityAddTraits(isOn ? .isSelected : [])
                .offset(x: 130 * cos(angle.radians), y: 130 * sin(angle.radians))
            }
        }
        .frame(width: 308, height: 308)
    }
}

private struct PaintFill: View {
    let paint: ChiefArt.Paint

    var body: some View {
        if paint.isRainbow { ChiefArt.wheel } else { Color(hex: paint.base) }
    }
}

private struct ShapeRow: View {
    @Binding var avatar: Settings.Avatar

    var body: some View {
        HStack(alignment: .top, spacing: 5) {
            ForEach(ChiefArt.shapes.indices, id: \.self) { index in
                let shape = ChiefArt.shapes[index]
                let isOn = ChiefArt.shape(avatar.shape) == shape.id
                Button {
                    avatar.shape = shape.id
                } label: {
                    ChiefSilhouette(shape: shape.id, color: avatar.color, size: 50)
                        .frame(width: 60, height: 60)
                        .overlay {
                            if isOn {
                                RoundedRectangle(cornerRadius: 16).strokeBorder(Theme.lineStrong)
                            }
                        }
                        .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Shape: \(Text(shape.label))")
                .accessibilityAddTraits(isOn ? .isSelected : [])
                .padding(.top, [0, 10, 20, 10, 0][index])
            }
        }
        .frame(height: 84, alignment: .top)
    }
}

private struct PaintRow: View {
    @Binding var avatar: Settings.Avatar

    var body: some View {
        HStack(spacing: 6) {
            ForEach(ChiefArt.paints) { paint in
                let isOn = ChiefArt.paint(avatar.color).id == paint.id
                Button {
                    avatar.color = paint.id
                } label: {
                    PaintFill(paint: paint)
                        .clipShape(.circle)
                        .frame(width: 27, height: 27)
                        .overlay {
                            if isOn {
                                Circle().inset(by: -3)
                                    .stroke(Color(hex: paint.ring ?? paint.edge), lineWidth: 2)
                            }
                        }
                        .contentShape(.rect.inset(by: -9))
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Color: \(Text(paint.label))")
                .accessibilityAddTraits(isOn ? .isSelected : [])
            }
        }
        .padding(.horizontal, 10)
        .frame(height: 46)
        .overlay { Capsule().strokeBorder(Theme.lineStrong) }
    }
}
