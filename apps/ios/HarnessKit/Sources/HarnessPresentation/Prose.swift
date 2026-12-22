import Foundation

public enum Prose {
    public struct Run: Equatable, Sendable {
        public let text: String
        public let isCode: Bool
    }

    public static func runs(_ source: String) -> [Run] {
        source.split(separator: "`", omittingEmptySubsequences: false).enumerated()
            .map { Run(text: String($1), isCode: !$0.isMultiple(of: 2)) }
            .filter { !$0.text.isEmpty }
    }

    public static func address(_ url: String) -> (host: String, path: String) {
        let parts = URLComponents(string: url)
        guard let host = parts?.host else { return (url, "") }
        let path = parts?.path ?? ""
        return (host, path == "/" ? "" : path)
    }
}
