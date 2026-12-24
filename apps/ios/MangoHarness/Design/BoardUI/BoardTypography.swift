import HarnessPresentation
import SwiftUI

extension Font.Geist {
    init(_ weight: BoardTypeWeight) {
        switch weight {
        case .regular: self = .regular
        case .medium: self = .medium
        case .semibold: self = .semibold
        }
    }
}

extension Font.GeistMono {
    init(_ weight: BoardTypeWeight) {
        switch weight {
        case .regular, .medium: self = .regular
        case .semibold: self = .semibold
        }
    }
}

/// Applies a BoardUI type scale style (`apps/desktop/src/ui/text.rs`) using Geist / Geist Mono.
private struct BoardTypeModifier: ViewModifier {
    let style: BoardTypeStyle
    let isMono: Bool

    func body(content: Content) -> some View {
        let extraLeading = max(0, CGFloat(style.lineHeight - style.size) * 0.5)
        content
            .font(
                isMono
                    ? .mono(CGFloat(style.size), Font.GeistMono(style.weight))
                    : .geist(CGFloat(style.size), Font.Geist(style.weight))
            )
            .tracking(CGFloat(style.tracking))
            .lineSpacing(extraLeading)
    }
}

extension View {
    func boardFont(_ style: BoardTypeStyle, mono: Bool = false) -> some View {
        modifier(BoardTypeModifier(style: style, isMono: mono))
    }
}
