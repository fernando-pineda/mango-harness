import HarnessProtocol
import SwiftUI

struct AvatarCreatorView: View {
    @Binding var avatar: Settings.Avatar

    var body: some View {
        VStack(spacing: 6) {
            ExpressionOrbit(avatar: $avatar)
            ShapeStrip(avatar: $avatar)
            ColorSwatchRow(avatar: $avatar).padding(.top, 4)
        }
        .frame(maxWidth: .infinity)
    }
}

private struct ExpressionOrbit: View {
    @Environment(\.frozenNow) private var frozenNow
    @Binding var avatar: Settings.Avatar

    var body: some View {
        let currentEyes = FoldEyes.parse(avatar.expression)
        let hex = ChiefArt.resolveHex(avatar.color)
        let fill = ChiefArt.color(fromHex: hex)
        let all = FoldEyes.allCases
        ZStack {
            ChiefAvatar(avatar: avatar, size: 148, isAnimated: frozenNow == nil)
            ForEach(all.indices, id: \.self) { index in
                let expression = all[index]
                let isOn = currentEyes == expression
                let angle = Angle.degrees(-90 + Double(index) * 360.0 / Double(all.count))
                Button {
                    avatar.expression = expression.rawValue
                } label: {
                    ExpressionChipFace(expression: expression, color: hex, size: 32)
                        .frame(width: 36, height: 36)
                        .background(fill, in: .circle)
                        .overlay {
                            if isOn {
                                Circle().inset(by: -3).stroke(Theme.text, lineWidth: 2)
                            }
                        }
                        .contentShape(.circle.inset(by: -5))
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Expression: \(Text(expression.label))")
                .accessibilityAddTraits(isOn ? .isSelected : [])
                .offset(x: 132 * cos(angle.radians), y: 132 * sin(angle.radians))
            }
        }
        .frame(width: 312, height: 312)
    }
}

private struct ShapeStrip: View {
    @Binding var avatar: Settings.Avatar

    var body: some View {
        let current = FoldShape.parse(avatar.shape)
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 6) {
                ForEach(FoldShape.allCases) { shape in
                    let isOn = current == shape
                    Button {
                        avatar.shape = shape.rawValue
                    } label: {
                        ChiefSilhouette(shape: shape.rawValue, color: avatar.color, size: 44)
                            .frame(width: 54, height: 54)
                            .background(
                                isOn ? Theme.selected : .clear,
                                in: .rect(cornerRadius: 14)
                            )
                            .overlay {
                                if isOn {
                                    RoundedRectangle(cornerRadius: 14)
                                        .strokeBorder(Theme.lineStrong)
                                }
                            }
                            .contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Shape: \(Text(shape.label))")
                    .accessibilityAddTraits(isOn ? .isSelected : [])
                }
            }
            .padding(.horizontal, 4)
        }
        .frame(height: 60)
    }
}

private struct ColorSwatchRow: View {
    @Binding var avatar: Settings.Avatar

    var body: some View {
        let resolvedHex = ChiefArt.resolveHex(avatar.color)
        let isCustom = !ChiefArt.isPresetHex(resolvedHex)
        HStack(spacing: 6) {
            ForEach(ChiefArt.swatches) { swatch in
                let isOn = resolvedHex == swatch.hex
                Button {
                    avatar.color = swatch.hex
                } label: {
                    Circle()
                        .fill(ChiefArt.color(fromHex: swatch.hex))
                        .frame(width: 25, height: 25)
                        .overlay {
                            if isOn {
                                Circle().inset(by: -3).stroke(Theme.text, lineWidth: 2)
                            }
                        }
                        .contentShape(.rect.inset(by: -8))
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Color: \(Text(swatch.label))")
                .accessibilityAddTraits(isOn ? .isSelected : [])
            }
            ColorPicker(
                selection: Binding(
                    get: { ChiefArt.color(fromHex: resolvedHex) },
                    set: { avatar.color = ChiefArt.hex(from: $0) }
                ),
                supportsOpacity: false
            ) {
                EmptyView()
            }
            .labelsHidden()
            .frame(width: 28, height: 28)
            .overlay {
                if isCustom {
                    Circle().inset(by: -2).stroke(Theme.text, lineWidth: 2)
                        .allowsHitTesting(false)
                }
            }
            .accessibilityLabel("Custom color")
        }
        .padding(.horizontal, 10)
        .frame(height: 46)
        .overlay { Capsule().strokeBorder(Theme.lineStrong) }
    }
}
