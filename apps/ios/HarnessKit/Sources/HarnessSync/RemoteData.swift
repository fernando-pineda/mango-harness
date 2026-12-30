import CryptoKit
import Foundation
import HarnessProtocol

public struct FsMediaInfo: Codable, Equatable, Sendable {
    public let path: String
    public let name: String
    public let kind: String?
    public let mime: String
    public let size: UInt64
    public let previewable: Bool
    public let pageCount: Int?

    public init(
        path: String, name: String, kind: String?, mime: String, size: UInt64,
        previewable: Bool, pageCount: Int? = nil
    ) {
        self.path = path
        self.name = name
        self.kind = kind
        self.mime = mime
        self.size = size
        self.previewable = previewable
        self.pageCount = pageCount
    }
}

public struct FsReadFile: Codable, Equatable, Sendable {
    public let path: String
    public let name: String
    public let size: UInt64
    public let shownBytes: UInt64
    public let totalLines: Int
    public let truncated: Bool
    public let binary: Bool
    public let content: String

    public init(
        path: String, name: String, size: UInt64, shownBytes: UInt64, totalLines: Int,
        truncated: Bool, binary: Bool, content: String
    ) {
        self.path = path
        self.name = name
        self.size = size
        self.shownBytes = shownBytes
        self.totalLines = totalLines
        self.truncated = truncated
        self.binary = binary
        self.content = content
    }
}

public enum FsReadError: Error, Equatable, Sendable {
    case offline
    case notFound
    case outsideAllowed
    case permissionDenied
    case isDirectory
    case notAFile
    case invalidPath
    case unsupportedMedia
    case tooLarge
    case unreadable(String)
}

public struct DaemonHostInfo: Codable, Equatable, Sendable {
    public let hostname: String
    public let os: String
    public let arch: String
    public let build: String
    public let addrs: [String]
    public let publicUrl: String?
    public let dataDir: String
    public let startedAt: Int
}

public struct ConnectedClient: Codable, Equatable, Sendable, Identifiable {
    public let clientId: String
    public let kind: String
    public let device: String?
    public let active: Bool

    public var id: String { clientId }
}

public struct MachinesInfo: Codable, Equatable, Sendable {
    public let daemon: DaemonHostInfo
    public let clients: [ConnectedClient]
    public let devices: [Settings.Device]
}

private struct FsErrorBody: Decodable {
    let code: String
    let error: String
}

extension SyncClient {
    public static func fsMediaPath(for path: String) -> String {
        "/v1/fs/media?path=\(percentEncodeQuery(path))"
    }

    public static func fsMediaStreamPath(for path: String) -> String {
        let encoded = percentEncodeQuery(path)
        let rawName = (path as NSString).lastPathComponent
        if let dot = rawName.lastIndex(of: ".") {
            let extStart = rawName.index(after: dot)
            let rawExt = String(rawName[extStart...])
            let safeExt = rawExt.filter { $0.isASCII && ($0.isLetter || $0.isNumber) }.lowercased()
            if !safeExt.isEmpty && safeExt.count <= 8 && safeExt.count == rawExt.count {
                let rawStem = String(rawName[..<dot])
                let filtered = String(
                    rawStem.filter {
                        $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "-" || $0 == "_")
                    }
                    .prefix(48))
                let stem = filtered.isEmpty ? "media" : filtered
                return "/v1/fs/media/\(stem).\(safeExt)?path=\(encoded)"
            }
        }
        return "/v1/fs/media?path=\(encoded)"
    }

    public static func fsPreviewPath(for path: String, page: Int = 1) -> String {
        "/v1/fs/preview?path=\(percentEncodeQuery(path))&page=\(max(page, 1))"
    }

    public func readRemoteMediaInfo(path: String) async throws -> FsMediaInfo {
        guard link == .online else { throw FsReadError.offline }
        let encoded = Self.percentEncodeQuery(path)
        let request = endpoint.request("/v1/fs/media/info?path=\(encoded)")
        let (data, response): (Data, URLResponse)
        do {
            (data, response) = try await URLSession.shared.data(for: request)
        } catch {
            throw FsReadError.unreadable(error.localizedDescription)
        }
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        if (200..<300).contains(status) {
            do {
                return try Wire.decoder().decode(FsMediaInfo.self, from: data)
            } catch {
                throw FsReadError.unreadable(error.localizedDescription)
            }
        }
        throw Self.decodeFsError(status: status, data: data)
    }

    public func downloadRemoteMedia(
        path: String, fileName: String, forceRefresh: Bool = false
    ) async throws -> URL {
        guard link == .online else { throw FsReadError.offline }
        let digest = SHA256.hash(data: Data(path.utf8)).prefix(12).map {
            String(format: "%02x", $0)
        }.joined()
        let ext = (fileName as NSString).pathExtension
        let safeExt = ext.filter { $0.isASCII && ($0.isLetter || $0.isNumber) }
        let cacheDir = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0]
            .appending(path: "RemoteMedia", directoryHint: .isDirectory)
        let cachedName = safeExt.isEmpty ? digest : "\(digest).\(safeExt.lowercased())"
        let dest = cacheDir.appending(path: cachedName)
        let files = FileManager.default
        if !forceRefresh,
            let attrs = try? files.attributesOfItem(atPath: dest.path),
            let mtime = attrs[.modificationDate] as? Date,
            Date().timeIntervalSince(mtime) < 60
        {
            return dest
        }
        var request = endpoint.request(Self.fsMediaPath(for: path))
        if forceRefresh {
            request.cachePolicy = .reloadIgnoringLocalCacheData
        }
        let (tmp, response) = try await URLSession.shared.download(for: request)
        defer { try? files.removeItem(at: tmp) }
        try Task.checkCancellation()
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        guard (200..<300).contains(status) else {
            let errData: Data
            if let handle = try? FileHandle(forReadingFrom: tmp) {
                defer { try? handle.close() }
                errData = (try? handle.read(upToCount: 4096)) ?? Data()
            } else {
                errData = Data()
            }
            throw Self.decodeFsError(status: status, data: errData)
        }
        try files.createDirectory(at: cacheDir, withIntermediateDirectories: true)
        let staged = cacheDir.appending(path: ".\(cachedName).\(UUID().uuidString).tmp")
        defer { try? files.removeItem(at: staged) }
        try files.moveItem(at: tmp, to: staged)
        if files.fileExists(atPath: dest.path) {
            _ = try files.replaceItemAt(dest, withItemAt: staged)
        } else {
            do {
                try files.moveItem(at: staged, to: dest)
            } catch CocoaError.fileWriteFileExists {
                _ = try files.replaceItemAt(dest, withItemAt: staged)
            }
        }
        return dest
    }

    public func readRemoteFile(path: String) async throws -> FsReadFile {
        guard link == .online else { throw FsReadError.offline }
        let encoded = Self.percentEncodeQuery(path)
        let request = endpoint.request("/v1/fs/read?path=\(encoded)")
        let (data, response): (Data, URLResponse)
        do {
            (data, response) = try await URLSession.shared.data(for: request)
        } catch {
            throw FsReadError.unreadable(error.localizedDescription)
        }
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        if (200..<300).contains(status) {
            do {
                return try Wire.decoder().decode(FsReadFile.self, from: data)
            } catch {
                throw FsReadError.unreadable(error.localizedDescription)
            }
        }
        throw Self.decodeFsError(status: status, data: data)
    }

    nonisolated internal static func decodeFsError(status: Int, data: Data) -> FsReadError {
        if let body = try? Wire.decoder().decode(FsErrorBody.self, from: data) {
            switch body.code {
            case "not_found": return .notFound
            case "outside_allowed": return .outsideAllowed
            case "permission_denied": return .permissionDenied
            case "is_directory": return .isDirectory
            case "not_a_file": return .notAFile
            case "invalid_path": return .invalidPath
            case "unsupported_media": return .unsupportedMedia
            case "too_large": return .tooLarge
            default: return .unreadable(body.error)
            }
        }
        switch status {
        case 404: return .notFound
        case 403: return .permissionDenied
        case 400: return .invalidPath
        case 413: return .tooLarge
        case 415: return .unsupportedMedia
        default: return .unreadable("HTTP \(status)")
        }
    }

    public func fetchMachines() async throws -> MachinesInfo {
        guard link == .online else { throw CommandError.offline }
        let (data, response) = try await URLSession.shared.data(for: endpoint.request("/v1/machines"))
        guard let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode) else {
            throw URLError(.badServerResponse)
        }
        return try Wire.decoder().decode(MachinesInfo.self, from: data)
    }

    private static func historyQuery(before: String?, limit: Int) -> String {
        var parts: [String] = ["limit=\(limit)"]
        if let before, !before.isEmpty {
            parts.insert("before=\(percentEncodeQuery(before))", at: 0)
        }
        return "?\(parts.joined(separator: "&"))"
    }

    public func loadOlderChatMessages(limit: Int = 50) async throws {
        guard link == .online else { throw CommandError.offline }
        let before = workspace.chat.messages.first?.id
        let path = "/v1/history/chat\(Self.historyQuery(before: before, limit: limit))"
        let (data, response) = try await URLSession.shared.data(for: endpoint.request(path))
        guard let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode) else {
            throw URLError(.badServerResponse)
        }
        let page = try Wire.decoder().decode(HistoryPage<Chat.Message>.self, from: data)
        workspace.prependChatHistory(page)
    }

    public func loadOlderAgentMessages(agentID: String, limit: Int = 50) async throws {
        guard link == .online else { throw CommandError.offline }
        let before = workspace.agents.agents.first(where: { $0.id == agentID })?.messages.first?.id
        let encodedID = Self.percentEncodeQuery(agentID)
        let path = "/v1/history/agents/\(encodedID)\(Self.historyQuery(before: before, limit: limit))"
        let (data, response) = try await URLSession.shared.data(for: endpoint.request(path))
        guard let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode) else {
            throw URLError(.badServerResponse)
        }
        let page = try Wire.decoder().decode(HistoryPage<Agents.Message>.self, from: data)
        workspace.prependAgentHistory(agentID: agentID, page: page)
    }

    public func loadOlderGroupMessages(groupID: String, limit: Int = 50) async throws {
        guard link == .online else { throw CommandError.offline }
        let before = workspace.agents.groups.first(where: { $0.id == groupID })?.messages.first?.id
        let encodedID = Self.percentEncodeQuery(groupID)
        let path = "/v1/history/groups/\(encodedID)\(Self.historyQuery(before: before, limit: limit))"
        let (data, response) = try await URLSession.shared.data(for: endpoint.request(path))
        guard let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode) else {
            throw URLError(.badServerResponse)
        }
        let page = try Wire.decoder().decode(HistoryPage<Agents.GroupMessage>.self, from: data)
        workspace.prependGroupHistory(groupID: groupID, page: page)
    }

    public func fetchAgentDiff(agentID: String) async throws -> AgentDiffResponse {
        guard link == .online else { throw CommandError.offline }
        let encodedID = Self.percentEncodeQuery(agentID)
        let (data, response) = try await URLSession.shared.data(
            for: endpoint.request("/v1/agents/\(encodedID)/diff"))
        guard let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode) else {
            throw URLError(.badServerResponse)
        }
        return try Wire.decoder().decode(AgentDiffResponse.self, from: data)
    }

    public func fetchAgentActivity(agentID: String) async throws -> AgentActivityResponse {
        guard link == .online else { throw CommandError.offline }
        let encodedID = Self.percentEncodeQuery(agentID)
        let (data, response) = try await URLSession.shared.data(
            for: endpoint.request("/v1/agents/\(encodedID)/activity"))
        guard let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode) else {
            throw URLError(.badServerResponse)
        }
        return try Wire.decoder().decode(AgentActivityResponse.self, from: data)
    }

    private static func percentEncodeQuery(_ value: String) -> String {
        var out = ""
        out.reserveCapacity(value.utf8.count)
        for byte in value.utf8 {
            let safe =
                (byte >= 0x41 && byte <= 0x5A)
                || (byte >= 0x61 && byte <= 0x7A)
                || (byte >= 0x30 && byte <= 0x39)
                || byte == 0x2D || byte == 0x5F || byte == 0x2E || byte == 0x7E
            if safe {
                out.append(Character(UnicodeScalar(byte)))
            } else {
                out.append(String(format: "%%%02X", byte))
            }
        }
        return out
    }
}
