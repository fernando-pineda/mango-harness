import Foundation
import HarnessProtocol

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
        if let body = try? Wire.decoder().decode(FsErrorBody.self, from: data) {
            switch body.code {
            case "not_found": throw FsReadError.notFound
            case "outside_allowed": throw FsReadError.outsideAllowed
            case "permission_denied": throw FsReadError.permissionDenied
            case "is_directory": throw FsReadError.isDirectory
            case "not_a_file": throw FsReadError.notAFile
            case "invalid_path": throw FsReadError.invalidPath
            default: throw FsReadError.unreadable(body.error)
            }
        }
        switch status {
        case 404: throw FsReadError.notFound
        case 403: throw FsReadError.permissionDenied
        case 400: throw FsReadError.invalidPath
        default: throw FsReadError.unreadable("HTTP \(status)")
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
