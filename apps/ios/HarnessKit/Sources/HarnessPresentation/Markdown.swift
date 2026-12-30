import Foundation

public enum Markdown {
    public enum Alignment: Equatable, Sendable {
        case leading, center, trailing
    }

    public struct Style: Equatable, Sendable {
        public var isBold = false
        public var isItalic = false
        public var isCode = false
        public var link: URL?
        public var isImage = false
        public var isStrike = false
    }

    public struct Run: Equatable, Sendable {
        public let text: String
        public let style: Style
    }

    public enum Block: Equatable, Sendable {
        case paragraph([Run])
        case heading([Run])
        case item(marker: String, depth: Int, [Run])
        case task(checked: Bool, depth: Int, [Run])
        case code(language: String?, String)
        case quote([Block])
        case rule
        case table(align: [Alignment], head: [[Run]], rows: [[[Run]]])
        case media([InlineFileMedia])
    }

    private struct PendingItem {
        var marker: String
        var depth: Int
        var checked: Bool?
        var lines: [String]
        var end: Int
    }

    private final class BoundedCache<Key: Hashable & Sendable, Value: Sendable>: @unchecked Sendable {
        private let lock = NSLock()
        private let limit: Int
        private var storage: [Key: Value] = [:]

        init(limit: Int) {
            self.limit = limit
        }

        func get(_ key: Key) -> Value? {
            lock.lock()
            defer { lock.unlock() }
            return storage[key]
        }

        func set(_ key: Key, value: Value) {
            lock.lock()
            defer { lock.unlock() }
            if storage.count >= limit {
                storage.removeAll(keepingCapacity: true)
            }
            storage[key] = value
        }
    }

    private static let blocksCache = BoundedCache<String, [Block]>(limit: 512)
    private static let plainCache = BoundedCache<String, String>(limit: 512)
    private static let maxCachedBytes = 16_384

    public static func blocks(_ source: String, isArriving: Bool = false) -> [Block] {
        let cacheable = !isArriving && source.utf8.count <= maxCachedBytes
        if cacheable, let hit = blocksCache.get(source) {
            return hit
        }
        var endedWithNewline = source.last?.isNewline ?? false
        var lines = source.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline)
            .map { String($0) }
        if isArriving, let last = lines.last, last.isEmpty || isUnfinishedMark(last) {
            if !last.isEmpty { endedWithNewline = true }
            lines.removeLast()
        }
        if isArriving {
            lines = holdPendingTable(lines, endedWithNewline: endedWithNewline)
        }
        let parsed = parseLines(lines, isArriving: isArriving)
        if cacheable {
            blocksCache.set(source, value: parsed)
        }
        return parsed
    }

    public static func plain(_ source: String) -> String {
        let cacheable = source.utf8.count <= maxCachedBytes
        if cacheable, let hit = plainCache.get(source) {
            return hit
        }
        let result = plainLines(blocks(source)).joined(separator: "\n")
        if cacheable {
            plainCache.set(source, value: result)
        }
        return result
    }

    private static func plainLines(_ blocks: [Block]) -> [String] {
        blocks.flatMap { block -> [String] in
            switch block {
            case .paragraph(let runs), .heading(let runs):
                return [runs.map(\.text).joined()]
            case .item(let marker, _, let runs):
                return [marker + " " + runs.map(\.text).joined()]
            case .task(_, _, let runs):
                return ["• " + runs.map(\.text).joined()]
            case .code(_, let code):
                return code.isEmpty ? [] : [code]
            case .quote(let inner):
                return plainLines(inner)
            case .rule:
                return []
            case .table(_, let head, let rows):
                let row = { (cells: [[Run]]) in
                    cells.map { $0.map(\.text).joined() }.joined(separator: "\t")
                }
                return [row(head)] + rows.map(row)
            case .media(let items):
                return items.map(\.displayName)
            }
        }
    }

    private static func isUnfinishedMark(_ line: String) -> Bool {
        let mark = /\s*([-*+_]+|#{1,6}|\d{1,3}[.)]|`{1,2}|`{3,}[^`\s]*|~{1,2}|~{3,}[^~\s]*|>+|\|+)\s*/
        if line.wholeMatch(of: mark) != nil { return true }
        var probe = line.trimmingCharacters(in: .whitespaces)
        while probe.first == ">" {
            probe = String(probe.dropFirst()).trimmingCharacters(in: .whitespaces)
        }
        let bareTask = /[-*+]\s+\[[ xX~]?\]?/
        return probe.wholeMatch(of: bareTask) != nil
    }

    private static func isPipeStart(_ trimmed: String) -> Bool {
        trimmed.first == "|"
    }

    private static func holdPendingTable(_ lines: [String], endedWithNewline: Bool) -> [String] {
        guard let last = lines.last else { return lines }
        let trimmed = last.trimmingCharacters(in: .whitespaces)
        guard !trimmed.isEmpty else { return lines }
        if isPipeStart(trimmed) {
            var start = lines.count - 1
            while start > 0,
                isPipeStart(lines[start - 1].trimmingCharacters(in: .whitespaces))
            {
                start -= 1
            }
            let group = Array(lines[start...])
            if group.count >= 2,
                delimiterAlign(headLine: group[0], delimLine: group[1]) != nil
            {
                if group.count == 2, !endedWithNewline { return Array(lines[..<start]) }
                return lines
            }
            return Array(lines[..<start])
        }
        if lines.count >= 2 {
            let above = lines[lines.count - 2]
            let aboveTrimmed = above.trimmingCharacters(in: .whitespaces)
            if isPipeStart(aboveTrimmed), trimmed.contains("|"),
                trimmed.allSatisfy({ "|:- \t".contains($0) })
            {
                let valid = delimiterAlign(headLine: above, delimLine: last) != nil
                if !valid || !endedWithNewline {
                    return Array(lines[..<(lines.count - 2)])
                }
            }
        }
        return lines
    }

    private static func parseLines(_ lines: [String], isArriving: Bool) -> [Block] {
        var blocks: [Block] = []
        var i = 0
        while i < lines.count {
            let line = lines[i]
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.isEmpty {
                i += 1
                continue
            }
            if let fence = fenceOpen(line) {
                var code: [String] = []
                var j = i + 1
                while j < lines.count {
                    if isFenceClose(lines[j], mark: fence.mark) {
                        j += 1
                        break
                    }
                    code.append(dropIndent(lines[j], fence.indent))
                    j += 1
                }
                while code.last?.allSatisfy(\.isWhitespace) == true { code.removeLast() }
                if !code.isEmpty || fence.language != nil {
                    blocks.append(
                        .code(language: fence.language, code.joined(separator: "\n")))
                }
                i = j
                continue
            }
            if isQuoteLine(line) {
                var inner: [String] = []
                var j = i
                while j < lines.count {
                    if isQuoteLine(lines[j]) {
                        inner.append(stripQuote(lines[j]))
                        j += 1
                        continue
                    }
                    let next = lines[j]
                    let trimmedNext = next.trimmingCharacters(in: .whitespaces)
                    let hasText =
                        inner.last.map { !$0.trimmingCharacters(in: .whitespaces).isEmpty } ?? false
                    let continues =
                        !trimmedNext.isEmpty && hasText
                        && fenceOpen(next) == nil && headingText(next) == nil
                        && !isRuleLine(next) && itemStart(next) == nil
                    guard continues else { break }
                    inner.append(next)
                    j += 1
                }
                let innerBlocks = Markdown.blocks(
                    inner.joined(separator: "\n"), isArriving: isArriving && j >= lines.count)
                if !innerBlocks.isEmpty { blocks.append(.quote(innerBlocks)) }
                i = j
                continue
            }
            if let heading = headingText(line) {
                let open = isArriving && i == lines.count - 1
                blocks.append(.heading(runs(heading, isOpen: open)))
                i += 1
                continue
            }
            if isRuleLine(line) {
                blocks.append(.rule)
                i += 1
                continue
            }
            if let table = parseTable(lines, at: i, isArriving: isArriving) {
                blocks.append(table.block)
                i = table.next
                continue
            }
            if itemStart(line) != nil, !isRuleLine(line) {
                let list = parseList(lines, at: i, isArriving: isArriving)
                blocks.append(contentsOf: list.blocks)
                i = list.next
                continue
            }
            if let indented = parseIndentedCode(lines, at: i) {
                blocks.append(indented.block)
                i = indented.next
                continue
            }
            if let standalone = standaloneImages(in: line, isArriving: isArriving && i == lines.count - 1) {
                if case .media(var prev) = blocks.last {
                    for item in standalone where !prev.contains(where: { $0.dedupeKey == item.dedupeKey }) {
                        prev.append(item)
                    }
                    blocks[blocks.count - 1] = .media(prev)
                } else {
                    blocks.append(.media(standalone))
                }
                i += 1
                continue
            }
            let parsed = parseParagraph(lines, at: i, isArriving: isArriving)
            blocks.append(contentsOf: parsed.blocks)
            i = parsed.next
        }
        return appendInlineMediaBlocks(blocks)
    }

    private static func stripIndentedCodePrefix(_ line: String) -> String? {
        if line.hasPrefix("    ") {
            return String(line.dropFirst(4))
        }
        if line.hasPrefix("\t") {
            return String(line.dropFirst(1))
        }
        return nil
    }

    private static func parseIndentedCode(
        _ lines: [String], at start: Int
    ) -> (block: Block, next: Int)? {
        guard stripIndentedCodePrefix(lines[start]) != nil else { return nil }
        var code: [String] = []
        var j = start
        while j < lines.count {
            if let stripped = stripIndentedCodePrefix(lines[j]) {
                code.append(stripped)
                j += 1
            } else if lines[j].trimmingCharacters(in: .whitespaces).isEmpty {
                code.append("")
                j += 1
            } else {
                break
            }
        }
        while code.last?.allSatisfy(\.isWhitespace) == true { code.removeLast() }
        guard !code.isEmpty else { return nil }
        return (.code(language: nil, code.joined(separator: "\n")), j)
    }

    private static func standaloneImages(in line: String, isArriving: Bool) -> [InlineFileMedia]? {
        guard !isArriving else { return nil }
        if line.hasPrefix("    ") || line.hasPrefix("\t") { return nil }
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        guard trimmed.hasPrefix("![") else { return nil }
        let chars = Array(trimmed)
        var cursor = 0
        var items: [InlineFileMedia] = []
        while cursor < chars.count {
            while cursor < chars.count, chars[cursor].isWhitespace { cursor += 1 }
            guard cursor < chars.count else { break }
            guard chars[cursor] == "!", cursor + 1 < chars.count, chars[cursor + 1] == "[" else {
                return nil
            }
            guard let ref = parseImageAt(chars, start: cursor) else { return nil }
            if !items.contains(where: { $0.dedupeKey == ref.media.dedupeKey }) {
                items.append(ref.media)
            }
            cursor = ref.end
        }
        return items.isEmpty ? nil : items
    }

    private static func parseImageAt(
        _ chars: [Character], start: Int
    ) -> (media: InlineFileMedia, end: Int)? {
        guard start + 1 < chars.count, chars[start] == "!", chars[start + 1] == "[" else {
            return nil
        }
        var i = start + 2
        var depth = 0
        var bracketEnd: Int?
        while i < chars.count {
            if chars[i] == "\\" {
                i += 2
                continue
            }
            if chars[i] == "[" { depth += 1 }
            else if chars[i] == "]" {
                if depth == 0 {
                    bracketEnd = i
                    break
                }
                depth -= 1
            }
            i += 1
        }
        guard let bracket = bracketEnd, bracket + 1 < chars.count, chars[bracket + 1] == "(" else {
            return nil
        }
        var j = bracket + 2
        var parens = 0
        var closeEnd: Int?
        while j < chars.count {
            if chars[j] == "(" { parens += 1 }
            else if chars[j] == ")" {
                if parens == 0 {
                    closeEnd = j
                    break
                }
                parens -= 1
            }
            j += 1
        }
        guard let close = closeEnd else { return nil }
        let rawInner = String(chars[(bracket + 2)..<close])
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let unwrapped = extractMarkdownTarget(rawInner)
        let altRaw = String(chars[(start + 2)..<bracket]).trimmingCharacters(in: .whitespaces)
        let alt = altRaw.isEmpty ? nil : altRaw
        if let target = FileTarget.parse(unwrapped) {
            return (InlineFileMedia(target: target, alt: alt, kind: target.mediaKind), close + 1)
        }
        if let remoteURL = InlineFileMedia.parseRemoteImageURL(unwrapped) {
            return (InlineFileMedia(remoteURL: remoteURL, alt: alt), close + 1)
        }
        if let target = InlineFileMedia.parseLocalMediaPath(unwrapped) {
            return (InlineFileMedia(target: target, alt: alt, kind: target.mediaKind), close + 1)
        }
        return nil
    }

    private static func appendInlineMediaBlocks(_ blocks: [Block]) -> [Block] {
        var seen: Set<String> = []
        collectSeenMedia(blocks, into: &seen)
        return appendInlineMediaBlocks(blocks, seen: &seen)
    }

    private static func collectSeenMedia(_ blocks: [Block], into seen: inout Set<String>) {
        for block in blocks {
            switch block {
            case .media(let items):
                for item in items { seen.insert(item.dedupeKey) }
            case .quote(let inner):
                collectSeenMedia(inner, into: &seen)
            default:
                break
            }
        }
    }

    private static func appendInlineMediaBlocks(
        _ blocks: [Block], seen: inout Set<String>
    ) -> [Block] {
        var out: [Block] = []
        for block in blocks {
            if case .quote(let inner) = block {
                out.append(.quote(appendInlineMediaBlocks(inner, seen: &seen)))
                continue
            }
            out.append(block)
            let runs: [Run] =
                switch block {
                case .paragraph(let r), .heading(let r), .item(_, _, let r), .task(_, _, let r): r
                default: []
                }
            var attached: [InlineFileMedia] = []
            for run in runs {
                guard let link = run.style.link else { continue }
                if let target = FileTarget.parse(link), let kind = target.mediaKind {
                    guard !seen.contains(target.path) else { continue }
                    seen.insert(target.path)
                    let alt = run.text == target.displayLabel ? nil : run.text
                    attached.append(InlineFileMedia(target: target, alt: alt, kind: kind))
                } else if run.style.isImage,
                    let remoteURL = InlineFileMedia.parseRemoteImageURL(link.absoluteString)
                {
                    let key = remoteURL.absoluteString
                    guard !seen.contains(key) else { continue }
                    seen.insert(key)
                    let defaultLabel = InlineFileMedia.remoteLabel(for: remoteURL)
                    let alt = run.text == defaultLabel ? nil : run.text
                    attached.append(InlineFileMedia(remoteURL: remoteURL, alt: alt))
                }
            }
            if !attached.isEmpty {
                out.append(.media(attached))
            }
        }
        return out
    }

    private static func parseParagraph(
        _ lines: [String], at start: Int, isArriving: Bool
    ) -> (blocks: [Block], next: Int) {
        var para: [String] = [lines[start]]
        var j = start + 1
        while j < lines.count {
            let next = lines[j]
            let trimmed = next.trimmingCharacters(in: .whitespaces)
            if trimmed.isEmpty { break }
            if let header = para.last, containsUnescapedPipe(header),
                delimiterAlign(headLine: header, delimLine: next) != nil
            {
                para.removeLast()
                var out: [Block] = []
                if !para.isEmpty {
                    out.append(.paragraph(runs(para.joined(separator: "\n"), isOpen: false)))
                }
                let virtual = [header, next] + Array(lines[(j + 1)...])
                if let table = parseTable(
                    virtual, at: 0, isArriving: isArriving && j + 1 >= lines.count)
                {
                    out.append(table.block)
                    return (out, j + table.next - 1)
                }
                para.append(header)
            }
            if fenceOpen(next) != nil || isQuoteLine(next) || headingText(next) != nil { break }
            if standaloneImages(in: next, isArriving: false) != nil { break }
            if isRuleLine(next) {
                if isSetextUnderline(next), !para.isEmpty {
                    para.append(next)
                    j += 1
                    continue
                }
                break
            }
            if let item = itemStart(next), allowsInterrupt(marker: item.marker) { break }
            para.append(next)
            j += 1
        }
        let open = isArriving && j >= lines.count
        return ([.paragraph(runs(para.joined(separator: "\n"), isOpen: open))], j)
    }

    private static func parseList(
        _ lines: [String], at start: Int, isArriving: Bool
    ) -> (blocks: [Block], next: Int) {
        var blocks: [Block] = []
        var indents: [Int] = []
        var current: PendingItem?
        var i = start
        while i < lines.count {
            let line = lines[i]
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.isEmpty {
                if let item = current {
                    appendItem(item, open: false, to: &blocks)
                    current = nil
                }
                if let next = nextNonBlank(lines, from: i + 1),
                    itemStart(lines[next]) != nil, !isRuleLine(lines[next])
                {
                    i = next
                    continue
                }
                return (blocks, i)
            }
            if let match = itemStart(line), !isRuleLine(line) {
                if let item = current {
                    appendItem(item, open: false, to: &blocks)
                    current = nil
                }
                let width = indentWidth(match.indent)
                while let last = indents.last, width < last { indents.removeLast() }
                if indents.last != width { indents.append(width) }
                let depth = max(0, indents.count - 1)
                let ordered = match.marker.first?.isNumber ?? false
                let marker = ordered ? match.marker : "•"
                var text = match.text
                var checked: Bool?
                if !ordered, let task = stripTaskMarker(text) {
                    checked = task.checked
                    text = task.rest
                }
                current = PendingItem(
                    marker: marker, depth: depth, checked: checked, lines: [text], end: i)
                i += 1
                continue
            }
            if let item = current, let lead = line.first, lead.isWhitespace {
                var updated = item
                updated.lines.append(trimmed)
                updated.end = i
                current = updated
                i += 1
                continue
            }
            if let item = current {
                appendItem(item, open: false, to: &blocks)
                current = nil
            }
            return (blocks, i)
        }
        if let item = current {
            appendItem(item, open: isArriving, to: &blocks)
        }
        return (blocks, i)
    }

    private static func appendItem(_ item: PendingItem, open: Bool, to blocks: inout [Block]) {
        let text = item.lines.joined(separator: "\n")
        let styled = runs(text, isOpen: open)
        if let checked = item.checked {
            blocks.append(.task(checked: checked, depth: item.depth, styled))
        } else {
            blocks.append(.item(marker: item.marker, depth: item.depth, styled))
        }
    }

    private static func nextNonBlank(_ lines: [String], from index: Int) -> Int? {
        var i = index
        while i < lines.count {
            if !lines[i].trimmingCharacters(in: .whitespaces).isEmpty { return i }
            i += 1
        }
        return nil
    }

    private static func itemStart(
        _ line: String
    ) -> (indent: String, marker: String, text: String)? {
        let itemLine = /(\s*)([-*+]|\d{1,9}[.)])\s+(\S.*)/
        guard let match = line.wholeMatch(of: itemLine) else { return nil }
        return (String(match.1), String(match.2), String(match.3))
    }

    private static func allowsInterrupt(marker: String) -> Bool {
        guard marker.first?.isNumber == true else { return true }
        return marker == "1." || marker == "1)"
    }

    private static func indentWidth(_ indent: String) -> Int {
        indent.reduce(0) { $0 + ($1 == "\t" ? 4 : 1) }
    }

    private static func stripTaskMarker(_ text: String) -> (checked: Bool, rest: String)? {
        let chars = Array(text)
        guard chars.count >= 3, chars[0] == "[", chars[2] == "]" else { return nil }
        let inner = chars[1]
        guard inner == " " || inner == "x" || inner == "X" || inner == "~" else { return nil }
        if chars.count > 3 {
            guard chars[3].isWhitespace else { return nil }
            let rest = String(chars[4...])
            return (inner == "x" || inner == "X", rest)
        }
        return (inner == "x" || inner == "X", "")
    }

    private static func fenceOpen(
        _ line: String
    ) -> (mark: String, indent: Int, language: String?)? {
        let fenceLine = /(\s*)(`{3,}|~{3,})[^`]*/
        guard let match = line.wholeMatch(of: fenceLine) else { return nil }
        let mark = String(match.2)
        let indent = match.1.count
        let rest = String(line.dropFirst(indent + mark.count))
        let info = rest.trimmingCharacters(in: .whitespaces)
        let language = info.split(whereSeparator: { $0.isWhitespace || $0 == "," })
            .first.map(String.init)
        return (mark, indent, language.flatMap { $0.isEmpty ? nil : $0 })
    }

    private static func isFenceClose(_ line: String, mark: String) -> Bool {
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        guard let first = trimmed.first, let markFirst = mark.first, first == markFirst else {
            return false
        }
        return trimmed.count >= mark.count && trimmed.allSatisfy { $0 == markFirst }
    }

    private static func headingText(_ line: String) -> String? {
        let headingLine = /\s{0,3}#{1,6}\s+(.*?)(\s+#+)?\s*/
        guard let match = line.wholeMatch(of: headingLine) else { return nil }
        let text = String(match.1)
        return text.isEmpty ? nil : text
    }

    private static func isQuoteLine(_ line: String) -> Bool {
        line.drop(while: { $0 == " " || $0 == "\t" }).first == ">"
    }

    private static func stripQuote(_ line: String) -> String {
        var chars = Array(line.drop(while: { $0 == " " || $0 == "\t" }))
        guard chars.first == ">" else { return line }
        chars.removeFirst()
        if chars.first == " " { chars.removeFirst() }
        return String(chars)
    }

    private static func isRuleLine(_ line: String) -> Bool {
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        guard let first = trimmed.first, first == "-" || first == "*" || first == "_" else {
            return false
        }
        var count = 0
        for c in trimmed {
            if c == first {
                count += 1
            } else if c == " " || c == "\t" {
                continue
            } else {
                return false
            }
        }
        return count >= 3
    }

    private static func isSetextUnderline(_ line: String) -> Bool {
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        guard let first = trimmed.first, first == "-" || first == "=" else { return false }
        return trimmed.allSatisfy { $0 == first }
    }

    private static func containsUnescapedPipe(_ line: String) -> Bool {
        let chars = Array(line)
        var i = 0
        while i < chars.count {
            if chars[i] == "\\", i + 1 < chars.count, chars[i + 1] == "|" {
                i += 2
                continue
            }
            if chars[i] == "|" { return true }
            i += 1
        }
        return false
    }

    private static func splitTableRow(_ line: String) -> [String] {
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        let chars = Array(trimmed)
        var cells: [String] = []
        var current = ""
        var i = chars.first == "|" ? 1 : 0
        var lastWasSeparator = false
        while i < chars.count {
            let c = chars[i]
            if c == "\\", i + 1 < chars.count, chars[i + 1] == "|" {
                current.append("|")
                i += 2
                lastWasSeparator = false
            } else if c == "|" {
                cells.append(current.trimmingCharacters(in: .whitespaces))
                current = ""
                i += 1
                lastWasSeparator = true
            } else {
                current.append(c)
                i += 1
                lastWasSeparator = false
            }
        }
        if !lastWasSeparator || cells.isEmpty {
            cells.append(current.trimmingCharacters(in: .whitespaces))
        }
        return cells
    }

    private static func delimiterAlign(
        headLine: String, delimLine: String
    ) -> [Alignment]? {
        guard containsUnescapedPipe(headLine) || containsUnescapedPipe(delimLine) else {
            return nil
        }
        let trimmed = delimLine.trimmingCharacters(in: .whitespaces)
        guard !trimmed.isEmpty else { return nil }
        guard trimmed.allSatisfy({ "|:- \t".contains($0) }) else { return nil }
        let cells = splitTableRow(delimLine)
        guard !cells.isEmpty else { return nil }
        var align: [Alignment] = []
        for cell in cells {
            let chars = Array(cell)
            guard !chars.isEmpty else { return nil }
            var i = 0
            var left = false
            var right = false
            if chars[i] == ":" {
                left = true
                i += 1
            }
            guard i < chars.count else { return nil }
            var dashes = 0
            while i < chars.count, chars[i] == "-" {
                dashes += 1
                i += 1
            }
            guard dashes > 0 else { return nil }
            if i < chars.count, chars[i] == ":" {
                right = true
                i += 1
            }
            guard i == chars.count else { return nil }
            align.append(left && right ? .center : right ? .trailing : .leading)
        }
        let headCells = splitTableRow(headLine)
        guard !headCells.isEmpty, headCells.count == align.count else { return nil }
        return align
    }

    private static func parseTable(
        _ lines: [String], at start: Int, isArriving: Bool
    ) -> (block: Block, next: Int)? {
        guard start + 1 < lines.count else { return nil }
        let headLine = lines[start]
        let delimLine = lines[start + 1]
        guard let align = delimiterAlign(headLine: headLine, delimLine: delimLine) else {
            return nil
        }
        let headCells = splitTableRow(headLine)
        guard !headCells.isEmpty else { return nil }
        let headOpen = isArriving && start + 1 >= lines.count - 1
        let head = headCells.map { runs($0, isOpen: headOpen) }
        var rows: [[[Run]]] = []
        var j = start + 2
        while j < lines.count {
            let line = lines[j]
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.isEmpty { break }
            if isQuoteLine(line) || fenceOpen(line) != nil || headingText(line) != nil
                || isRuleLine(line)
            {
                break
            }
            if !containsUnescapedPipe(line) { break }
            let cells = splitTableRow(line)
            let rowOpen = isArriving && j == lines.count - 1
            rows.append(cells.map { runs($0, isOpen: rowOpen) })
            j += 1
        }
        return (.table(align: align, head: head, rows: rows), j)
    }

    private static func runs(_ text: String, isOpen: Bool = false) -> [Run] {
        var characters = Array(text)
        if isOpen {
            while let last = characters.last, "\\*_`~".contains(last) { characters.removeLast() }
        }
        return RunReader(characters, isOpen: isOpen).runs(in: characters.indices, .init())
    }
}

private struct RunReader {
    private let text: [Character]
    private let isOpen: Bool

    init(_ text: [Character], isOpen: Bool) { (self.text, self.isOpen) = (text, isOpen) }

    func runs(in range: Range<Int>, _ style: Markdown.Style) -> [Markdown.Run] {
        var runs: [Markdown.Run] = []
        var plain = ""
        var index = range.lowerBound
        func keepPlain() {
            if !plain.isEmpty { runs.append(.init(text: plain, style: style)) }
            plain = ""
        }
        while index < range.upperBound {
            if text[index] == "\\", index + 1 < range.upperBound,
                "\\*_`[]~|#".contains(text[index + 1])
            {
                plain.append(text[index + 1])
                index += 2
            } else if let piece = piece(at: index, in: range, style) {
                keepPlain()
                runs += piece.runs
                index = piece.end
            } else {
                let end = plainEnd(at: index, in: range)
                plain += String(text[index..<end])
                index = end
            }
        }
        keepPlain()
        return runs
    }

    private func piece(
        at index: Int, in range: Range<Int>, _ style: Markdown.Style
    ) -> (runs: [Markdown.Run], end: Int)? {
        guard "`*_[h~w<fF!".contains(text[index]) else { return nil }
        let isUnfinished = isOpen && range.upperBound == text.count
        let start = index + length(at: index, in: range)
        var style = style
        switch text[index] {
        case "!" where style.link == nil:
            guard index + 1 < range.upperBound, text[index + 1] == "[",
                let imgLink = linkAllowingEmptyLabel(at: index + 1, in: range),
                let url = imgLink.url
            else { return nil }
            let rawAlt = String(text[imgLink.label]).trimmingCharacters(in: .whitespaces)
            let lowerAlt = rawAlt.lowercased()
            if let fileTarget = FileTarget.parse(url) {
                style.link = url
                style.isImage = true
                let label =
                    (!rawAlt.isEmpty && !lowerAlt.hasPrefix("file://"))
                    ? rawAlt : fileTarget.displayLabel
                return ([.init(text: label, style: style)], imgLink.end)
            }
            if let remoteURL = InlineFileMedia.parseRemoteImageURL(url.absoluteString) {
                style.link = remoteURL
                style.isImage = true
                let label =
                    (!rawAlt.isEmpty && !lowerAlt.hasPrefix("http://")
                        && !lowerAlt.hasPrefix("https://"))
                    ? rawAlt : InlineFileMedia.remoteLabel(for: remoteURL)
                return ([.init(text: label, style: style)], imgLink.end)
            }
            return nil
        case "`":
            style.isCode = true
            if let end = codeEnd(from: start, start - index, in: range) {
                return ([.init(text: String(text[start..<end]), style: style)], end + start - index)
            }
            guard isUnfinished else { return nil }
            let rest = String(text[start..<range.upperBound])
            return ([.init(text: rest, style: style)], range.upperBound)
        case "*", "_":
            let count = start - index
            guard count <= 3, opens(at: index, count, in: range),
                !(style.isItalic && count != 2), !(style.isBold && count != 1)
            else { return nil }
            if count != 2 { style.isItalic = true }
            if count != 1 { style.isBold = true }
            if let end = closing(text[index], count, from: start, in: range) {
                return (runs(in: start..<end, style), end + count)
            }
            return isUnfinished
                ? (runs(in: start..<range.upperBound, style), range.upperBound) : nil
        case "~":
            guard !style.isStrike else { return nil }
            let count = start - index
            guard count == 2 else { return nil }
            guard start < range.upperBound, !text[start].isWhitespace else { return nil }
            if let end = closingStrike(text[index], count, from: start, in: range) {
                style.isStrike = true
                return (runs(in: start..<end, style), end + count)
            }
            guard isUnfinished else { return nil }
            style.isStrike = true
            return (runs(in: start..<range.upperBound, style), range.upperBound)
        case "[" where style.link == nil:
            if let link = link(at: index, in: range) {
                guard let url = link.url else { return nil }
                style.link = url
                if let fileTarget = FileTarget.parse(url) {
                    let rawLabel = String(text[link.label]).trimmingCharacters(in: .whitespaces)
                    if rawLabel.isEmpty || rawLabel.lowercased().hasPrefix("file://") {
                        return ([.init(text: fileTarget.displayLabel, style: style)], link.end)
                    }
                }
                return (runs(in: link.label, style), link.end)
            }
            guard isUnfinished, index == 0 || text[index - 1] != "!",
                let label = unfinishedLabel(at: index)
            else { return nil }
            return (runs(in: label, style), range.upperBound)
        case "f" where style.link == nil, "F" where style.link == nil:
            guard let end = fileAddressEnd(at: index, in: range) else { return nil }
            let address = String(text[index..<end])
            guard let target = FileTarget.parse(address),
                let url = URL(string: target.canonicalURL)
            else { return nil }
            style.link = url
            return ([.init(text: target.displayLabel, style: style)], end)
        case "h" where style.link == nil:
            guard let end = addressEnd(at: index, in: range) else { return nil }
            let address = String(text[index..<end])
            style.link = URL(string: address)
            return ([.init(text: address, style: style)], end)
        case "w" where style.link == nil:
            guard let end = wwwEnd(at: index, in: range) else { return nil }
            let address = String(text[index..<end])
            style.link = URL(string: "http://" + address)
            return ([.init(text: address, style: style)], end)
        case "<" where style.link == nil:
            guard let end = autolinkEnd(at: index, in: range),
                let url = autolinkURL(String(text[(index + 1)..<end]))
            else { return nil }
            style.link = url
            let rawInner = String(text[(index + 1)..<end])
            let display = FileTarget.parse(url)?.displayLabel ?? rawInner
            return ([.init(text: display, style: style)], end + 1)
        default: return nil
        }
    }

    private func autolinkEnd(at index: Int, in range: Range<Int>) -> Int? {
        var cursor = index + 1
        while cursor < range.upperBound {
            let c = text[cursor]
            if c == ">" { return cursor > (index + 1) ? cursor : nil }
            if c.isWhitespace || c == "<" { return nil }
            cursor += 1
        }
        return nil
    }

    private func autolinkURL(_ inner: String) -> URL? {
        if let target = FileTarget.parse(inner) {
            return URL(string: target.canonicalURL)
        }
        if let url = URL(string: inner), let scheme = url.scheme?.lowercased(),
            ["http", "https", "mailto"].contains(scheme)
        {
            return url
        }
        let parts = inner.split(separator: "@", omittingEmptySubsequences: false)
        guard parts.count == 2, !parts[0].isEmpty, parts[1].contains("."),
            !parts[1].hasPrefix("."), !parts[1].hasSuffix(".")
        else { return nil }
        return URL(string: "mailto:" + inner)
    }

    private func plainEnd(at index: Int, in range: Range<Int>) -> Int {
        switch text[index] {
        case "`", "*", "_", "~": index + length(at: index, in: range)
        case "!": link(at: index + 1, in: range)?.end ?? index + 1
        default: index + 1
        }
    }

    private func length(at index: Int, in range: Range<Int>) -> Int {
        text[index..<range.upperBound].prefix { $0 == text[index] }.count
    }

    private func codeEnd(from start: Int, _ count: Int, in range: Range<Int>) -> Int? {
        var index = start
        while index < range.upperBound {
            guard text[index] == "`" else {
                index += 1
                continue
            }
            let found = length(at: index, in: range)
            if found == count { return index }
            index += found
        }
        return nil
    }

    private func opens(at index: Int, _ count: Int, in range: Range<Int>) -> Bool {
        let after = index + count
        guard after < range.upperBound, !text[after].isWhitespace else { return false }
        let before = index == 0 ? " " : text[index - 1]
        guard !before.isWord, before != "/", before != text[after] else { return false }
        if count == 2 { return text[index] == "*" }
        return before != "." && !".,;:/)".contains(text[after])
    }

    private func closing(
        _ mark: Character, _ count: Int, from start: Int, in range: Range<Int>
    ) -> Int? {
        var index = start
        while index < range.upperBound {
            let found = length(at: index, in: range)
            switch text[index] {
            case "\\": index += 2
            case "`":
                index =
                    codeEnd(from: index + found, found, in: range).map { $0 + found }
                    ?? index + found
            case mark:
                let end = index + found
                let isTight = index > start && !text[index - 1].isWhitespace
                let isFree = end == range.upperBound || !text[end].isWord
                if isTight, found == count || found == 3, isFree || (count > 1 && mark == "*") {
                    return end - count
                }
                index = end
            default: index += 1
            }
        }
        return nil
    }

    private func closingStrike(
        _ mark: Character, _ count: Int, from start: Int, in range: Range<Int>
    ) -> Int? {
        var index = start
        while index < range.upperBound {
            if text[index] == "\\" {
                index += 2
                continue
            }
            if text[index] == "`" {
                let found = length(at: index, in: range)
                index =
                    codeEnd(from: index + found, found, in: range).map { $0 + found }
                    ?? index + found
                continue
            }
            if text[index] == mark {
                let found = length(at: index, in: range)
                let isTight = index > start && !text[index - 1].isWhitespace
                let end = index + found
                let isFree = end == range.upperBound || !text[end].isWord
                if isTight, found == count, isFree { return index }
                index = end
                continue
            }
            index += 1
        }
        return nil
    }

    private func link(
        at index: Int, in range: Range<Int>
    ) -> (label: Range<Int>, url: URL?, end: Int)? {
        guard index < range.upperBound, text[index] == "[",
            let bracket = pair("[", "]", at: index, in: range),
            bracket > index + 1, bracket + 1 < range.upperBound, text[bracket + 1] == "(",
            let end = pair("(", ")", at: bracket + 1, in: range)
        else { return nil }
        let rawInner = String(text[(bracket + 2)..<end])
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let target = extractMarkdownTarget(rawInner)
        if !target.isEmpty, let fileTarget = FileTarget.parse(target),
            let fileURL = URL(string: fileTarget.canonicalURL)
        {
            return ((index + 1)..<bracket, fileURL, end + 1)
        }
        let url = target.isEmpty ? nil : URL(string: target)
        let isSafe = ["http", "https", "mailto"].contains(url?.scheme?.lowercased())
        return ((index + 1)..<bracket, isSafe ? url : nil, end + 1)
    }

    private func linkAllowingEmptyLabel(
        at index: Int, in range: Range<Int>
    ) -> (label: Range<Int>, url: URL?, end: Int)? {
        guard index < range.upperBound, text[index] == "[",
            let bracket = pair("[", "]", at: index, in: range),
            bracket + 1 < range.upperBound, text[bracket + 1] == "(",
            let end = pair("(", ")", at: bracket + 1, in: range)
        else { return nil }
        let rawInner = String(text[(bracket + 2)..<end])
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let unwrapped = extractMarkdownTarget(rawInner)
        guard !unwrapped.isEmpty else { return nil }
        if let fileTarget = FileTarget.parse(unwrapped),
            let fileURL = URL(string: fileTarget.canonicalURL)
        {
            return ((index + 1)..<bracket, fileURL, end + 1)
        }
        if let remoteURL = InlineFileMedia.parseRemoteImageURL(unwrapped) {
            return ((index + 1)..<bracket, remoteURL, end + 1)
        }
        if let localTarget = InlineFileMedia.parseLocalMediaPath(unwrapped),
            let fileURL = URL(string: localTarget.canonicalURL)
        {
            return ((index + 1)..<bracket, fileURL, end + 1)
        }
        return nil
    }

    private func pair(
        _ open: Character, _ close: Character, at start: Int, in range: Range<Int>
    ) -> Int? {
        var depth = 0
        for index in start..<range.upperBound {
            if text[index] == open { depth += 1 }
            if text[index] == close { depth -= 1 }
            if depth == 0 { return index }
        }
        return nil
    }

    private func unfinishedLabel(at index: Int) -> Range<Int>? {
        let range = index..<text.count
        guard let bracket = pair("[", "]", at: index, in: range) else {
            return (index + 1)..<text.count
        }
        let isUnfinished = bracket + 1 == text.count || text[bracket + 1] == "("
        return isUnfinished ? (index + 1)..<bracket : nil
    }

    private func addressEnd(at index: Int, in range: Range<Int>) -> Int? {
        let rest = text[index..<range.upperBound]
        guard index == 0 || !text[index - 1].isWord,
            let scheme = ["https://", "http://"].first(where: { rest.starts(with: $0) })
        else { return nil }
        var address = rest.prefix { !$0.isWhitespace && !"<>\"`".contains($0) }
        while let last = address.last, ".,;:!?]*_'".contains(last) || closesNothing(address) {
            address.removeLast()
        }
        return address.count > scheme.count ? address.endIndex : nil
    }

    private func fileAddressEnd(at index: Int, in range: Range<Int>) -> Int? {
        let rest = text[index..<range.upperBound]
        guard index == 0 || !text[index - 1].isWord, rest.count > 7,
            String(rest.prefix(7)).lowercased() == "file://"
        else { return nil }
        var address = rest.prefix { !$0.isWhitespace && !"<>\"`".contains($0) }
        while let last = address.last, ".,;:!?]*_'".contains(last) || closesNothing(address) {
            address.removeLast()
        }
        return address.count > 7 ? address.endIndex : nil
    }

    private func wwwEnd(at index: Int, in range: Range<Int>) -> Int? {
        let rest = text[index..<range.upperBound]
        guard rest.starts(with: "www.") else { return nil }
        let before = index == 0 ? " " : text[index - 1]
        guard !before.isWord, before != ".", before != "@", before != "/" else { return nil }
        var address = rest.prefix { !$0.isWhitespace && !"<>\"`".contains($0) }
        while let last = address.last, ".,;:!?]*_'".contains(last) || closesNothing(address) {
            address.removeLast()
        }
        return address.count > 4 && address.contains(where: { $0 == "." })
            ? address.endIndex : nil
    }

    private func closesNothing(_ address: ArraySlice<Character>) -> Bool {
        address.last == ")" && address.count { $0 == ")" } > address.count { $0 == "(" }
    }
}

extension Character {
    fileprivate var isWord: Bool { isLetter || isNumber }
}

extension String {
    fileprivate func droppingIndent(_ width: Int) -> String {
        String(dropFirst(prefix(width).prefix(while: \.isWhitespace).count))
    }
}

private func dropIndent(_ line: String, _ width: Int) -> String {
    line.droppingIndent(width)
}

private func extractMarkdownTarget(_ raw: String) -> String {
    if raw.hasPrefix("<"), let close = raw.dropFirst().firstIndex(of: ">") {
        return String(raw[raw.index(after: raw.startIndex)..<close])
    }
    return raw.split(whereSeparator: \.isWhitespace).first.map(String.init) ?? ""
}
