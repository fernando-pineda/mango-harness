import Foundation

public enum Wire {
    private static let literalMapParents: Set<String> = [
        "model_names", "modelNames", "model_efforts", "modelEfforts",
    ]

    private static func isLiteralMapEntry(_ codingPath: [any CodingKey]) -> Bool {
        guard codingPath.count >= 2 else { return false }
        return literalMapParents.contains(codingPath[codingPath.count - 2].stringValue)
    }

    private static func fromSnakeCase(_ raw: String) -> String {
        guard raw.contains("_") else { return raw }
        var out = String()
        out.reserveCapacity(raw.count)
        var upperNext = false
        for ch in raw {
            if ch == "_" {
                if out.isEmpty {
                    out.append(ch)
                } else {
                    upperNext = true
                }
            } else if upperNext {
                out.append(ch.uppercased())
                upperNext = false
            } else {
                out.append(ch)
            }
        }
        return out
    }

    private static func toSnakeCase(_ raw: String) -> String {
        guard !raw.isEmpty else { return raw }
        let scalars = Array(raw.unicodeScalars)
        var out = String()
        out.reserveCapacity(raw.count + 4)
        for i in scalars.indices {
            let cur = scalars[i]
            let isUpper = CharacterSet.uppercaseLetters.contains(cur)
            if isUpper && i > 0 {
                let prev = scalars[i - 1]
                let prevIsUpper = CharacterSet.uppercaseLetters.contains(prev)
                let nextIsLower =
                    i + 1 < scalars.count
                    && CharacterSet.lowercaseLetters.contains(scalars[i + 1])
                if !prevIsUpper || nextIsLower {
                    out.append("_")
                }
            }
            out.append(String(cur).lowercased())
        }
        return out
    }

    public static func decoder() -> JSONDecoder {
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .custom { codingPath in
            let last = codingPath[codingPath.count - 1]
            if isLiteralMapEntry(codingPath) {
                return AnyKey(last.stringValue)
            }
            return AnyKey(fromSnakeCase(last.stringValue))
        }
        return decoder
    }

    public static func encoder() -> JSONEncoder {
        let encoder = JSONEncoder()
        encoder.keyEncodingStrategy = .custom { codingPath in
            let last = codingPath[codingPath.count - 1]
            if isLiteralMapEntry(codingPath) {
                return AnyKey(last.stringValue)
            }
            return AnyKey(toSnakeCase(last.stringValue))
        }
        return encoder
    }
}

public typealias Model = Codable & Equatable & Sendable

public struct UnknownVariant: Error, Equatable {
    public let name: String
}

public protocol DefaultValue {
    static var defaultValue: Self { get }
}

@propertyWrapper
public struct Default<Value: Model & DefaultValue>: Model {
    public var wrappedValue: Value

    public init(wrappedValue: Value = .defaultValue) {
        self.wrappedValue = wrappedValue
    }

    public init(from decoder: any Decoder) throws {
        wrappedValue = try Value(from: decoder)
    }

    public func encode(to encoder: any Encoder) throws {
        try wrappedValue.encode(to: encoder)
    }
}

extension KeyedDecodingContainer {
    public func decode<Value>(_ type: Default<Value>.Type, forKey key: Key) throws -> Default<Value>
    {
        try decodeIfPresent(type, forKey: key) ?? Default()
    }

    public func decode(_ type: DefaultTrue.Type, forKey key: Key) throws -> DefaultTrue {
        try decodeIfPresent(type, forKey: key) ?? DefaultTrue()
    }
}

@propertyWrapper
public struct DefaultTrue: Model {
    public var wrappedValue: Bool

    public init(wrappedValue: Bool = true) {
        self.wrappedValue = wrappedValue
    }

    public init(from decoder: any Decoder) throws {
        wrappedValue = try Bool(from: decoder)
    }

    public func encode(to encoder: any Encoder) throws {
        try wrappedValue.encode(to: encoder)
    }
}

extension String: DefaultValue { public static var defaultValue: String { "" } }
extension Int: DefaultValue { public static var defaultValue: Int { 0 } }
extension UInt64: DefaultValue { public static var defaultValue: UInt64 { 0 } }
extension Double: DefaultValue { public static var defaultValue: Double { 0 } }
extension Bool: DefaultValue { public static var defaultValue: Bool { false } }
extension Array: DefaultValue { public static var defaultValue: [Element] { [] } }
extension Dictionary: DefaultValue { public static var defaultValue: [Key: Value] { [:] } }

struct AnyKey: CodingKey {
    let stringValue: String
    var intValue: Int? { nil }

    init(_ name: String) { stringValue = name }
    init(stringValue: String) { self.stringValue = stringValue }
    init?(intValue: Int) { nil }
}

struct Tagged {
    let type: String
    private let container: KeyedDecodingContainer<AnyKey>

    init(from decoder: any Decoder) throws {
        container = try decoder.container(keyedBy: AnyKey.self)
        type = try container.decode(String.self, forKey: AnyKey("type"))
    }

    func data<Value: Decodable>() throws -> Value {
        try container.decode(Value.self, forKey: AnyKey("data"))
    }

    func field<Value: Decodable>(_ name: String) throws -> Value {
        try container.nestedContainer(keyedBy: AnyKey.self, forKey: AnyKey("data"))
            .decode(Value.self, forKey: AnyKey(name))
    }
}

struct TaggedCommand: Encodable {
    enum Payload {
        case none
        case fields([String: any Encodable])
        case value(any Encodable)
    }

    let type: String
    let payload: Payload

    init(_ type: String, _ fields: [String: any Encodable]) {
        self.type = type
        payload = .fields(fields)
    }

    init(_ type: String, value: any Encodable) {
        self.type = type
        payload = .value(value)
    }

    init(_ type: String) {
        self.type = type
        payload = .none
    }

    func encode(to encoder: any Encoder) throws {
        var container = encoder.container(keyedBy: AnyKey.self)
        try container.encode(type, forKey: AnyKey("type"))
        switch payload {
        case .none:
            break
        case .fields(let fields):
            var data = container.nestedContainer(keyedBy: AnyKey.self, forKey: AnyKey("data"))
            for (name, value) in fields { try data.encode(value, forKey: AnyKey(name)) }
        case .value(let value):
            try container.encode(value, forKey: AnyKey("data"))
        }
    }
}

extension Array where Element: Identifiable {
    mutating func upsert(_ element: Element) {
        if let index = lastIndex(where: { $0.id == element.id }) {
            self[index] = element
        } else {
            append(element)
        }
    }

    mutating func update(_ id: Element.ID, _ change: (inout Element) -> Void) {
        guard let index = lastIndex(where: { $0.id == id }) else { return }
        change(&self[index])
    }

    mutating func remove(_ id: Element.ID) {
        removeAll { $0.id == id }
    }
}
