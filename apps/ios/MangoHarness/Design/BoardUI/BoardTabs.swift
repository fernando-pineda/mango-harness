import HarnessPresentation
import SwiftUI

/// BoardUI `tab_list` + `underline_tab` ported from `apps/desktop/src/ui/tabs.rs`.
/// Sliding 2pt `accent600` underline on a 1pt `separatorBorder` bottom track.
struct BoardTabList<Value: Hashable>: View {
    let options: [Value]
    let selection: Value
    var showsDivider: Bool = true
    let title: (Value) -> LocalizedStringKey
    let onSelect: (Value) -> Void

    @Namespace private var underline
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        HStack(spacing: 4) {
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
                    Text(title(option))
                        .boardFont(isSelected ? .bodyMedium : .bodyRegular)
                        .foregroundStyle(isSelected ? Board.accent600 : Board.textPrimary)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 8)
                        .frame(minHeight: 38)
                        .overlay(alignment: .bottom) {
                            if isSelected {
                                Rectangle()
                                    .fill(Board.accent600)
                                    .frame(height: 2)
                                    .matchedGeometryEffect(id: "tab-underline", in: underline)
                            }
                        }
                        .contentShape(.rect.inset(by: -3))
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(isSelected ? .isSelected : [])
            }
            Spacer(minLength: 0)
        }
        .overlay(alignment: .bottom) {
            if showsDivider {
                BoardHairline()
            }
        }
        .accessibilityElement(children: .contain)
    }
}
