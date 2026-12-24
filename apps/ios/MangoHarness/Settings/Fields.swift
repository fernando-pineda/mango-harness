import HarnessPresentation
import SwiftUI

struct FieldLabel: View {
    let text: LocalizedStringKey

    var body: some View {
        BoardFieldLabel(text: text)
    }
}

struct Help: View {
    let text: LocalizedStringKey

    var body: some View {
        Text(text)
            .boardFont(.body2Regular)
            .foregroundStyle(Board.textSecondary)
    }
}

struct FieldBox: ViewModifier {
    var radius: CGFloat = 10
    var isFocused: Bool = false

    func body(content: Content) -> some View {
        content.modifier(BoardFieldBox(radius: radius, isFocused: isFocused))
    }
}

struct LineField: View {
    let label: LocalizedStringKey
    @Binding var text: String
    var isCode = false
    var isSecret = false
    @FocusState private var isFocused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            FieldLabel(text: label).accessibilityHidden(true)
            CodeAware(isCode: isCode, size: 13) {
                if isSecret {
                    SecureField(label, text: $text, prompt: Text(verbatim: ""))
                        .textContentType(.oneTimeCode)
                        .focused($isFocused)
                } else {
                    TextField(label, text: $text, prompt: Text(verbatim: ""))
                        .focused($isFocused)
                }
            }
            .accessibilityLabel(label)
            .foregroundStyle(Board.textPrimary)
            .tint(Board.textPrimary)
            .autocorrectionDisabled(isCode)
            .textInputAutocapitalization(isCode ? .never : .sentences)
            .padding(.horizontal, 12)
            .frame(minHeight: 40)
            .modifier(BoardFieldBox(radius: 10, isFocused: isFocused))
        }
    }
}

struct AreaField: View {
    let label: LocalizedStringKey
    @Binding var text: String
    var isCode = false
    @FocusState private var isFocused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            FieldLabel(text: label).accessibilityHidden(true)
            CodeAware(isCode: isCode, size: 13, proseSize: 14) {
                TextField(label, text: $text, prompt: Text(verbatim: ""), axis: .vertical)
                    .focused($isFocused)
            }
            .accessibilityLabel(label)
            .lineSpacing(4)
            .foregroundStyle(Board.textPrimary)
            .tint(Board.textPrimary)
            .autocorrectionDisabled(isCode)
            .padding(.vertical, 10)
            .padding(.horizontal, 12)
            .modifier(BoardFieldBox(radius: 10, isFocused: isFocused))
        }
    }
}

private struct CodeAware<Content: View>: View {
    let isCode: Bool
    let size: CGFloat
    var proseSize: CGFloat = 14
    @ViewBuilder let content: Content

    var body: some View {
        if isCode { content.mono(size) } else { content.type(proseSize) }
    }
}

struct ChoiceField<Leading: View>: View {
    let label: LocalizedStringKey
    let options: [String]
    @Binding var selection: String
    var displayName: (String) -> String = { $0 }
    @ViewBuilder let leading: (String) -> Leading

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            FieldLabel(text: label).accessibilityHidden(true)
            Menu {
                Picker(label, selection: $selection) {
                    ForEach(options, id: \.self) { option in
                        Text(verbatim: displayName(option)).tag(option)
                    }
                }
            } label: {
                BoardSelectTrigger(
                    text: selection.isEmpty
                        ? Text("Choose")
                        : Text(verbatim: displayName(selection)),
                    minHeight: 40
                ) {
                    if !selection.isEmpty {
                        leading(selection)
                    }
                }
            }
            .accessibilityLabel(label)
            .accessibilityValue(selection.isEmpty ? "" : displayName(selection))
        }
    }
}

extension ChoiceField where Leading == EmptyView {
    init(
        label: LocalizedStringKey,
        options: [String],
        selection: Binding<String>,
        displayName: @escaping (String) -> String = { $0 }
    ) {
        self.init(
            label: label,
            options: options,
            selection: selection,
            displayName: displayName,
            leading: { _ in EmptyView() }
        )
    }
}

struct ToggleRow: View {
    let title: LocalizedStringKey
    @Binding var isOn: Bool
    var locked: Bool = false

    var body: some View {
        Toggle(isOn: $isOn) {
            Text(title)
                .boardFont(.headlineMedium)
                .foregroundStyle(Board.textPrimary)
        }
        .toggleStyle(BoardSwitchToggleStyle(locked: locked))
        .disabled(locked)
    }
}
