import SwiftUI

extension UIColor {
    nonisolated convenience init(hex: UInt32, alpha: Double = 1) {
        self.init(
            red: Double(hex >> 16 & 0xff) / 255, green: Double(hex >> 8 & 0xff) / 255,
            blue: Double(hex & 0xff) / 255, alpha: alpha)
    }
}

extension Color {
    nonisolated init(hex: UInt32) { self.init(UIColor(hex: hex)) }
}
