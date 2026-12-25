import Foundation

public enum MediaKind: String, Codable, Equatable, Hashable, Sendable {
    case image
    case video
    case audio
    case pdf

    public static func fromExtension(_ nameOrPath: String) -> MediaKind? {
        let base = nameOrPath.split(whereSeparator: { $0 == "/" || $0 == "\\" }).last.map(String.init)
            ?? nameOrPath
        guard let dot = base.lastIndex(of: ".") else { return nil }
        let ext = String(base[base.index(after: dot)...]).lowercased()
        switch ext {
        case "png", "jpg", "jpeg", "webp", "gif", "svg", "avif", "heic", "heif":
            return .image
        case "mp4", "webm", "mov", "m4v", "mkv", "avi":
            return .video
        case "mp3", "m4a", "wav", "ogg", "flac", "aac":
            return .audio
        case "pdf":
            return .pdf
        default:
            return nil
        }
    }

    public static func classify(name: String, mime: String) -> MediaKind? {
        let essence = mime.split(separator: ";").first?
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .lowercased() ?? ""
        if essence.hasPrefix("image/") && essence != "image/tiff" { return .image }
        if essence.hasPrefix("video/") { return .video }
        if essence.hasPrefix("audio/") { return .audio }
        if essence == "application/pdf" { return .pdf }
        return fromExtension(name)
    }
}

public struct InlineFileMedia: Equatable, Hashable, Sendable, Identifiable {
    public let target: FileTarget
    public let alt: String?
    public let kind: MediaKind?

    public var id: String { target.canonicalURL }

    public var displayName: String {
        if let alt = alt?.trimmingCharacters(in: .whitespacesAndNewlines),
            !alt.isEmpty, !alt.lowercased().hasPrefix("file://")
        {
            return alt
        }
        return target.fileName
    }

    public init(target: FileTarget, alt: String? = nil, kind: MediaKind? = nil) {
        self.target = target
        self.alt = alt
        self.kind = kind ?? target.mediaKind
    }
}

public struct FileTarget: Equatable, Hashable, Sendable, Identifiable {
    public let path: String
    public let lineStart: Int?
    public let lineEnd: Int?

    public var id: String { canonicalURL }

    public init(path: String, lineStart: Int? = nil, lineEnd: Int? = nil) {
        self.path = path
        self.lineStart = lineStart
        self.lineEnd = lineEnd
    }

    public var fileName: String {
        let trimmed = path.hasSuffix("/") ? String(path.dropLast()) : path
        let name = trimmed.split(separator: "/").last.map(String.init) ?? ""
        return name.isEmpty ? path : name
    }

    public var mediaKind: MediaKind? {
        MediaKind.fromExtension(path)
    }

    public var isMedia: Bool {
        mediaKind != nil
    }

    public var lineBadge: String? {
        switch (lineStart, lineEnd) {
        case (let start?, let end?) where end > start: "L\(start)-L\(end)"
        case (let start?, _): "L\(start)"
        case (nil, _): nil
        }
    }

    public var displayLabel: String {
        switch (lineStart, lineEnd) {
        case (let start?, let end?) where end > start: "\(fileName):\(start)-\(end)"
        case (let start?, _): "\(fileName):\(start)"
        case (nil, _): fileName
        }
    }

    public var canonicalURL: String {
        var encoded = "file://"
        for byte in path.utf8 {
            let safe =
                (byte >= 0x41 && byte <= 0x5A)
                || (byte >= 0x61 && byte <= 0x7A)
                || (byte >= 0x30 && byte <= 0x39)
                || [0x2F, 0x2D, 0x5F, 0x2E, 0x7E, 0x3A, 0x40].contains(byte)
            if safe {
                encoded.append(Character(UnicodeScalar(byte)))
            } else {
                encoded.append(String(format: "%%%02X", byte))
            }
        }
        if let badge = lineBadge {
            encoded += "#\(badge)"
        }
        return encoded
    }

    public func containsLine(_ line: Int) -> Bool {
        switch (lineStart, lineEnd) {
        case (let start?, let end?): line >= start && line <= end
        case (let start?, nil): line == start
        case (nil, _): false
        }
    }

    public static func parse(_ raw: String) -> FileTarget? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard trimmed.lowercased().hasPrefix("file://") else { return nil }
        var rest = String(trimmed.dropFirst(7))
        if rest.lowercased().hasPrefix("localhost/") {
            rest = String(rest.dropFirst(9))
        }
        var fragment: String?
        if let hash = rest.firstIndex(of: "#") {
            fragment = String(rest[rest.index(after: hash)...])
            rest = String(rest[..<hash])
        }
        if let query = rest.firstIndex(of: "?") {
            rest = String(rest[..<query])
        }
        let decoded = rest.removingPercentEncoding ?? rest
        var path = decoded
        var lineRange = fragment.flatMap(parseFragment)
        if lineRange == nil, let colon = parseTrailingLines(path) {
            path = colon.path
            lineRange = (colon.start, colon.end)
        }
        guard !path.isEmpty else { return nil }
        return FileTarget(path: path, lineStart: lineRange?.0, lineEnd: lineRange?.1)
    }

    public static func parse(_ url: URL) -> FileTarget? {
        parse(url.absoluteString)
    }

    private static func parseFragment(_ raw: String) -> (Int, Int?)? {
        let parts = raw.split(separator: "-", maxSplits: 1).map(String.init)
        guard let first = parts.first, let start = parseLineNumber(first) else { return nil }
        if parts.count == 2, let end = parseLineNumber(parts[1]), end >= start {
            return (start, end > start ? end : nil)
        }
        return (start, nil)
    }

    private static func parseTrailingLines(_ path: String) -> (path: String, start: Int, end: Int?)? {
        guard let colon = path.lastIndex(of: ":") else { return nil }
        let suffix = String(path[path.index(after: colon)...])
        guard let range = parseFragment(suffix) else { return nil }
        let prefix = String(path[..<colon])
        guard !prefix.isEmpty else { return nil }
        return (prefix, range.0, range.1)
    }

    private static func parseLineNumber(_ raw: String) -> Int? {
        var digits = raw
        if digits.first == "L" || digits.first == "l" {
            digits.removeFirst()
        }
        guard !digits.isEmpty, digits.allSatisfy(\.isNumber), let value = Int(digits), value > 0
        else { return nil }
        return value
    }
}
