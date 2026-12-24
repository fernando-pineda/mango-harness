import HarnessPresentation
import SwiftUI

/// BoardUI `field_box` styling ported from `apps/desktop/src/ui/field.rs`.
struct BoardFieldBox: ViewModifier {
    var radius: CGFloat = 10
    var isFocused: Bool = false
    var isError: Bool = false
    @Environment(\.isEnabled) private var isEnabled

    func body(content: Content) -> some View {
        let fill: Color =
            if !isEnabled {
                Board.inputDisabledBackground
            } else if isError {
                Board.backgroundTertiaryError
            } else {
                Board.backgroundTertiaryDefault
            }
        let border: Color =
            if isError {
                Board.textErrorPrimary
            } else if isFocused {
                Board.borderButtonActive
            } else {
                .clear
            }
        content
            .background(fill, in: .rect(cornerRadius: radius))
            .overlay {
                RoundedRectangle(cornerRadius: radius)
                    .strokeBorder(border, lineWidth: 2)
            }
            .animation(Board.Anim.color, value: isFocused)
    }
}

/// BoardUI `field_label` ported from `apps/desktop/src/ui/field.rs`.
struct BoardFieldLabel: View {
    let text: LocalizedStringKey

    var body: some View {
        Text(text)
            .boardFont(.bodyMedium)
            .foregroundStyle(Board.textPrimary)
    }
}

/// BoardUI `search_field` ported from `apps/desktop/src/ui/field.rs`.
/// Capsule radius (`height / 2`), `backgroundTertiaryDefault`, 2pt focus border, and `BoardCloseButton(.xxs)` clear action.
struct BoardSearchField: View {
    let prompt: LocalizedStringKey
    @Binding var text: String
    var size: BoardFieldSize = .medium
    @FocusState private var focused: Bool

    var body: some View {
        let height = max(CGFloat(size.height), 36)
        let endPad = CGFloat(size.endPadding)
        HStack(spacing: 8) {
            HStack(spacing: 4) {
                Icon("search", 16)
                    .foregroundStyle(Board.foregroundIconTertiary)
                TextField(
                    prompt,
                    text: $text,
                    prompt: Text(prompt).foregroundStyle(
                        focused ? Board.textPrimary : Board.textTertiary)
                )
                .boardFont(.bodyRegular)
                .foregroundStyle(Board.textPrimary)
                .tint(Board.textPrimary)
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
                .submitLabel(.search)
                .focused($focused)
            }
            if !text.isEmpty {
                BoardCloseButton(
                    size: .xxs,
                    label: "Clear search",
                    fill: Board.backgroundTertiaryHover
                ) {
                    text = ""
                    focused = true
                }
                .padding(.trailing, 2)
            }
        }
        .padding(.leading, 10)
        .padding(.trailing, endPad)
        .frame(minHeight: height)
        .modifier(BoardFieldBox(radius: height / 2, isFocused: focused))
    }
}
