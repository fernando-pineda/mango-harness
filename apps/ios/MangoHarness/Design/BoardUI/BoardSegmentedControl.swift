import HarnessPresentation
import SwiftUI

/// BoardUI `segmented_control` ported from `apps/desktop/src/ui/segmented.rs`.
/// 10pt radius container (`segmentedControlBackground`), 4pt padding, 2pt gap, sliding 6pt thumb
/// (`segmentedControlSelectedBackground` + `shadow2xs`).
struct BoardSegmentedControl<Value: Hashable>: View {
    let label: LocalizedStringKey
    let options: [Value]
    let selection: Value
    var fullWidth: Bool = false
    var icon: ((Value) -> String?)? = nil
    let title: (Value) -> Text
    let onSelect: (Value) -> Void

    @Namespace private var namespace
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        HStack(spacing: 2) {
            ForEach(options, id: \.self) { option in
                let isSelected = option == selection
                Button {
                    if reduceMotion {
                        onSelect(option)
                    } else {
                        withAnimation(Board.Anim.slide) {
                            onSelect(option)
                        }
                    }
                } label: {
                    HStack(spacing: 6) {
                        if let iconName = icon?(option) {
                            Icon(iconName, 16)
                                .foregroundStyle(
                                    isSelected ? Board.textPrimary : Board.textSecondary)
                        }
                        title(option)
                            .boardFont(isSelected ? .bodyMedium : .bodyRegular)
                            .foregroundStyle(isSelected ? Board.textPrimary : Board.textSecondary)
                            .lineLimit(1)
                    }
                    .padding(.horizontal, 10)
                    .padding(.vertical, 5)
                    .frame(maxWidth: fullWidth ? .infinity : nil, minHeight: 30)
                    .background {
                        if isSelected {
                            RoundedRectangle(cornerRadius: 6)
                                .fill(Board.segmentedControlSelectedBackground)
                                .boardShadow(.twoXs)
                                .matchedGeometryEffect(id: "thumb", in: namespace)
                        }
                    }
                    .contentShape(.rect.inset(by: -6))
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(isSelected ? .isSelected : [])
            }
        }
        .padding(4)
        .frame(maxWidth: fullWidth ? .infinity : nil)
        .background(Board.segmentedControlBackground, in: .rect(cornerRadius: 10))
        .accessibilityElement(children: .contain)
        .accessibilityLabel(label)
    }
}
