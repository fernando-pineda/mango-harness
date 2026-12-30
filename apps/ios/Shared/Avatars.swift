import HarnessProtocol
import SwiftUI
import UIKit

nonisolated enum FoldShape: String, CaseIterable, Identifiable {
    case slender, pocket, petal, flower, star, heart, cloud, diamond, escudo

    var id: String { rawValue }

    var label: LocalizedStringKey {
        switch self {
        case .slender: "Slender"
        case .pocket: "Pocket"
        case .petal: "Petal"
        case .flower: "Flower"
        case .star: "Star"
        case .heart: "Heart"
        case .cloud: "Cloud"
        case .diamond: "Diamond"
        case .escudo: "Shield"
        }
    }

    static func match(_ raw: String) -> Self? {
        let lower = raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        switch lower {
        case "slender", "bean": return .slender
        case "pocket", "squircle": return .pocket
        case "petal", "pebble": return .petal
        case "flower": return .flower
        case "star": return .star
        case "heart": return .heart
        case "cloud": return .cloud
        case "diamond", "diamante": return .diamond
        case "escudo", "shield": return .escudo
        default: return nil
        }
    }

    static func parse(_ raw: String) -> Self {
        match(raw) ?? .slender
    }
}

nonisolated enum FoldEyes: String, CaseIterable, Identifiable {
    case neutral, happy, angry, thinking, shook, curious, wink, sleepy
    case sad, worried, skeptical, focused, excited, calm, shy, confused

    var id: String { rawValue }

    var label: LocalizedStringKey {
        switch self {
        case .neutral: "Neutral"
        case .happy: "Happy"
        case .angry: "Angry"
        case .thinking: "Thinking"
        case .shook: "Surprised"
        case .curious: "Curious"
        case .wink: "Wink"
        case .sleepy: "Sleepy"
        case .sad: "Sad"
        case .worried: "Worried"
        case .skeptical: "Skeptical"
        case .focused: "Focused"
        case .excited: "Excited"
        case .calm: "Calm"
        case .shy: "Shy"
        case .confused: "Confused"
        }
    }

    static func parse(_ raw: String) -> Self {
        switch raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
        case "neutral": .neutral
        case "happy", "feliz": .happy
        case "angry", "enojado": .angry
        case "thinking", "dudoso": .thinking
        case "shook", "sorprendido": .shook
        case "curious", "curioso": .curious
        case "wink", "guino": .wink
        case "sleepy": .sleepy
        case "sad", "triste": .sad
        case "worried", "preocupado": .worried
        case "skeptical", "esceptico", "sospecha": .skeptical
        case "focused", "serio": .focused
        case "excited": .excited
        case "calm", "calma": .calm
        case "shy", "inclinado": .shy
        case "confused", "confundido": .confused
        default: .neutral
        }
    }
}

enum ChiefArt {
    struct Swatch: Identifiable {
        let id: String
        let label: LocalizedStringKey
        let hex: String
    }

    nonisolated static let defaultHex = "#f8c48d"

    static let swatches: [Swatch] = [
        Swatch(id: "obsidian", label: "Obsidian", hex: "#18181b"),
        Swatch(id: "blue", label: "Periwinkle blue", hex: "#8fb3f5"),
        Swatch(id: "teal", label: "Mint", hex: "#a3e0df"),
        Swatch(id: "violet", label: "Lavender", hex: "#b494f0"),
        Swatch(id: "pink", label: "Pastel pink", hex: "#f094d0"),
        Swatch(id: "red", label: "Coral red", hex: "#f29191"),
        Swatch(id: "orange", label: "Peach", hex: "#f8c48d"),
        Swatch(id: "tangerine", label: "Tangerine", hex: "#f97316"),
        Swatch(id: "cyan", label: "Sky blue", hex: "#91dcf2"),
        Swatch(id: "lime", label: "Soft lime", hex: "#d4ed95"),
        Swatch(id: "green", label: "Sage green", hex: "#a2e2bc"),
    ]

    static let wheel = AngularGradient(
        colors: [0x8fb3f5, 0xb494f0, 0xf094d0, 0xf8c48d, 0xd4ed95, 0xa3e0df, 0x8fb3f5]
            .map { Color(hex: $0) }, center: .center, angle: .degrees(120))

    nonisolated static func isValidHex(_ raw: String) -> Bool {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard trimmed.count == 7, trimmed.first == "#" else { return false }
        return trimmed.dropFirst().allSatisfy(\.isHexDigit)
    }

    nonisolated static func resolveHex(_ raw: String) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if isValidHex(trimmed) { return trimmed.lowercased() }
        switch trimmed.lowercased() {
        case "azul", "blue": return "#8fb3f5"
        case "menta", "teal": return "#a3e0df"
        case "lavanda", "violet", "custom": return "#b494f0"
        case "rosa", "pink": return "#f094d0"
        case "coral", "red": return "#f29191"
        case "durazno", "orange", "": return "#f8c48d"
        case "celeste", "cyan": return "#91dcf2"
        case "lima", "lime": return "#d4ed95"
        case "salvia", "green": return "#a2e2bc"
        default: return defaultHex
        }
    }

    static func isPresetHex(_ raw: String) -> Bool {
        let hex = resolveHex(raw)
        return swatches.contains { $0.hex == hex }
    }

    nonisolated static func rgb(fromHex raw: String) -> (Double, Double, Double) {
        let hex = resolveHex(raw)
        let value = UInt32(hex.dropFirst(), radix: 16) ?? 0xf8c48d
        return (
            Double((value >> 16) & 0xFF) / 255.0,
            Double((value >> 8) & 0xFF) / 255.0,
            Double(value & 0xFF) / 255.0
        )
    }

    nonisolated static func color(fromHex raw: String) -> Color {
        let (r, g, b) = rgb(fromHex: raw)
        return Color(.sRGB, red: r, green: g, blue: b, opacity: 1)
    }

    static func hex(from color: Color) -> String {
        let ui = UIColor(color)
        var r: CGFloat = 0
        var g: CGFloat = 0
        var b: CGFloat = 0
        var a: CGFloat = 0
        guard ui.getRed(&r, green: &g, blue: &b, alpha: &a) else { return defaultHex }
        let ri = Int((min(max(r, 0), 1) * 255).rounded())
        let gi = Int((min(max(g, 0), 1) * 255).rounded())
        let bi = Int((min(max(b, 0), 1) * 255).rounded())
        return String(format: "#%02x%02x%02x", ri, gi, bi)
    }

    nonisolated static func hsl(fromHex raw: String) -> (Double, Double, Double) {
        let (r, g, b) = rgb(fromHex: raw)
        let hi = max(r, g, b)
        let lo = min(r, g, b)
        let delta = hi - lo
        let l = (hi + lo) * 0.5
        let h: Double
        if delta <= 1e-6 {
            h = 0
        } else if abs(hi - r) < 1e-6 {
            h = ((g - b) / delta).truncatingRemainder(dividingBy: 6) * 60
        } else if abs(hi - g) < 1e-6 {
            h = ((b - r) / delta + 2) * 60
        } else {
            h = ((r - g) / delta + 4) * 60
        }
        let s = delta <= 1e-6 ? 0 : delta / (1 - abs(2 * l - 1))
        let hue = h < 0 ? h + 360 : h
        return (hue, s * 100, l * 100)
    }

    nonisolated static func hslColor(_ h: Double, _ sPct: Double, _ lPct: Double, alpha: Double = 1) -> Color {
        let hue = ((h.truncatingRemainder(dividingBy: 360)) + 360).truncatingRemainder(
            dividingBy: 360)
        let s = min(max(sPct / 100, 0), 1)
        let l = min(max(lPct / 100, 0), 1)
        let c = (1 - abs(2 * l - 1)) * s
        let x = c * (1 - abs((hue / 60).truncatingRemainder(dividingBy: 2) - 1))
        let m = l - c * 0.5
        let (r1, g1, b1): (Double, Double, Double) =
            if hue < 60 { (c, x, 0) }
            else if hue < 120 { (x, c, 0) }
            else if hue < 180 { (0, c, x) }
            else if hue < 240 { (0, x, c) }
            else if hue < 300 { (x, 0, c) }
            else { (c, 0, x) }
        return Color(
            .sRGB, red: min(max(r1 + m, 0), 1), green: min(max(g1 + m, 0), 1),
            blue: min(max(b1 + m, 0), 1), opacity: alpha)
    }
}

nonisolated private struct FoldPose {
    var phase: Double = 0
    var blink: Double = 1
    var gazeX: Double = 0
    var gazeY: Double = 0
    var animated: Bool = false
    var sleeping: Bool = false

    static func sleeping() -> Self {
        FoldPose(phase: 0, blink: 0.22, gazeX: 0, gazeY: 0.16, animated: false, sleeping: true)
    }

    static func at(_ time: Double) -> Self {
        let tau = Double.pi * 2
        let phase = (time * tau / 8.0).truncatingRemainder(dividingBy: tau)
        let cycle = time.truncatingRemainder(dividingBy: 3.8)
        let blink: Double =
            if cycle < 0.16 {
                1.0 - pow(sin((cycle / 0.16) * Double.pi), 1.4) * 0.92
            } else {
                1.0
            }
        let gx = sin(time * 0.55) * 0.48 + cos(time * 0.23 + 1.1) * 0.22
        let gy = sin(time * 0.41 + 0.7) * 0.32 + cos(time * 0.19) * 0.14
        return FoldPose(
            phase: phase < 0 ? phase + tau : phase,
            blink: blink,
            gazeX: min(max(gx, -0.65), 0.65),
            gazeY: min(max(gy, -0.45), 0.45),
            animated: true,
            sleeping: false)
    }
}

nonisolated private struct FaceRig {
    var leftOpen: Double = 1.0
    var rightOpen: Double = 1.0
    var width: Double = 0.45
    var smile: Double = 0.0
    var leftAngle: Double = -0.08
    var rightAngle: Double = -0.08
    var brow: Double = 0.0
    var browAngle: Double = 0.0
    var browLift: Double = 0.0
    var browAsymmetry: Double = 0.0
    var lookX: Double = 0.0
    var lookY: Double = 0.0
    var headTilt: Double = 0.0
    var bounce: Double = 0.0
    var tremble: Double = 0.0
    var blink: Double = 1.0

    static func rig(for eyes: FoldEyes, strength: Double = 0.85) -> Self {
        let neutral = FaceRig()
        var target = neutral
        switch eyes {
        case .neutral: break
        case .happy:
            (target.leftOpen, target.rightOpen, target.width, target.smile, target.bounce) = (
                0.75, 0.75, 0.53, 1.0, 1.0
            )
        case .angry:
            (target.leftOpen, target.rightOpen, target.width) = (0.45, 0.45, 0.52)
            (target.leftAngle, target.rightAngle) = (0.35, -0.35)
            (target.brow, target.browAngle, target.browLift) = (1.0, 0.45, -2.0)
            (target.headTilt, target.lookY) = (-0.07, 2.0)
        case .thinking:
            (target.leftOpen, target.rightOpen) = (0.7, 0.42)
            (target.brow, target.browAngle, target.browLift, target.browAsymmetry) = (
                0.9, -0.1, 2.0, 6.0
            )
            (target.lookX, target.lookY, target.headTilt) = (8.0, -9.0, 0.15)
        case .shook:
            (target.leftOpen, target.rightOpen, target.width) = (1.55, 1.55, 0.57)
            (target.brow, target.browLift, target.browAngle, target.lookY, target.tremble) = (
                1.0, 11.0, -0.15, -2.0, 1.0
            )
        case .curious:
            (target.leftOpen, target.rightOpen) = (1.15, 0.68)
            (target.brow, target.browLift, target.browAsymmetry) = (0.8, 4.0, 8.0)
            (target.lookX, target.lookY, target.headTilt) = (4.0, -3.0, -0.13)
        case .wink:
            (target.leftOpen, target.rightOpen, target.width) = (1.0, 0.08, 0.45)
            (target.rightAngle, target.headTilt, target.bounce) = (-0.13, -0.1, 0.3)
        case .sleepy:
            (target.leftOpen, target.rightOpen, target.width) = (0.18, 0.18, 0.55)
            (target.leftAngle, target.rightAngle, target.lookY, target.headTilt) = (
                0.08, -0.08, 5.0, 0.12
            )
        case .sad:
            (target.leftOpen, target.rightOpen, target.width) = (0.48, 0.48, 0.48)
            (target.leftAngle, target.rightAngle) = (-0.28, 0.28)
            (target.brow, target.browAngle, target.browLift, target.lookY, target.headTilt) = (
                0.85, -0.65, -1.0, 7.0, 0.07
            )
        case .worried:
            (target.leftOpen, target.rightOpen, target.width) = (1.1, 1.1, 0.34)
            (target.brow, target.browAngle, target.browLift, target.lookY, target.tremble) = (
                1.0, -0.85, 5.0, -3.0, 0.18
            )
        case .skeptical:
            (target.leftOpen, target.rightOpen, target.width) = (0.16, 0.65, 0.6)
            (target.brow, target.browAngle, target.browAsymmetry, target.browLift) = (
                0.8, 0.06, -12.0, 1.0
            )
            (target.headTilt, target.lookX) = (0.1, -5.0)
        case .focused:
            (target.leftOpen, target.rightOpen, target.width) = (0.32, 0.32, 0.68)
            (target.leftAngle, target.rightAngle) = (0.12, -0.12)
            (target.brow, target.browAngle, target.browLift, target.lookY) = (0.4, 0.15, -4.0, 1.0)
        case .excited:
            (target.leftOpen, target.rightOpen, target.width, target.smile) = (1.3, 1.3, 0.68, 1.0)
            (target.brow, target.browLift, target.bounce) = (0.65, 8.0, 1.3)
        case .calm:
            (target.leftOpen, target.rightOpen, target.width, target.smile) = (
                0.25, 0.25, 0.62, 1.0
            )
            (target.leftAngle, target.rightAngle, target.headTilt) = (-0.1, 0.1, -0.04)
        case .shy:
            (target.leftOpen, target.rightOpen, target.width) = (0.6, 0.6, 0.3)
            (target.leftAngle, target.rightAngle) = (-0.3, 0.3)
            (target.lookY, target.lookX, target.headTilt) = (10.0, -4.0, -0.18)
        case .confused:
            (target.leftOpen, target.rightOpen, target.width) = (0.45, 1.3, 0.5)
            (target.leftAngle, target.rightAngle) = (-0.2, 0.14)
            (target.brow, target.browAngle, target.browAsymmetry, target.browLift) = (
                0.9, -0.25, -10.0, 3.0
            )
            (target.headTilt, target.lookX) = (0.2, -4.0)
        }
        func lerp(_ a: Double, _ b: Double) -> Double { a + (b - a) * strength }
        return FaceRig(
            leftOpen: lerp(neutral.leftOpen, target.leftOpen),
            rightOpen: lerp(neutral.rightOpen, target.rightOpen),
            width: lerp(neutral.width, target.width),
            smile: lerp(neutral.smile, target.smile),
            leftAngle: lerp(neutral.leftAngle, target.leftAngle),
            rightAngle: lerp(neutral.rightAngle, target.rightAngle),
            brow: lerp(neutral.brow, target.brow),
            browAngle: lerp(neutral.browAngle, target.browAngle),
            browLift: lerp(neutral.browLift, target.browLift),
            browAsymmetry: lerp(neutral.browAsymmetry, target.browAsymmetry),
            lookX: lerp(neutral.lookX, target.lookX),
            lookY: lerp(neutral.lookY, target.lookY),
            headTilt: lerp(neutral.headTilt, target.headTilt),
            bounce: lerp(neutral.bounce, target.bounce),
            tremble: lerp(neutral.tremble, target.tremble),
            blink: 1.0)
    }
}

nonisolated private struct Mat2 {
    var a: Double = 1
    var b: Double = 0
    var c: Double = 0
    var d: Double = 1
    var e: Double = 0
    var f: Double = 0

    func apply(_ x: Double, _ y: Double) -> CGPoint {
        CGPoint(x: a * x + c * y + e, y: b * x + d * y + f)
    }

    func cgTransform(scale: Double) -> CGAffineTransform {
        CGAffineTransform(
            a: a * scale, b: b * scale, c: c * scale, d: d * scale, tx: e * scale, ty: f * scale)
    }

    func mul(_ rhs: Mat2) -> Mat2 {
        Mat2(
            a: a * rhs.a + c * rhs.b,
            b: b * rhs.a + d * rhs.b,
            c: a * rhs.c + c * rhs.d,
            d: b * rhs.c + d * rhs.d,
            e: a * rhs.e + c * rhs.f + e,
            f: b * rhs.e + d * rhs.f + f)
    }

    static func translate(_ tx: Double, _ ty: Double) -> Mat2 { Mat2(e: tx, f: ty) }
    static func scale(_ sx: Double, _ sy: Double) -> Mat2 { Mat2(a: sx, d: sy) }
    static func rotate(_ rad: Double) -> Mat2 {
        let s = sin(rad)
        let c = cos(rad)
        return Mat2(a: c, b: s, c: -s, d: c)
    }
}

nonisolated private enum FoldRenderer {
    typealias Curve6 = (Double, Double, Double, Double, Double, Double)

    private static let heartStart = (0.0, -46.0)
    private static let heartCurves: [Curve6] = [
        (12, -46, 16, -73, 43, -73),
        (86, -73, 96, -29, 76, 2),
        (59, 34, 28, 64, 10, 78),
        (4, 84, -4, 84, -10, 78),
        (-28, 64, -59, 34, -76, 2),
        (-96, -29, -86, -73, -43, -73),
        (-16, -73, -12, -46, 0, -46),
    ]

    private static let cloudStart = (0.0, -75.0)
    private static let cloudCurves: [Curve6] = [
        (25, -75, 42, -54, 44, -32),
        (70, -45, 93, -23, 92, 0),
        (105, 30, 81, 62, 55, 62),
        (21, 64, -19, 64, -54, 62),
        (-84, 62, -100, 40, -96, 13),
        (-94, -10, -76, -24, -55, -23),
        (-59, -49, -35, -66, -15, -58),
        (-12, -68, -8, -75, 0, -75),
    ]

    private static let diamondStart = (0.0, -88.0)
    private static let diamondCurves: [Curve6] = [
        (8, -88, 14, -77, 24, -66),
        (42, -46, 61, -25, 76, -10),
        (84, -2, 84, 2, 76, 10),
        (61, 25, 42, 46, 24, 66),
        (14, 77, 8, 88, 0, 88),
        (-8, 88, -14, 77, -24, 66),
        (-42, 46, -61, 25, -76, 10),
        (-84, 2, -84, -2, -76, -10),
        (-61, -25, -42, -46, -24, -66),
        (-14, -77, -8, -88, 0, -88),
    ]

    private static let escudoStart = (0.0, -86.0)
    private static let escudoCurves: [Curve6] = [
        (7, -86, 16, -74, 33, -67),
        (48, -60, 63, -56, 73, -54),
        (80, -53, 81, -49, 81, -41),
        (81, -26, 81, -7, 80, 10),
        (79, 42, 51, 60, 10, 84),
        (4, 88, -4, 88, -10, 84),
        (-51, 60, -79, 42, -80, 10),
        (-81, -7, -81, -26, -81, -41),
        (-81, -49, -80, -53, -73, -54),
        (-63, -56, -48, -60, -33, -67),
        (-16, -74, -7, -86, 0, -86),
    ]

    private static func symbolOutline(_ shape: FoldShape) -> ((Double, Double), [Curve6])? {
        switch shape {
        case .heart: (heartStart, heartCurves)
        case .cloud: (cloudStart, cloudCurves)
        case .diamond: (diamondStart, diamondCurves)
        case .escudo: (escudoStart, escudoCurves)
        default: nil
        }
    }

    private static func paperSymbolPoint(_ shape: FoldShape, angle: Double) -> (Double, Double) {
        guard let (outlineStart, curves) = symbolOutline(shape) else { return (0, 0) }
        let tau = Double.pi * 2
        let rawTurn = (angle + Double.pi / 2) / tau
        let turn = ((rawTurn.truncatingRemainder(dividingBy: 1)) + 1).truncatingRemainder(
            dividingBy: 1)
        let position = turn * Double(curves.count)
        let index = min(Int(floor(position)), curves.count - 1)
        let t = position - Double(index)
        let u = 1.0 - t
        let start: (Double, Double) =
            index == 0 ? outlineStart : (curves[index - 1].4, curves[index - 1].5)
        let c = curves[index]
        let x =
            u * u * u * start.0 + 3 * u * u * t * c.0 + 3 * u * t * t * c.2 + t * t * t * c.4
        let y =
            u * u * u * start.1 + 3 * u * u * t * c.1 + 3 * u * t * t * c.3 + t * t * t * c.5
        return (x, y)
    }

    private static func projectEyePoint(_ x: Double, _ y: Double, yaw: Double, pitch: Double) -> (
        Double, Double
    ) {
        let radius = 86.0
        let z = sqrt(max(radius * radius - x * x - y * y, 1.0))
        let y1 = y * cos(pitch) + z * sin(pitch)
        let z1 = z * cos(pitch) - y * sin(pitch)
        let x2 = x * cos(yaw) + z1 * sin(yaw)
        let z2 = z1 * cos(yaw) - x * sin(yaw)
        let perspective = (360.0 - radius) / (360.0 - z2)
        return (x2 * perspective, y1 * perspective)
    }

    static func drawFold(
        in context: inout GraphicsContext,
        size: CGSize,
        shape: FoldShape,
        eyes: FoldEyes,
        hexColor: String,
        pose: FoldPose,
        showFace: Bool
    ) {
        let cssSize = Double(min(size.width, size.height))
        let scale = cssSize / 200.0
        let (hue, sat, light) = ChiefArt.hsl(fromHex: hexColor)
        let lightEyes = light < 35.0
        var rig = FaceRig.rig(for: eyes)
        rig.blink = (pose.animated || pose.sleeping) ? pose.blink : 1.0

        let motion = pose.animated ? 0.28 : 0.0
        let flutter =
            (sin(pose.phase - 0.5) * 3.0 + rig.bounce * 4.0 + rig.headTilt * 10.0) * motion
        let foldDepth = 15.0
        let depth = (foldDepth - 45.0) * 0.35
        let gazeX: Double
        let gazeY: Double
        if pose.animated {
            let eyeExtent = 23.0 * max(rig.leftOpen, rig.rightOpen) + rig.browLift
            let sizeRoom = max(1.0 - max(eyeExtent - 27.0, 0.0) * 0.018, 0.45)
            let travel = 0.68 * 0.68 * sizeRoom
            gazeX = pose.gazeX * 0.68 * travel + rig.lookX / 180.0
            gazeY = pose.gazeY * 0.62 * travel + rig.lookY / 180.0
        } else {
            gazeX = pose.gazeX + rig.lookX / 180.0
            gazeY = pose.gazeY + rig.lookY / 180.0
        }

        let curl = gazeX * 6.0 + flutter
        let seamX = 49.0 - depth + curl
        let yaw = gazeX * 1.4
        let pitch = gazeY * 1.2
        let cross = sin(yaw) * sin(pitch)
        let faceTurn = Mat2(
            a: cos(yaw), b: -cross * 0.36, c: cross * 0.18, d: cos(pitch),
            e: sin(yaw) * 22.0, f: sin(pitch) * 17.0)
        let backTurn = Mat2(
            a: cos(yaw * 0.7), b: -cross * 0.14, c: cross * 0.08, d: cos(pitch * 0.7),
            e: -sin(yaw) * 15.0, f: -sin(pitch) * 10.0)

        let isSymbol = symbolOutline(shape) != nil
        let isShaped = shape == .star || shape == .flower || isSymbol
        let paper: Path
        let back: Path
        let crease: Path
        if isShaped {
            let petals = shape == .flower ? 6.0 : 5.0
            let isFlower = shape == .flower
            let tuck = 8.0 + foldDepth * 0.16 - curl * 0.35
            func pt(_ angle: Double, front: Bool) -> CGPoint {
                let raw: (Double, Double)
                if isSymbol {
                    raw = paperSymbolPoint(shape, angle: angle)
                } else {
                    let wave = cos(petals * (angle + Double.pi / 2))
                    let r =
                        isFlower
                        ? 58.0 + 28.0 * sqrt(0.08 + 0.92 * (wave + 1.0) * 0.5)
                        : 73.0 + 17.0 * wave
                    raw = (r * cos(angle), r * sin(angle))
                }
                let bearing = isSymbol ? atan2(raw.1, raw.0) : angle
                let edge = max(cos(bearing - 0.3), 0.0)
                let fold = front ? tuck * edge * edge : 0.0
                return CGPoint(
                    x: raw.0 - fold * cos(bearing),
                    y: raw.1 - fold * 0.45 * sin(bearing))
            }
            func trace(front: Bool, start: Double, end: Double, closed: Bool) -> Path {
                var p = Path()
                let steps = 72
                for i in 0...steps {
                    let a = start + (end - start) * (Double(i) / Double(steps))
                    let point = pt(a, front: front)
                    if i == 0 { p.move(to: point) } else { p.addLine(to: point) }
                }
                if closed { p.closeSubpath() }
                return p
            }
            paper = trace(front: true, start: -Double.pi / 2, end: Double.pi * 1.5, closed: true)
            back = trace(front: false, start: -Double.pi / 2, end: Double.pi * 1.5, closed: true)
            crease = trace(front: true, start: -0.65, end: 1.3, closed: false)
        } else if shape == .pocket {
            let tuck = 48.0 - depth * 0.6 + curl * 0.65
            paper = Path { p in
                p.move(to: CGPoint(x: -56, y: -68))
                p.addCurve(
                    to: CGPoint(x: 61, y: -64), control1: CGPoint(x: -12, y: -73),
                    control2: CGPoint(x: 38, y: -73))
                p.addCurve(
                    to: CGPoint(x: 78, y: 0), control1: CGPoint(x: 79, y: -57),
                    control2: CGPoint(x: 83, y: -31))
                p.addCurve(
                    to: CGPoint(x: tuck, y: 48), control1: CGPoint(x: 75, y: 24),
                    control2: CGPoint(x: tuck - 2, y: 31))
                p.addCurve(
                    to: CGPoint(x: -40, y: 68), control1: CGPoint(x: tuck + 2, y: 64),
                    control2: CGPoint(x: 12, y: 70))
                p.addCurve(
                    to: CGPoint(x: -81, y: 25), control1: CGPoint(x: -69, y: 67),
                    control2: CGPoint(x: -81, y: 53))
                p.addCurve(
                    to: CGPoint(x: -75, y: -56), control1: CGPoint(x: -83, y: -3),
                    control2: CGPoint(x: -84, y: -39))
                p.addCurve(
                    to: CGPoint(x: -56, y: -68), control1: CGPoint(x: -71, y: -64),
                    control2: CGPoint(x: -64, y: -67))
                p.closeSubpath()
            }
            back = Path { p in
                p.move(to: CGPoint(x: -56, y: -68))
                p.addCurve(
                    to: CGPoint(x: 61, y: -64), control1: CGPoint(x: -12, y: -73),
                    control2: CGPoint(x: 38, y: -73))
                p.addCurve(
                    to: CGPoint(x: 86, y: 1), control1: CGPoint(x: 84, y: -56),
                    control2: CGPoint(x: 87, y: -32))
                p.addCurve(
                    to: CGPoint(x: 63, y: 73), control1: CGPoint(x: 85, y: 36),
                    control2: CGPoint(x: 84 + curl * 0.3, y: 61))
                p.addCurve(
                    to: CGPoint(x: -43, y: 76), control1: CGPoint(x: 41, y: 85),
                    control2: CGPoint(x: -12, y: 80))
                p.addCurve(
                    to: CGPoint(x: -83, y: 23), control1: CGPoint(x: -75, y: 72),
                    control2: CGPoint(x: -83, y: 52))
                p.addCurve(
                    to: CGPoint(x: -75, y: -56), control1: CGPoint(x: -85, y: -7),
                    control2: CGPoint(x: -84, y: -42))
                p.addCurve(
                    to: CGPoint(x: -56, y: -68), control1: CGPoint(x: -71, y: -64),
                    control2: CGPoint(x: -64, y: -67))
                p.closeSubpath()
            }
            crease = Path { p in
                p.move(to: CGPoint(x: 78, y: 0))
                p.addCurve(
                    to: CGPoint(x: tuck, y: 48), control1: CGPoint(x: 75, y: 24),
                    control2: CGPoint(x: tuck - 2, y: 31))
                p.addCurve(
                    to: CGPoint(x: -40, y: 68), control1: CGPoint(x: tuck + 2, y: 64),
                    control2: CGPoint(x: 12, y: 70))
            }
        } else if shape == .petal {
            let tuck = 45.0 - depth * 0.65 + curl * 0.7
            paper = Path { p in
                p.move(to: CGPoint(x: 10, y: -86))
                p.addCurve(
                    to: CGPoint(x: 73, y: -20), control1: CGPoint(x: 33, y: -91),
                    control2: CGPoint(x: 68, y: -51))
                p.addCurve(
                    to: CGPoint(x: tuck, y: 47), control1: CGPoint(x: 80, y: 11),
                    control2: CGPoint(x: tuck - 5, y: 27))
                p.addCurve(
                    to: CGPoint(x: -15, y: 78), control1: CGPoint(x: tuck + 3, y: 66),
                    control2: CGPoint(x: 18, y: 78))
                p.addCurve(
                    to: CGPoint(x: -77, y: 17), control1: CGPoint(x: -54, y: 78),
                    control2: CGPoint(x: -78, y: 52))
                p.addCurve(
                    to: CGPoint(x: 10, y: -86), control1: CGPoint(x: -76, y: -19),
                    control2: CGPoint(x: -38, y: -74))
                p.closeSubpath()
            }
            back = Path { p in
                p.move(to: CGPoint(x: 10, y: -86))
                p.addCurve(
                    to: CGPoint(x: 82, y: -19), control1: CGPoint(x: 35, y: -92),
                    control2: CGPoint(x: 71, y: -55))
                p.addCurve(
                    to: CGPoint(x: 51, y: 79), control1: CGPoint(x: 94, y: 18),
                    control2: CGPoint(x: 81 + curl * 0.3, y: 61))
                p.addCurve(
                    to: CGPoint(x: -42, y: 72), control1: CGPoint(x: 25, y: 95),
                    control2: CGPoint(x: -15, y: 90))
                p.addCurve(
                    to: CGPoint(x: -77, y: 6), control1: CGPoint(x: -69, y: 54),
                    control2: CGPoint(x: -81, y: 28))
                p.addCurve(
                    to: CGPoint(x: 10, y: -86), control1: CGPoint(x: -74, y: -27),
                    control2: CGPoint(x: -36, y: -75))
                p.closeSubpath()
            }
            crease = Path { p in
                p.move(to: CGPoint(x: 73, y: -20))
                p.addCurve(
                    to: CGPoint(x: tuck, y: 47), control1: CGPoint(x: 80, y: 11),
                    control2: CGPoint(x: tuck - 5, y: 27))
                p.addCurve(
                    to: CGPoint(x: -15, y: 78), control1: CGPoint(x: tuck + 3, y: 66),
                    control2: CGPoint(x: 18, y: 78))
            }
        } else {
            paper = Path { p in
                p.move(to: CGPoint(x: -65, y: -61))
                p.addCurve(
                    to: CGPoint(x: 55, y: -73), control1: CGPoint(x: -43, y: -84),
                    control2: CGPoint(x: 16, y: -85))
                p.addCurve(
                    to: CGPoint(x: 77, y: -13), control1: CGPoint(x: 80, y: -65),
                    control2: CGPoint(x: 86, y: -41))
                p.addCurve(
                    to: CGPoint(x: seamX + 1, y: 43), control1: CGPoint(x: 69, y: 12),
                    control2: CGPoint(x: seamX - 6, y: 18))
                p.addCurve(
                    to: CGPoint(x: -9, y: 77), control1: CGPoint(x: seamX + 7, y: 66),
                    control2: CGPoint(x: 27, y: 79))
                p.addCurve(
                    to: CGPoint(x: -83, y: 15), control1: CGPoint(x: -56, y: 76),
                    control2: CGPoint(x: -79, y: 53))
                p.addCurve(
                    to: CGPoint(x: -65, y: -61), control1: CGPoint(x: -87, y: -19),
                    control2: CGPoint(x: -83, y: -42))
                p.closeSubpath()
            }
            back = Path { p in
                p.move(to: CGPoint(x: -65, y: -61))
                p.addCurve(
                    to: CGPoint(x: 55, y: -73), control1: CGPoint(x: -43, y: -84),
                    control2: CGPoint(x: 16, y: -85))
                p.addCurve(
                    to: CGPoint(x: 80, y: 8), control1: CGPoint(x: 89, y: -62),
                    control2: CGPoint(x: 96, y: -29))
                p.addCurve(
                    to: CGPoint(x: 73, y: 72), control1: CGPoint(x: 67, y: 39),
                    control2: CGPoint(x: 98 + curl, y: 49))
                p.addCurve(
                    to: CGPoint(x: -43, y: 68), control1: CGPoint(x: 48, y: 94),
                    control2: CGPoint(x: -11, y: 88))
                p.addCurve(
                    to: CGPoint(x: -83, y: -15), control1: CGPoint(x: -78, y: 51),
                    control2: CGPoint(x: -86, y: 12))
                p.addCurve(
                    to: CGPoint(x: -65, y: -61), control1: CGPoint(x: -85, y: -37),
                    control2: CGPoint(x: -77, y: -51))
                p.closeSubpath()
            }
            crease = Path { p in
                p.move(to: CGPoint(x: 77, y: -13))
                p.addCurve(
                    to: CGPoint(x: seamX + 1, y: 43), control1: CGPoint(x: 69, y: 12),
                    control2: CGPoint(x: seamX - 6, y: 18))
                p.addCurve(
                    to: CGPoint(x: -9, y: 77), control1: CGPoint(x: seamX + 7, y: 66),
                    control2: CGPoint(x: 27, y: 79))
            }
        }

        let sx = shape == .slender ? 0.86 : 1.0
        let breath = 1.0 + sin(pose.phase) * motion * 0.025
        let tx = 100.0 + sin(pose.phase * 23.0) * rig.tremble * motion * 3.5
        let ty =
            100.0 + sin(pose.phase) * motion * 3.5 - cos(pose.phase * 2.0) * rig.bounce * motion
            * 8.0
        let root = Mat2.translate(tx, ty)
            .mul(.rotate(sin(pose.phase) * motion * 0.04))
            .mul(.scale(breath, breath))
            .mul(.scale(sx, 1.0))
            .mul(.rotate(-0.06 + flutter * 0.002))

        let frontColor = ChiefArt.hslColor(hue, sat, light)
        let backColor = ChiefArt.hslColor(hue + 5.6, sat * 0.85, max(light - 28.0, 0))
        let backXf = root.mul(backTurn)
        let frontXf = root.mul(faceTurn)

        context.fill(back.applying(backXf.cgTransform(scale: scale)), with: .color(backColor))
        context.fill(paper.applying(frontXf.cgTransform(scale: scale)), with: .color(frontColor))
        if cssSize > 48.0 {
            let creaseColor = ChiefArt.hslColor(hue, sat * 0.65, 27.0, alpha: 0.18)
            context.stroke(
                crease.applying(frontXf.cgTransform(scale: scale)),
                with: .color(creaseColor),
                style: StrokeStyle(lineWidth: 1.4 * scale, lineCap: .round))
        }

        if showFace {
            let taper = shape == .petal ? min(max((-gazeY) / 0.3, 0), 1) : 0
            let (gxGain, gyGain): (Double, Double) =
                switch shape {
                case .diamond: (0.65, 0.65)
                case .heart: (1.45, 0.95)
                case .cloud: (1.45, 0.8)
                case .escudo: (1.45, 1.4)
                case .star: (1.5, 1.05)
                default: (1.85 - taper * 0.55, 1.9 - taper * 0.35)
                }
            let baseInset: Double =
                switch shape {
                case .diamond: 0.0
                case .petal: -4.0
                case .flower, .star, .heart, .cloud, .escudo: -6.0
                default: -12.0
                }
            let faceInset = baseInset - max(gazeX - 0.23, 0) * 28.0
            let faceY: Double =
                switch shape {
                case .cloud: 8.0
                case .star: 2.0
                default: -4.0
                }
            func wrap(_ angle: Double, _ gain: Double) -> Double {
                0.62 * tanh(angle * gain / 0.62)
            }
            let faceXf = frontXf.mul(.translate(faceInset, faceY))
            drawFace(
                in: &context, rig: rig, lightEyes: lightEyes, cssSize: cssSize,
                eyeSizeBase: 23.0, eyeGapBase: 42.0,
                yaw: wrap(gazeX, gxGain), pitch: wrap(gazeY, gyGain),
                xf: faceXf, scale: scale, sleeping: pose.sleeping)
        }
    }

    static func drawChipFace(
        in context: inout GraphicsContext, size: CGSize, eyes: FoldEyes, hexColor: String
    ) {
        let (_, _, light) = ChiefArt.hsl(fromHex: hexColor)
        let rig = FaceRig.rig(for: eyes)
        let scale = Double(min(size.width, size.height)) / 34.0
        let xf = Mat2.translate(17.0, 19.0).mul(.scale(0.36, 0.36))
        drawFace(
            in: &context, rig: rig, lightEyes: light < 35.0, cssSize: 200.0,
            eyeSizeBase: 24.0, eyeGapBase: 36.0, yaw: 0, pitch: 0, xf: xf, scale: scale,
            sleeping: false)
    }

    private static func drawFace(
        in context: inout GraphicsContext,
        rig: FaceRig,
        lightEyes: Bool,
        cssSize: Double,
        eyeSizeBase: Double,
        eyeGapBase: Double,
        yaw: Double,
        pitch: Double,
        xf: Mat2,
        scale: Double,
        sleeping: Bool
    ) {
        let small = min(max((64.0 - cssSize) / 40.0, 0), 1)
        let eyeSize = min(eyeSizeBase * (1.0 + small * 0.22), 30.0)
        let eyeGap = eyeGapBase * (1.0 + small * 0.1)
        let tilt = rig.headTilt + yaw * pitch * 0.8
        let sinT = sin(tilt)
        let cosT = cos(tilt)
        func project(_ x: Double, _ y: Double) -> CGPoint {
            let p = projectEyePoint(x * cosT - y * sinT, x * sinT + y * cosT, yaw: yaw, pitch: pitch)
            let mapped = xf.apply(p.0, p.1)
            return CGPoint(x: mapped.x * scale, y: mapped.y * scale)
        }
        let ink =
            lightEyes
            ? ChiefArt.hslColor(40, 30, 98) : ChiefArt.hslColor(240, 15, 8)
        let minLid = cssSize <= 48.0 ? min(56.0 / max(cssSize, 16.0), 3.5) : 1.2

        for side in [-1.0, 1.0] {
            let center = side * eyeGap * 0.5
            let open = side < 0 ? rig.leftOpen : rig.rightOpen
            let h = max(eyeSize * 0.96 * open * rig.blink, minLid)
            let w = eyeSize * rig.width
            let angle = side < 0 ? rig.leftAngle : rig.rightAngle
            let sinA = sin(angle)
            let cosA = cos(angle)
            func eyePt(_ x: Double, _ y: Double) -> CGPoint {
                project(center + x * cosA - y * sinA, x * sinA + y * cosA)
            }
            let radius = min(w, h)
            let lidRadius = min(w, max(eyeSize * 0.16, minLid))
            func vertex(_ corner: Int, _ a: Double) -> (Double, Double, Double, Double) {
                let dir = (corner == 0 || corner == 3) ? 1.0 : -1.0
                let sy = corner < 2 ? 1.0 : -1.0
                return (
                    dir * (w - radius) + cos(a) * radius,
                    sy * (h - radius) + sin(a) * radius,
                    dir * (w - lidRadius) + cos(a) * lidRadius,
                    sin(a) * lidRadius
                )
            }
            var eyePath = Path()
            var isFirst = true
            func push(_ v: (Double, Double, Double, Double)) {
                let ratio = v.2 / max(w, 0.01)
                let arch = 1.0 - ratio * ratio
                let smileY = v.3 - h * 0.6 * arch
                let sleepDroop = sleeping ? eyeSize * 0.18 * arch : 0.0
                let pt = eyePt(
                    v.0 * (1.0 - rig.smile) + v.2 * rig.smile,
                    v.1 * (1.0 - rig.smile) + smileY * rig.smile + sleepDroop)
                if isFirst {
                    eyePath.move(to: pt)
                    isFirst = false
                } else {
                    eyePath.addLine(to: pt)
                }
            }
            for corner in 0..<4 {
                for step in 0...6 {
                    let a = (Double(corner) + Double(step) / 6.0) * (Double.pi / 2)
                    push(vertex(corner, a))
                }
                let end = vertex(corner, Double(corner + 1) * (Double.pi / 2))
                let next = vertex((corner + 1) % 4, Double(corner + 1) * (Double.pi / 2))
                for step in 1...4 {
                    let f = Double(step) / 4.0
                    push((
                        end.0 + (next.0 - end.0) * f,
                        end.1 + (next.1 - end.1) * f,
                        end.2 + (next.2 - end.2) * f,
                        end.3 + (next.3 - end.3) * f
                    ))
                }
            }
            eyePath.closeSubpath()
            context.fill(eyePath, with: .color(ink))

            if rig.brow > 0.01 {
                let rawAlpha = min(max(rig.brow, 0), 1)
                let browColor =
                    lightEyes
                    ? ChiefArt.hslColor(40, 30, 98, alpha: rawAlpha)
                    : ChiefArt.hslColor(240, 15, 8, alpha: rawAlpha)
                let y = -eyeSize * 0.95 - 6.0 - rig.browLift + side * rig.browAsymmetry * 0.5
                let xfScale = max((hypot(xf.a, xf.b) + hypot(xf.c, xf.d)) * 0.5, 0.2)
                let halfTFace = min(max(eyeSize * 0.2, 2.5) * 0.5, 3.2)
                let browHalfW = min(w + 1.0, max(eyeGap * 0.5 - halfTFace - 1.5, w * 0.5))
                var browPath = Path()
                let samples = 12
                for i in 0...samples {
                    let f = Double(i) / Double(samples)
                    let x = (f * 2.0 - 1.0) * browHalfW
                    let pt = project(
                        center + x, y - side * x * rig.browAngle - sin(f * Double.pi) * 1.5)
                    if i == 0 { browPath.move(to: pt) } else { browPath.addLine(to: pt) }
                }
                context.stroke(
                    browPath, with: .color(browColor),
                    style: StrokeStyle(
                        lineWidth: halfTFace * 2 * xfScale * scale, lineCap: .round,
                        lineJoin: .round))
            }
        }
    }
}

struct ChiefSilhouette: View {
    let shape: String
    let color: String
    let size: CGFloat

    var body: some View {
        let fold = FoldShape.parse(shape)
        let hex = ChiefArt.resolveHex(color)
        Canvas(renderer: Self.makeRenderer(shape: fold, hexColor: hex))
            .frame(width: size, height: size)
            .accessibilityHidden(true)
    }

    nonisolated private static func makeRenderer(
        shape: FoldShape, hexColor: String
    ) -> (inout GraphicsContext, CGSize) -> Void {
        { context, canvasSize in
            FoldRenderer.drawFold(
                in: &context, size: canvasSize, shape: shape, eyes: .neutral, hexColor: hexColor,
                pose: FoldPose(), showFace: false)
        }
    }
}

struct ExpressionChipFace: View {
    let expression: FoldEyes
    let color: String
    let size: CGFloat

    var body: some View {
        let hex = ChiefArt.resolveHex(color)
        Canvas(renderer: Self.makeRenderer(eyes: expression, hexColor: hex))
            .frame(width: size, height: size)
            .accessibilityHidden(true)
    }

    nonisolated private static func makeRenderer(
        eyes: FoldEyes, hexColor: String
    ) -> (inout GraphicsContext, CGSize) -> Void {
        { context, canvasSize in
            FoldRenderer.drawChipFace(
                in: &context, size: canvasSize, eyes: eyes, hexColor: hexColor)
        }
    }
}

struct ChiefAvatar: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    let avatar: Settings.Avatar
    let size: CGFloat
    var isAnimated: Bool = false
    var isSleeping: Bool = false

    nonisolated static func effectiveEyes(for rawExpression: String, working: Bool) -> FoldEyes {
        guard working else { return .sleepy }
        let parsed = FoldEyes.parse(rawExpression)
        return parsed == .sleepy ? .neutral : parsed
    }

    var body: some View {
        let shape = FoldShape.parse(avatar.shape)
        let eyes = isSleeping ? .sleepy : FoldEyes.parse(avatar.expression)
        let hex = ChiefArt.resolveHex(avatar.color)
        if !isSleeping && isAnimated && !reduceMotion {
            TimelineView(.animation(minimumInterval: 1.0 / 20.0)) { timeline in
                let pose = FoldPose.at(timeline.date.timeIntervalSinceReferenceDate)
                Canvas(
                    renderer: Self.makeRenderer(
                        shape: shape, eyes: eyes, hexColor: hex, pose: pose))
            }
            .frame(width: size, height: size)
            .accessibilityHidden(true)
        } else {
            let pose = isSleeping ? FoldPose.sleeping() : FoldPose()
            Canvas(
                renderer: Self.makeRenderer(
                    shape: shape, eyes: eyes, hexColor: hex, pose: pose)
            )
            .frame(width: size, height: size)
            .accessibilityHidden(true)
        }
    }

    nonisolated private static func makeRenderer(
        shape: FoldShape, eyes: FoldEyes, hexColor: String, pose: FoldPose
    ) -> (inout GraphicsContext, CGSize) -> Void {
        { context, canvasSize in
            FoldRenderer.drawFold(
                in: &context, size: canvasSize, shape: shape, eyes: eyes, hexColor: hexColor,
                pose: pose, showFace: true)
        }
    }
}

struct AgentAvatar: View {
    static let fallback = "tito"

    let shape: String
    let size: CGFloat

    var body: some View {
        Group {
            if let image = UIImage(named: "agent-\(shape)")
                ?? UIImage(named: "agent-\(Self.fallback)")
            {
                Image(image).resizable()
            } else {
                Circle().fill(Color(hex: 0x3a3a3e))
            }
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}

struct BotAvatar: View {
    let avatar: Settings.Avatar
    let size: CGFloat
    var isAnimated: Bool = false
    var isSleeping: Bool = false

    var body: some View {
        let eyes = ChiefAvatar.effectiveEyes(for: avatar.expression, working: !isSleeping)
        let resolvedAvatar = Settings.Avatar(
            expression: eyes.rawValue,
            shape: avatar.shape,
            color: avatar.color
        )
        ChiefAvatar(
            avatar: resolvedAvatar,
            size: size,
            isAnimated: !isSleeping && isAnimated,
            isSleeping: isSleeping
        )
    }
}

struct NotificationAttentionMark: View {
    let size: CGFloat

    var body: some View {
        Canvas(renderer: Self.makeRenderer())
            .frame(width: size, height: size)
            .accessibilityHidden(true)
    }

    nonisolated private static func makeRenderer() -> (inout GraphicsContext, CGSize) -> Void {
        { context, canvasSize in
            let w = Double(canvasSize.width)
            let h = Double(canvasSize.height)
            guard w > 0, h > 0 else { return }
            let scale = min(w, h) / 24.0
            context.translateBy(x: w * 0.5, y: h * 0.5)
            context.rotate(by: .degrees(16))
            context.scaleBy(x: scale, y: scale)

            let stem = Path(roundedRect: CGRect(x: -2.6, y: -10.5, width: 5.2, height: 13.0), cornerRadius: 2.6)
            let dot = Path(ellipseIn: CGRect(x: -2.7, y: 4.6, width: 5.4, height: 5.4))
            let halo = Color.white.opacity(0.92)
            let ink = Color(hex: 0x171717)

            context.stroke(
                stem, with: .color(halo),
                style: StrokeStyle(lineWidth: 2.8, lineCap: .round, lineJoin: .round))
            context.stroke(
                dot, with: .color(halo),
                style: StrokeStyle(lineWidth: 2.8, lineCap: .round, lineJoin: .round))
            context.fill(stem, with: .color(ink))
            context.fill(dot, with: .color(ink))
        }
    }
}

struct NotificationPortrait: View {
    let sender: Push.Sender

    var body: some View {
        ZStack(alignment: .topTrailing) {
            Group {
                switch sender {
                case .agent(let shape, let avatar):
                    if let avatar, !avatar.shape.isEmpty || !avatar.color.isEmpty {
                        ChiefAvatar(avatar: avatar, size: 52)
                    } else {
                        AgentAvatar(shape: shape, size: 50)
                    }
                case .chief(let avatar):
                    ChiefAvatar(avatar: avatar, size: 52)
                case .bot(let bot):
                    BotAvatar(avatar: bot.avatar, size: 52)
                }
            }
            .frame(width: 64, height: 64)
            .offset(x: -2, y: 2)

            NotificationAttentionMark(size: 18)
                .offset(x: -5, y: 5)
        }
        .frame(width: 64, height: 64)
    }
}

struct DeployedAvatar: View {
    let agent: Agents.Agent
    let profiles: [Settings.AgentProfile]
    let size: CGFloat
    var isAnimated: Bool = false

    private var resolvedFoldAvatar: Settings.Avatar? {
        if agent.avatar.expression != nil, let fold = agent.avatar.foldAvatar {
            return fold
        }
        if let profileId = agent.profileId,
            let found = profiles.first(where: { $0.id == profileId })
        {
            return found.avatar
        }
        if let fold = agent.avatar.foldAvatar {
            return fold
        }
        if let found = profiles.first(where: {
            $0.name.compare(agent.name, options: .caseInsensitive) == .orderedSame
        }) {
            return found.avatar
        }
        return nil
    }

    var body: some View {
        if let fold = resolvedFoldAvatar {
            ChiefAvatar(avatar: fold, size: size, isAnimated: isAnimated)
        } else {
            AgentAvatar(shape: agent.avatar.shape, size: size)
        }
    }
}

extension Image {
    init(_ image: UIImage) { self.init(uiImage: image) }
}
