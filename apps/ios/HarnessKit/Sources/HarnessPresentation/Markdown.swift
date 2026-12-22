import Foundation

public enum Markdown {
    public struct Style: Equatable, Sendable {
        public var isBold = false
        public var isItalic = false
        public var isCode = false
        public var link: URL?
    }

    public struct Run: Equatable, Sendable {
        public let text: String
        public let style: Style
    }

    public enum Block: Equatable, Sendable {
        case paragraph([Run])
        case heading([Run])
        case item(marker: String, depth: Int, [Run])
        case code(String)
    }

    public static func blocks(_ source: String, isArriving: Bool = false) -> [Block] {
        var lines = source.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline)
        if isArriving, let last = lines.last, last.isEmpty || isUnfinishedMark(last) {
            lines.removeLast()
        }
        var reader = BlockReader(isArriving: isArriving)
        for line in lines.dropLast() { reader.read(String(line)) }
        if let last = lines.last { reader.read(String(last), isLast: true) }
        return reader.finish()
    }

    public static func plain(_ source: String) -> String {
        blocks(source).map { block in
            switch block {
            case .paragraph(let runs), .heading(let runs): runs.map(\.text).joined()
            case .item(let marker, _, let runs): marker + " " + runs.map(\.text).joined()
            case .code(let code): code
            }
        }
        .joined(separator: "\n")
    }

    private static func isUnfinishedMark(_ line: Substring) -> Bool {
        let mark = /\s*([-*+_]+|#{1,6}|\d{1,3}[.)]|`{1,2}|`{3,}[^`\s]*|~{1,2}|~{3,}[^~\s]*)\s*/
        return line.wholeMatch(of: mark) != nil
    }
}

private struct BlockReader {
    private let fenceLine = /(\s*)(`{3,}|~{3,})[^`]*/
    private let headingLine = /\s{0,3}#{1,6}\s+(.*?)(\s+#+)?\s*/
    private let itemLine = /(\s*)([-*+]|\d{1,9}[.)])\s+(\S.*)/
    private let isArriving: Bool
    private var blocks: [Markdown.Block] = []
    private var text: [String] = []
    private var item: (marker: String, depth: Int)?
    private var indents: [Int] = []
    private var fence: (mark: String, indent: Int)?
    private var code: [String] = []

    init(isArriving: Bool) { self.isArriving = isArriving }

    mutating func read(_ line: String, isLast: Bool = false) {
        if let fence {
            if line.trimmingCharacters(in: .whitespaces).isFence(closing: fence.mark) {
                closeCode()
            } else {
                code.append(line.droppingIndent(fence.indent))
            }
        } else if let match = line.wholeMatch(of: fenceLine) {
            closeText()
            fence = (String(match.2), match.1.count)
        } else if line.allSatisfy(\.isWhitespace) {
            closeText()
        } else if let match = line.wholeMatch(of: headingLine), !match.1.isEmpty {
            closeText()
            blocks.append(.heading(runs(String(match.1), isLast: isLast)))
        } else if let match = line.wholeMatch(of: itemLine), opensItem(marker: match.2, line) {
            closeText()
            item = (match.2.first!.isNumber ? String(match.2) : "•", depth(of: match.1))
            text = [String(match.3)]
        } else if item != nil, line.first!.isWhitespace {
            text.append(line.trimmingCharacters(in: .whitespaces))
        } else {
            if item != nil { closeText() }
            if text.isEmpty, !line.first!.isWhitespace { indents = [] }
            text.append(line)
        }
    }

    mutating func finish() -> [Markdown.Block] {
        closeText(isLast: true)
        closeCode()
        return blocks
    }

    private func opensItem(marker: Substring, _ line: String) -> Bool {
        let isRule = line.filter { !$0.isWhitespace }.allSatisfy { String($0) == marker }
        let isInsideText = item == nil && !text.isEmpty
        let isLateNumber = marker.first!.isNumber && marker.dropLast() != "1"
        return !isRule && !(isInsideText && isLateNumber)
    }

    private mutating func depth(of indent: Substring) -> Int {
        let width = indent.reduce(0) { $0 + ($1 == "\t" ? 4 : 1) }
        while let last = indents.last, width < last { indents.removeLast() }
        if indents.last != width { indents.append(width) }
        return indents.count - 1
    }

    private mutating func closeText(isLast: Bool = false) {
        guard !text.isEmpty else { return }
        let runs = runs(text.joined(separator: "\n"), isLast: isLast)
        if let item {
            blocks.append(.item(marker: item.marker, depth: item.depth, runs))
        } else {
            blocks.append(.paragraph(runs))
        }
        (text, item) = ([], nil)
    }

    private mutating func closeCode() {
        while code.last?.allSatisfy(\.isWhitespace) == true { code.removeLast() }
        if !code.isEmpty { blocks.append(.code(code.joined(separator: "\n"))) }
        (fence, code) = (nil, [])
    }

    private func runs(_ text: String, isLast: Bool) -> [Markdown.Run] {
        var characters = Array(text)
        let isOpen = isArriving && isLast
        while isOpen, let last = characters.last, "\\*_`".contains(last) { characters.removeLast() }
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
                "\\*_`[]".contains(text[index + 1])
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
        guard "`*_[h".contains(text[index]) else { return nil }
        let isUnfinished = isOpen && range.upperBound == text.count
        let start = index + length(at: index, in: range)
        var style = style
        switch text[index] {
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
        case "[" where style.link == nil:
            if let link = link(at: index, in: range) {
                guard let url = link.url else { return nil }
                style.link = url
                return (runs(in: link.label, style), link.end)
            }
            guard isUnfinished, index == 0 || text[index - 1] != "!",
                let label = unfinishedLabel(at: index)
            else { return nil }
            return (runs(in: label, style), range.upperBound)
        case "h" where style.link == nil:
            guard let end = addressEnd(at: index, in: range) else { return nil }
            let address = String(text[index..<end])
            style.link = URL(string: address)
            return ([.init(text: address, style: style)], end)
        default: return nil
        }
    }

    private func plainEnd(at index: Int, in range: Range<Int>) -> Int {
        switch text[index] {
        case "`", "*", "_": index + length(at: index, in: range)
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

    private func link(
        at index: Int, in range: Range<Int>
    ) -> (label: Range<Int>, url: URL?, end: Int)? {
        guard index < range.upperBound, text[index] == "[",
            let bracket = pair("[", "]", at: index, in: range),
            bracket > index + 1, bracket + 1 < range.upperBound, text[bracket + 1] == "(",
            let end = pair("(", ")", at: bracket + 1, in: range)
        else { return nil }
        let target = String(text[(bracket + 2)..<end]).split(whereSeparator: \.isWhitespace).first
        let url = target.flatMap { URL(string: String($0)) }
        let isSafe = ["http", "https", "mailto"].contains(url?.scheme?.lowercased())
        return ((index + 1)..<bracket, isSafe ? url : nil, end + 1)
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

    private func closesNothing(_ address: ArraySlice<Character>) -> Bool {
        address.last == ")" && address.count { $0 == ")" } > address.count { $0 == "(" }
    }
}

extension Character {
    fileprivate var isWord: Bool { isLetter || isNumber }
}

extension String {
    fileprivate func isFence(closing mark: String) -> Bool {
        count >= mark.count && allSatisfy { $0 == mark.first }
    }

    fileprivate func droppingIndent(_ width: Int) -> String {
        String(dropFirst(prefix(width).prefix(while: \.isWhitespace).count))
    }
}
