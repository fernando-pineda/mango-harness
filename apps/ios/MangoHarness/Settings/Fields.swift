import SwiftUI

struct FieldLabel: View {
    let text: LocalizedStringKey

    var body: some View {
        Text(text).type(14, .semibold).foregroundStyle(Theme.text2)
    }
}

struct Help: View {
    let text: LocalizedStringKey

    var body: some View {
        Text(text).type(13.5).lineSpacing(2).foregroundStyle(Theme.muted)
    }
}

struct FieldBox: ViewModifier {
    let radius: CGFloat

    func body(content: Content) -> some View {
        content
            .background(Theme.composer, in: .rect(cornerRadius: radius))
            .overlay { RoundedRectangle(cornerRadius: radius).strokeBorder(Theme.line) }
    }
}

struct LineField: View {
    let label: LocalizedStringKey
    @Binding var text: String
    var isCode = false
    var isSecret = false

    var body: some View {
        VStack(alignment: .leading, spacing: 7) {
            FieldLabel(text: label).accessibilityHidden(true)
            CodeAware(isCode: isCode, size: 14) {
                if isSecret {
                    SecureField(label, text: $text, prompt: Text(verbatim: ""))
                        .textContentType(.oneTimeCode)
                } else {
                    TextField(label, text: $text, prompt: Text(verbatim: ""))
                }
            }
            .accessibilityLabel(label)
            .foregroundStyle(Theme.text)
            .autocorrectionDisabled(isCode)
            .textInputAutocapitalization(isCode ? .never : .sentences)
            .padding(.horizontal, 13)
            .frame(minHeight: 46)
            .modifier(FieldBox(radius: 12))
        }
    }
}

struct AreaField: View {
    let label: LocalizedStringKey
    @Binding var text: String
    var isCode = false

    var body: some View {
        VStack(alignment: .leading, spacing: 7) {
            FieldLabel(text: label).accessibilityHidden(true)
            CodeAware(isCode: isCode, size: 13, proseSize: 15) {
                TextField(label, text: $text, prompt: Text(verbatim: ""), axis: .vertical)
            }
            .accessibilityLabel(label)
            .lineSpacing(5)
            .foregroundStyle(Theme.text)
            .autocorrectionDisabled(isCode)
            .padding(.vertical, 13)
            .padding(.horizontal, 14)
            .modifier(FieldBox(radius: 14))
        }
    }
}

private struct CodeAware<Content: View>: View {
    let isCode: Bool
    let size: CGFloat
    var proseSize: CGFloat = 16
    @ViewBuilder let content: Content

    var body: some View {
        if isCode { content.mono(size) } else { content.type(proseSize) }
    }
}

struct ChoiceField: View {
    let label: LocalizedStringKey
    let options: [String]
    @Binding var selection: String

    var body: some View {
        VStack(alignment: .leading, spacing: 7) {
            FieldLabel(text: label).accessibilityHidden(true)
            Menu {
                Picker(label, selection: $selection) {
                    ForEach(options, id: \.self) { Text($0) }
                }
            } label: {
                HStack(spacing: 8) {
                    (selection.isEmpty ? Text("Choose") : Text(selection)).type(16)
                        .foregroundStyle(Theme.text)
                        .lineLimit(1)
                    Spacer(minLength: 0)
                    Icon("chevron-down", 12).foregroundStyle(Theme.muted)
                }
                .padding(.horizontal, 13)
                .frame(minHeight: 46)
                .modifier(FieldBox(radius: 12))
                .contentShape(.rect)
            }
            .accessibilityLabel(label)
            .accessibilityValue(selection)
        }
    }
}

struct ToggleRow: View {
    let title: LocalizedStringKey
    @Binding var isOn: Bool

    var body: some View {
        Toggle(isOn: $isOn) { Text(title).type(16.5, .bold).foregroundStyle(Theme.text) }
            .tint(Theme.greenButton)
    }
}
