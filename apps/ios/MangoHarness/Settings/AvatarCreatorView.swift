import HarnessProtocol
import SwiftUI

struct AvatarCreatorView: View {
    @Environment(\.frozenNow) private var frozenNow
    @Binding var avatar: Settings.Avatar

    var body: some View {
        VStack(spacing: 22) {
            BotAvatar(
                avatar: avatar,
                size: 118,
                isAnimated: frozenNow == nil,
                isSleeping: false
            )
            BotShapeGrid(avatar: $avatar)
            BotColorSwatchGrid(avatar: $avatar)
        }
        .frame(maxWidth: .infinity)
    }
}

struct BotShapeGrid: View {
    @Binding var avatar: Settings.Avatar

    private static let rows: [[FoldShape]] = [
        [.slender, .pocket, .petal, .flower, .star],
        [.heart, .cloud, .diamond, .escudo],
    ]

    var body: some View {
        let current = FoldShape.parse(avatar.shape)
        VStack(spacing: 10) {
            ForEach(Self.rows.indices, id: \.self) { rowIdx in
                HStack(spacing: 10) {
                    ForEach(Self.rows[rowIdx]) { shape in
                        let isOn = current == shape
                        Button {
                            avatar.shape = shape.rawValue
                        } label: {
                            ChiefSilhouette(shape: shape.rawValue, color: avatar.color, size: 34)
                                .frame(width: 48, height: 48)
                                .background(
                                    isOn ? Board.backgroundPrimaryDefault : .clear,
                                    in: .rect(cornerRadius: 14)
                                )
                                .overlay {
                                    if isOn {
                                        RoundedRectangle(cornerRadius: 14)
                                            .strokeBorder(Board.borderButtonDefault, lineWidth: 1)
                                    }
                                }
                                .modifier(SelectedShapeShadow(isSelected: isOn))
                                .contentShape(.rect)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Shape: \(Text(shape.label))")
                        .accessibilityAddTraits(isOn ? .isSelected : [])
                    }
                }
            }
        }
        .frame(maxWidth: .infinity)
    }
}

private struct SelectedShapeShadow: ViewModifier {
    let isSelected: Bool

    func body(content: Content) -> some View {
        if isSelected {
            content.boardShadow(.xs)
        } else {
            content
        }
    }
}

struct BotColorSwatchGrid: View {
    @Binding var avatar: Settings.Avatar

    var body: some View {
        let resolvedHex = ChiefArt.resolveHex(avatar.color)
        let isCustom = !ChiefArt.isPresetHex(resolvedHex)
        let all = ChiefArt.swatches
        let topRow = Array(all.prefix(6))
        let bottomRow = Array(all.dropFirst(6))

        VStack(spacing: 12) {
            HStack(spacing: 14) {
                ForEach(topRow) { swatch in
                    swatchButton(swatch, isSelected: resolvedHex == swatch.hex)
                }
            }
            HStack(spacing: 14) {
                ForEach(bottomRow) { swatch in
                    swatchButton(swatch, isSelected: resolvedHex == swatch.hex)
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
                        Circle()
                            .inset(by: -3)
                            .stroke(Theme.text, lineWidth: 2)
                            .allowsHitTesting(false)
                    }
                }
                .accessibilityLabel("Custom color")
            }
        }
        .frame(maxWidth: .infinity)
    }

    private func swatchButton(_ swatch: ChiefArt.Swatch, isSelected: Bool) -> some View {
        Button {
            avatar.color = swatch.hex
        } label: {
            Circle()
                .fill(ChiefArt.color(fromHex: swatch.hex))
                .frame(width: 28, height: 28)
                .overlay {
                    Circle()
                        .strokeBorder(Color.black.opacity(0.08), lineWidth: 0.75)
                }
                .overlay {
                    if isSelected {
                        Circle()
                            .inset(by: -3.5)
                            .stroke(Theme.text, lineWidth: 2)
                    }
                }
                .contentShape(.circle.inset(by: -7))
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Color: \(Text(swatch.label))")
        .accessibilityAddTraits(isSelected ? .isSelected : [])
    }
}

struct BotExpressionStrip: View {
    @Binding var avatar: Settings.Avatar

    var body: some View {
        let currentEyes = FoldEyes.parse(avatar.expression)
        let hex = ChiefArt.resolveHex(avatar.color)
        let fill = ChiefArt.color(fromHex: hex)
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 10) {
                ForEach(FoldEyes.allCases) { expression in
                    let isOn = currentEyes == expression
                    Button {
                        avatar.expression = expression.rawValue
                    } label: {
                        ExpressionChipFace(expression: expression, color: hex, size: 30)
                            .frame(width: 36, height: 36)
                            .background(fill, in: .circle)
                            .overlay {
                                if isOn {
                                    Circle().inset(by: -3).stroke(Theme.text, lineWidth: 2)
                                }
                            }
                            .padding(4)
                            .contentShape(.circle)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Expression: \(Text(expression.label))")
                    .accessibilityAddTraits(isOn ? .isSelected : [])
                }
            }
            .padding(.horizontal, 2)
        }
    }
}
