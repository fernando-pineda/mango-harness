import Foundation
import HarnessProtocol

public enum ProjectTag {
    public static func query(in draft: String) -> String? {
        let text = draft.last?.isWhitespace == true ? draft.dropLast() : draft[...]
        let word = text.reversed().prefix {
            $0.isASCII && ($0.isLetter || $0.isNumber || "-_.".contains($0))
        }
        guard text.dropLast(word.count).last == "#" else { return nil }
        return String(word.reversed()).lowercased()
    }

    public static func choose(_ folder: String, in draft: String) -> String {
        "\(draft.lastIndex(of: "#").map { draft[..<$0] } ?? draft[...])#\(folder) "
    }

    public static func suggestions(
        for query: String, search: String, in workspace: WorkspaceState
    ) -> [String] {
        let folders = Set(
            workspace.settings.projects.map(\.id) + workspace.agents.agents.map(\.folder))
        let search = search.trimmingCharacters(in: .whitespaces).lowercased()
        return
            folders
            .compactMap { folder in rank(folder.lowercased(), query).map { ($0, folder) } }
            .filter { search.isEmpty || $0.1.lowercased().contains(search) }
            .sorted { $0 < $1 }
            .map(\.1)
    }

    public static func unusedId(for path: String, in projects: [Settings.Project]) -> String {
        let folder = path.split(separator: "/").last.map(String.init) ?? ""
        let taken = Set(projects.map(\.id))
        guard taken.contains(folder) else { return folder }
        return (2...).lazy.map { "\(folder)-\($0)" }.first { !taken.contains($0) }!
    }

    private static func rank(_ folder: String, _ query: String) -> Int? {
        let namespace = query.prefix { $0 != "-" }
        if folder == query { return 0 }
        if folder.hasPrefix(query) { return 1 }
        if folder.hasPrefix("\(namespace)-") { return 2 }
        return folder.contains(query) ? 3 : nil
    }
}
