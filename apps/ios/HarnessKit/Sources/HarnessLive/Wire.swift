import Foundation

struct VideoPacket: Equatable {
    let isKey: Bool
    let frame: UInt32
    let data: Data

    init?(_ message: Data) {
        let header = 16
        guard message.count > header, message.first == 1 else { return nil }
        let bytes = [UInt8](message.prefix(6))
        isKey = bytes[1] & 1 == 1
        frame = bytes[2...5].reduce(0) { $0 << 8 | UInt32($1) }
        data = message.dropFirst(header)
    }
}

enum Notice: Equatable {
    case size(width: Int, height: Int)
    case ping(UInt64)
    case close
    case other

    private struct Body: Decodable {
        let t: String
        let w: Int?
        let h: Int?
        let s: UInt64?
    }

    init(_ message: Data) {
        guard let body = try? JSONDecoder().decode(Body.self, from: message) else {
            self = .other
            return
        }
        switch (body.t, body.w, body.h, body.s) {
        case ("hello", let width?, let height?, _): self = .size(width: width, height: height)
        case ("ping", _, _, let sent?): self = .ping(sent)
        case ("close", _, _, _): self = .close
        default: self = .other
        }
    }
}

public enum StreamInput: Equatable, Sendable {
    public enum Button: Int, Sendable {
        case left = 1
        case right = 3
    }

    case move(x: Int, y: Int)
    case button(Button, isDown: Bool)
    case scroll(dx: Double, dy: Double)
    case key(Keysym, isDown: Bool)
    case clipboard(String)
    case releaseAll

    var text: String {
        switch self {
        case .move(let x, let y): "m,\(x),\(y)"
        case .button(let button, let isDown): "b,\(button.rawValue),\(isDown ? 1 : 0)"
        case .scroll(let dx, let dy): "sp,\(Self.tenths(dx)),\(Self.tenths(dy))"
        case .key(let key, let isDown): "k,\(key.code),\(isDown ? 1 : 0)"
        case .clipboard(let text): "c,\(text)"
        case .releaseAll: "r"
        }
    }

    private static func tenths(_ value: Double) -> Double { (value * 10).rounded() / 10 }

    public static func click(_ button: Button = .left) -> [Self] {
        [.button(button, isDown: true), .button(button, isDown: false)]
    }

    public static func press(_ key: Keysym) -> [Self] {
        [.key(key, isDown: true), .key(key, isDown: false)]
    }

    public static func type(_ text: String) -> [Self] {
        text.unicodeScalars.flatMap { press(Keysym($0)) }
    }

    public static func paste(_ text: String) -> [Self] {
        [.releaseAll, .clipboard(text), .key(.control, isDown: true)] + press(Keysym("v"))
            + [.key(.control, isDown: false)]
    }
}

public struct Keysym: Equatable, Sendable {
    public static let backspace = Keysym(code: 0xff08)
    public static let tab = Keysym(code: 0xff09)
    public static let enter = Keysym(code: 0xff0d)
    public static let escape = Keysym(code: 0xff1b)
    public static let left = Keysym(code: 0xff51)
    public static let right = Keysym(code: 0xff53)
    static let control = Keysym(code: 0xffe3)

    let code: UInt32

    private init(code: UInt32) { self.code = code }

    init(_ character: Unicode.Scalar) {
        switch character.value {
        case 0x0a, 0x0d: self = .enter
        case 0x09: self = .tab
        case 0x20...0x7e, 0xa0...0xff: code = character.value
        default: code = 0x0100_0000 | character.value
        }
    }
}
