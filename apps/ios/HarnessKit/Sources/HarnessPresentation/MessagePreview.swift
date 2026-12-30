import Foundation
import HarnessProtocol

public enum MessagePreview: Sendable {
    public static let maxPreviewChars = 240
    private static let maxLookaheadChars = 1024
    private static let maxInlineCharsPerLine = 2048
    private static let maxInlineSteps = 4096

    private struct Output {
        var text = ""
        var charCount = 0
        var pendingSpace = false

        var isFull: Bool { charCount >= MessagePreview.maxPreviewChars }

        mutating func push(_ ch: Character) {
            if ch.isWhitespace {
                if !text.isEmpty {
                    pendingSpace = true
                }
                return
            }
            if isFull { return }
            if pendingSpace {
                if charCount + 1 >= MessagePreview.maxPreviewChars {
                    return
                }
                text.append(" ")
                charCount += 1
                pendingSpace = false
            }
            text.append(ch)
            charCount += 1
        }

        mutating func push(_ string: String) {
            for ch in string {
                if isFull { break }
                push(ch)
            }
        }

        mutating func markBreak() {
            if !text.isEmpty {
                pendingSpace = true
            }
        }
    }

    private struct CacheKey: Hashable, Sendable {
        let raw: String
        let attachmentHint: String
    }

    private final class PreviewCache: @unchecked Sendable {
        private let lock = NSLock()
        private let limit = 1024
        private var storage: [CacheKey: String] = [:]

        func get(_ key: CacheKey) -> String? {
            lock.lock()
            defer { lock.unlock() }
            return storage[key]
        }

        func set(_ key: CacheKey, value: String) {
            lock.lock()
            defer { lock.unlock() }
            if storage.count >= limit {
                storage.removeAll(keepingCapacity: true)
            }
            storage[key] = value
        }
    }

    private static let cache = PreviewCache()
    private static let maxCachedBytes = 4096

    /// Format a raw Markdown message into a clean single-line plain preview.
    public static func format(_ raw: String, attachmentHint: String) -> String {
        guard !raw.isEmpty else { return "" }
        let cacheable = raw.utf8.count <= maxCachedBytes
        let key = CacheKey(raw: raw, attachmentHint: attachmentHint)
        if cacheable, let hit = cache.get(key) {
            return hit
        }
        let formatted = formatUncached(raw, attachmentHint: attachmentHint)
        if cacheable {
            cache.set(key, value: formatted)
        }
        return formatted
    }

    private static func formatUncached(_ raw: String, attachmentHint: String) -> String {
        var out = Output()
        var fenceChar: Character?
        var fenceLen = 0

        var lineStart = raw.startIndex
        while lineStart < raw.endIndex && !out.isFull {
            let lineEnd: String.Index
            let nextStart: String.Index
            if let nl = raw[lineStart...].firstIndex(where: { $0 == "\n" || $0 == "\r\n" }) {
                lineEnd = nl
                nextStart = raw.index(after: nl)
            } else {
                lineEnd = raw.endIndex
                nextStart = raw.endIndex
            }
            let rawLine = raw[lineStart..<lineEnd]
            lineStart = nextStart

            let trimmedStart = trimLeadingHorizontalSpace(rawLine)

            if let fc = fenceChar {
                let run = countLeading(trimmedStart, matching: fc)
                if run >= fenceLen
                    && trimmedStart.dropFirst(run).allSatisfy({ $0 == " " || $0 == "\t" })
                {
                    fenceChar = nil
                    fenceLen = 0
                    continue
                }
                if !trimmedStart.isEmpty {
                    pushPlainWithFileURLs(boundedChars(trimmedStart), into: &out)
                    out.markBreak()
                }
                continue
            }

            if let first = trimmedStart.first, first == "`" || first == "~" {
                let run = countLeading(trimmedStart, matching: first)
                let rest = trimmedStart.dropFirst(run)
                if run >= 3 && (first == "~" || !rest.contains("`")) {
                    fenceChar = first
                    fenceLen = run
                    continue
                }
            }

            if trimmedStart.isEmpty {
                out.markBreak()
                continue
            }

            var line = trimmedStart
            while line.first == ">" {
                line = trimLeadingHorizontalSpace(line.dropFirst())
            }
            if line.isEmpty || isThematicBreak(line) || isTableSeparator(line) {
                out.markBreak()
                continue
            }

            let hashes = countLeading(line, matching: "#")
            if hashes >= 1 && hashes <= 6 {
                let after = line.dropFirst(hashes)
                if after.isEmpty || after.first == " " || after.first == "\t" {
                    line = stripClosingATXHashes(trimLeadingHorizontalSpace(after))
                }
            } else if let afterList = stripListMarker(line) {
                line = afterList
                if let afterCheckbox = stripTaskCheckbox(line) {
                    line = afterCheckbox
                }
                let innerHashes = countLeading(line, matching: "#")
                if innerHashes >= 1 && innerHashes <= 6 {
                    let after = line.dropFirst(innerHashes)
                    if after.isEmpty || after.first == " " || after.first == "\t" {
                        line = stripClosingATXHashes(trimLeadingHorizontalSpace(after))
                    }
                }
            }

            if !line.isEmpty {
                formatInline(
                    boundedChars(line), attachmentHint: attachmentHint, into: &out, depth: 0)
                out.markBreak()
            }
        }

        return out.text
    }

    /// Resolve the single-line sidebar preview for a bot: latest non-empty formatted message
    /// (or completion notice, or attachment filename/hint), falling back to the bot's role, then
    /// its project folder.
    public static func botPreview(
        _ bot: Agents.Agent, attachmentHint: String, lang: String = "en"
    ) -> String {
        for msg in bot.messages.reversed() {
            let formatted = format(msg.text, attachmentHint: attachmentHint)
            if !formatted.isEmpty {
                return formatted
            }
            if let notice = msg.agentCompletion {
                return AgentNoticePresentation.sentence(for: notice, lang: lang)
            }
            if let att = msg.attachments.first {
                let name = att.name.trimmingCharacters(in: .whitespacesAndNewlines)
                return name.isEmpty ? attachmentHint : name
            }
        }
        if let role = bot.bot?.role.trimmingCharacters(in: .whitespacesAndNewlines),
            !role.isEmpty
        {
            return role
        }
        return bot.folder
    }

    private static func boundedChars(_ s: Substring) -> [Character] {
        var chars: [Character] = []
        chars.reserveCapacity(min(256, maxInlineCharsPerLine))
        for ch in s {
            chars.append(ch)
            if chars.count >= maxInlineCharsPerLine {
                break
            }
        }
        return chars
    }

    private static func trimLeadingHorizontalSpace(_ s: Substring) -> Substring {
        var idx = s.startIndex
        while idx < s.endIndex && (s[idx] == " " || s[idx] == "\t") {
            idx = s.index(after: idx)
        }
        return s[idx...]
    }

    private static func trimTrailingHorizontalSpace(_ s: Substring) -> Substring {
        var end = s.endIndex
        while end > s.startIndex {
            let prev = s.index(before: end)
            if s[prev] == " " || s[prev] == "\t" {
                end = prev
            } else {
                break
            }
        }
        return s[..<end]
    }

    private static func countLeading(_ s: Substring, matching target: Character) -> Int {
        var count = 0
        for ch in s {
            if ch == target {
                count += 1
            } else {
                break
            }
        }
        return count
    }

    private static func isThematicBreak(_ line: Substring) -> Bool {
        var marker: Character?
        var count = 0
        for ch in line {
            if ch == " " || ch == "\t" { continue }
            if ch == "-" || ch == "*" || ch == "_" {
                if let m = marker, m != ch { return false }
                marker = ch
                count += 1
            } else {
                return false
            }
        }
        return count >= 3
    }

    private static func isTableSeparator(_ line: Substring) -> Bool {
        var hasPipe = false
        var hasDash = false
        for ch in line {
            switch ch {
            case "|": hasPipe = true
            case "-": hasDash = true
            case ":", " ", "\t": break
            default: return false
            }
        }
        return hasPipe && hasDash
    }

    private static func stripClosingATXHashes(_ line: Substring) -> Substring {
        let trimmed = trimTrailingHorizontalSpace(line)
        var end = trimmed.endIndex
        while end > trimmed.startIndex {
            let prev = trimmed.index(before: end)
            if trimmed[prev] == "#" {
                end = prev
            } else {
                break
            }
        }
        if end < trimmed.endIndex {
            let withoutHashes = trimmed[..<end]
            if withoutHashes.isEmpty || withoutHashes.last == " " || withoutHashes.last == "\t" {
                return trimTrailingHorizontalSpace(withoutHashes)
            }
        }
        return trimmed
    }

    private static func stripListMarker(_ line: Substring) -> Substring? {
        guard let first = line.first else { return nil }
        if first == "-" || first == "*" || first == "+" {
            let rest = line.dropFirst()
            if let second = rest.first, second == " " || second == "\t" {
                return trimLeadingHorizontalSpace(rest.dropFirst())
            }
            return nil
        }
        var idx = line.startIndex
        var digits = 0
        while idx < line.endIndex, let ascii = line[idx].asciiValue, ascii >= 0x30 && ascii <= 0x39
        {
            digits += 1
            idx = line.index(after: idx)
        }
        if digits > 0 && digits <= 9 && idx < line.endIndex
            && (line[idx] == "." || line[idx] == ")")
        {
            let afterPunct = line.index(after: idx)
            if afterPunct < line.endIndex
                && (line[afterPunct] == " " || line[afterPunct] == "\t")
            {
                return trimLeadingHorizontalSpace(line[line.index(after: afterPunct)...])
            }
        }
        return nil
    }

    private static func stripTaskCheckbox(_ line: Substring) -> Substring? {
        guard line.count >= 3 else { return nil }
        let i0 = line.startIndex
        let i1 = line.index(after: i0)
        let i2 = line.index(after: i1)
        let i3 = line.index(after: i2)
        if line[i0] == "[" && (line[i1] == " " || line[i1] == "x" || line[i1] == "X")
            && line[i2] == "]"
        {
            let rest = line[i3...]
            if rest.isEmpty || rest.first == " " || rest.first == "\t" {
                return trimLeadingHorizontalSpace(rest)
            }
        }
        return nil
    }

    private static func isAlphanumeric(_ ch: Character) -> Bool {
        ch.isLetter || ch.isNumber
    }

    private static func isEscapablePunctuation(_ ch: Character) -> Bool {
        switch ch {
        case "\\", "*", "_", "`", "[", "]", "(", ")", "#", "+", "-", ".", "!", ">", "~", "|":
            return true
        default:
            return false
        }
    }

    private static func matchesFileScheme(_ chars: [Character], at start: Int) -> Bool {
        guard start + 7 <= chars.count else { return false }
        let expected: [UInt8] = [0x66, 0x69, 0x6C, 0x65, 0x3A, 0x2F, 0x2F]  // "file://"
        for offset in 0..<7 {
            guard let ascii = chars[start + offset].asciiValue else { return false }
            let lowered = (ascii >= 0x41 && ascii <= 0x5A) ? ascii + 32 : ascii
            if lowered != expected[offset] { return false }
        }
        return true
    }

    private static func scanFileURLEnd(_ chars: [Character], from start: Int) -> Int {
        var end = start
        while end < chars.count {
            let ch = chars[end]
            if ch.isWhitespace || ch == ")" || ch == "]" || ch == ">" || ch == "\"" || ch == "'"
                || ch == "`"
            {
                break
            }
            end += 1
        }
        while end > start + 7 {
            let last = chars[end - 1]
            if last == "." || last == "," || last == ";" || last == ":" || last == "!"
                || last == "?"
            {
                end -= 1
            } else {
                break
            }
        }
        return end
    }

    private static func fileURLBasename(_ url: String) -> String {
        var rest = url.dropFirst(7)
        if rest.prefix(10).lowercased() == "localhost/" {
            rest = rest.dropFirst(9)
        }
        if let hash = rest.firstIndex(of: "#") {
            rest = rest[..<hash]
        }
        if let query = rest.firstIndex(of: "?") {
            rest = rest[..<query]
        }
        while rest.last == "/" || rest.last == "\\" {
            rest = rest.dropLast()
        }
        let rawBase: Substring
        if let last = rest.split(whereSeparator: { $0 == "/" || $0 == "\\" }).last, !last.isEmpty {
            rawBase = last
        } else {
            rawBase = rest.isEmpty ? "/"[...] : rest
        }
        let decoded = String(rawBase).removingPercentEncoding ?? String(rawBase)
        var trimmed = decoded[...]
        while trimmed.last == "/" || trimmed.last == "\\" {
            trimmed = trimmed.dropLast()
        }
        if let last = trimmed.split(whereSeparator: { $0 == "/" || $0 == "\\" }).last,
            !last.isEmpty
        {
            return String(last)
        }
        return trimmed.isEmpty ? "/" : String(trimmed)
    }

    private static func pushPlainWithFileURLs(_ chars: [Character], into out: inout Output) {
        var i = 0
        while i < chars.count && !out.isFull {
            let prevAlnum = i > 0 && isAlphanumeric(chars[i - 1])
            if !prevAlnum && matchesFileScheme(chars, at: i) {
                let end = scanFileURLEnd(chars, from: i)
                if end > i + 7 {
                    let base = fileURLBasename(String(chars[i..<end]))
                    out.push(base)
                    i = end
                    continue
                }
            }
            out.push(chars[i])
            i += 1
        }
    }

    private static func findClosingBackticks(
        _ chars: [Character], from start: Int, count: Int, limit: Int? = nil
    ) -> Int? {
        let endLimit = min(limit ?? chars.count, start + maxLookaheadChars)
        var i = start
        while i < endLimit {
            if chars[i] == "`" {
                var run = 0
                while i + run < endLimit && chars[i + run] == "`" {
                    run += 1
                }
                if run == count {
                    return i
                }
                i += run
            } else {
                i += 1
            }
        }
        return nil
    }

    private static func parseBracketLink(_ chars: [Character], from start: Int)
        -> (label: [Character], nextIndex: Int)?
    {
        guard start < chars.count && chars[start] == "[" else { return nil }
        let limit = min(chars.count, start + maxLookaheadChars)
        var i = start + 1
        var bracketDepth = 1
        var closeBracket: Int?
        while i < limit {
            let ch = chars[i]
            if ch == "\\" && i + 1 < limit {
                i += 2
            } else if ch == "`" {
                var n = 0
                while i + n < limit && chars[i + n] == "`" { n += 1 }
                i += n
                if let close = findClosingBackticks(chars, from: i, count: n, limit: limit) {
                    i = close + n
                }
            } else if ch == "[" {
                bracketDepth += 1
                i += 1
            } else if ch == "]" {
                bracketDepth -= 1
                if bracketDepth == 0 {
                    closeBracket = i
                    break
                }
                i += 1
            } else {
                i += 1
            }
        }
        guard let close = closeBracket, close + 1 < chars.count && chars[close + 1] == "(" else {
            return nil
        }
        let parenLimit = min(chars.count, close + 2 + maxLookaheadChars)
        var j = close + 2
        var parenDepth = 1
        while j < parenLimit {
            let ch = chars[j]
            if ch == "\\" && j + 1 < parenLimit {
                j += 2
            } else if ch == "(" {
                parenDepth += 1
                j += 1
            } else if ch == ")" {
                parenDepth -= 1
                if parenDepth == 0 {
                    return (Array(chars[(start + 1)..<close]), j + 1)
                }
                j += 1
            } else {
                j += 1
            }
        }
        return nil
    }

    private static func formatInline(
        _ chars: [Character],
        attachmentHint: String,
        into out: inout Output,
        depth: Int
    ) {
        var i = 0
        var steps = 0
        while i < chars.count && !out.isFull && steps < maxInlineSteps {
            steps += 1
            let ch = chars[i]
            if ch == "\\" && i + 1 < chars.count && isEscapablePunctuation(chars[i + 1]) {
                out.push(chars[i + 1])
                i += 2
            } else if ch == "`" {
                var n = 0
                while i + n < chars.count && chars[i + n] == "`" { n += 1 }
                if let close = findClosingBackticks(chars, from: i + n, count: n) {
                    var innerStart = i + n
                    var innerEnd = close
                    if innerEnd - innerStart >= 2
                        && chars[innerStart] == " "
                        && chars[innerEnd - 1] == " "
                        && !chars[innerStart..<innerEnd].allSatisfy({ $0 == " " })
                    {
                        innerStart += 1
                        innerEnd -= 1
                    }
                    pushPlainWithFileURLs(Array(chars[innerStart..<innerEnd]), into: &out)
                    i = close + n
                } else {
                    i += n
                }
            } else if ch == "!" && i + 1 < chars.count && chars[i + 1] == "[" {
                if let parsed = parseBracketLink(chars, from: i + 1) {
                    var altOut = Output()
                    if depth < 4 {
                        formatInline(
                            parsed.label, attachmentHint: attachmentHint, into: &altOut,
                            depth: depth + 1)
                    } else {
                        pushPlainWithFileURLs(parsed.label, into: &altOut)
                    }
                    out.push(altOut.text.isEmpty ? attachmentHint : altOut.text)
                    i = parsed.nextIndex
                } else {
                    out.push("!")
                    i += 1
                }
            } else if ch == "[" {
                if let parsed = parseBracketLink(chars, from: i) {
                    if depth < 4 {
                        formatInline(
                            parsed.label, attachmentHint: attachmentHint, into: &out,
                            depth: depth + 1)
                    } else {
                        pushPlainWithFileURLs(parsed.label, into: &out)
                    }
                    i = parsed.nextIndex
                } else {
                    out.push("[")
                    i += 1
                }
            } else if ch == "~" && i + 1 < chars.count && chars[i + 1] == "~" {
                var run = 0
                while i + run < chars.count && chars[i + run] == "~" { run += 1 }
                i += run
            } else if ch == "*" {
                var run = 0
                while i + run < chars.count && chars[i + run] == "*" { run += 1 }
                if run == 1 {
                    let prevWS = i == 0 || chars[i - 1].isWhitespace
                    let nextWS = i + 1 >= chars.count || chars[i + 1].isWhitespace
                    if prevWS && nextWS {
                        out.push("*")
                    }
                }
                i += run
            } else if ch == "_" {
                var run = 0
                while i + run < chars.count && chars[i + run] == "_" { run += 1 }
                let prev = i > 0 ? chars[i - 1] : nil
                let next = i + run < chars.count ? chars[i + run] : nil
                let intraword =
                    (prev.map(isAlphanumeric) ?? false) && (next.map(isAlphanumeric) ?? false)
                let isolated =
                    run == 1 && (prev?.isWhitespace ?? true) && (next?.isWhitespace ?? true)
                if intraword || isolated {
                    for _ in 0..<run { out.push("_") }
                }
                i += run
            } else if (ch == "f" || ch == "F")
                && !(i > 0 && isAlphanumeric(chars[i - 1]))
                && matchesFileScheme(chars, at: i)
            {
                let end = scanFileURLEnd(chars, from: i)
                if end > i + 7 {
                    out.push(fileURLBasename(String(chars[i..<end])))
                    i = end
                } else {
                    out.push(ch)
                    i += 1
                }
            } else {
                out.push(ch)
                i += 1
            }
        }
    }
}
