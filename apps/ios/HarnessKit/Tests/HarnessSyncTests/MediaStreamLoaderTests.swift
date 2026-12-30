import AVFoundation
import Foundation
import Testing
import UniformTypeIdentifiers

@testable import HarnessSync

private struct RecordedRequest: Sendable {
    let url: URL?
    let authorization: String?
    let range: String?
}

private struct StubResponse: Sendable {
    let status: Int
    let headers: [String: String]
    let body: Data
}

private final class StubURLProtocol: URLProtocol, @unchecked Sendable {
    typealias Handler = @Sendable (URLRequest) -> StubResponse

    private static let lock = NSLock()
    nonisolated(unsafe) private static var handlers: [String: Handler] = [:]
    nonisolated(unsafe) private static var recorded: [String: [RecordedRequest]] = [:]

    static func register(host: String, handler: @escaping Handler) {
        lock.lock()
        defer { lock.unlock() }
        handlers[host] = handler
        recorded[host] = []
    }

    static func unregister(host: String) {
        lock.lock()
        defer { lock.unlock() }
        handlers.removeValue(forKey: host)
        recorded.removeValue(forKey: host)
    }

    static func requests(for host: String) -> [RecordedRequest] {
        lock.lock()
        defer { lock.unlock() }
        return recorded[host] ?? []
    }

    private static func handler(for request: URLRequest) -> (String, Handler)? {
        guard let host = request.url?.host else { return nil }
        lock.lock()
        defer { lock.unlock() }
        guard let handler = handlers[host] else { return nil }
        recorded[host, default: []].append(
            RecordedRequest(
                url: request.url,
                authorization: request.value(forHTTPHeaderField: "Authorization"),
                range: request.value(forHTTPHeaderField: "Range")
            ))
        return (host, handler)
    }

    override class func canInit(with request: URLRequest) -> Bool {
        guard let host = request.url?.host else { return false }
        lock.lock()
        defer { lock.unlock() }
        return handlers[host] != nil
    }

    override class func canonicalRequest(for request: URLRequest) -> URLRequest {
        request
    }

    override func startLoading() {
        guard let (_, handler) = Self.handler(for: request),
            let url = request.url
        else {
            client?.urlProtocol(self, didFailWithError: URLError(.badURL))
            return
        }
        let stub = handler(request)
        guard
            let response = HTTPURLResponse(
                url: url,
                statusCode: stub.status,
                httpVersion: "HTTP/1.1",
                headerFields: stub.headers
            )
        else {
            client?.urlProtocol(self, didFailWithError: URLError(.badServerResponse))
            return
        }
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        if !stub.body.isEmpty {
            client?.urlProtocol(self, didLoad: stub.body)
        }
        client?.urlProtocolDidFinishLoading(self)
    }

    override func stopLoading() {}
}

struct MediaStreamLoaderTests {
    private static func makeMinimalMP4() -> Data {
        var data = Data()
        func appendBE32(_ value: UInt32, to buffer: inout Data) {
            var be = value.bigEndian
            buffer.append(Data(bytes: &be, count: 4))
        }
        func appendBE16(_ value: UInt16, to buffer: inout Data) {
            var be = value.bigEndian
            buffer.append(Data(bytes: &be, count: 2))
        }

        // ftyp box (20 bytes)
        appendBE32(20, to: &data)
        data.append(contentsOf: Array("ftypisom".utf8))
        appendBE32(512, to: &data)
        data.append(contentsOf: Array("isom".utf8))

        // mvhd box (108 bytes) inside moov box (116 bytes)
        var mvhd = Data()
        appendBE32(108, to: &mvhd)
        mvhd.append(contentsOf: Array("mvhd".utf8))
        appendBE32(0, to: &mvhd)  // version + flags
        appendBE32(0, to: &mvhd)  // creation_time
        appendBE32(0, to: &mvhd)  // modification_time
        appendBE32(1000, to: &mvhd)  // timescale
        appendBE32(2000, to: &mvhd)  // duration (2s)
        appendBE32(0x0001_0000, to: &mvhd)  // rate 1.0
        appendBE16(0x0100, to: &mvhd)  // volume 1.0
        mvhd.append(Data(count: 10))  // reserved
        let matrix: [UInt32] = [0x0001_0000, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000]
        for entry in matrix { appendBE32(entry, to: &mvhd) }
        mvhd.append(Data(count: 24))  // pre_defined
        appendBE32(1, to: &mvhd)  // next_track_id

        appendBE32(UInt32(8 + mvhd.count), to: &data)
        data.append(contentsOf: Array("moov".utf8))
        data.append(mvhd)
        return data
    }

    private static func slice(
        payload: Data, rangeHeader: String?
    ) -> (Int, [String: String], Data) {
        let total = payload.count
        if let rangeHeader, rangeHeader.lowercased().hasPrefix("bytes=") {
            let spec = rangeHeader.dropFirst(6)
            let parts = spec.split(separator: "-", maxSplits: 1, omittingEmptySubsequences: false)
            if parts.count == 2, let start = Int(parts[0]), start < total {
                let end: Int
                if parts[1].isEmpty {
                    end = total - 1
                } else if let parsedEnd = Int(parts[1]) {
                    end = min(parsedEnd, total - 1)
                } else {
                    end = total - 1
                }
                if end >= start {
                    let sub = payload[(payload.startIndex + start)...(payload.startIndex + end)]
                    return (
                        206,
                        [
                            "Content-Type": "video/mp4",
                            "Accept-Ranges": "bytes",
                            "Content-Range": "bytes \(start)-\(end)/\(total)",
                            "Content-Length": "\(sub.count)",
                        ],
                        Data(sub)
                    )
                }
            }
        }
        return (
            200,
            [
                "Content-Type": "video/mp4",
                "Accept-Ranges": "bytes",
                "Content-Length": "\(total)",
            ],
            payload
        )
    }

    private static func makeStubSessionConfig() -> URLSessionConfiguration {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [StubURLProtocol.self]
        return config
    }

    private static func makeWeakCheck(
        endpoint: Endpoint, path: String
    ) -> (asset: AVURLAsset, weakLoader: () -> AuthenticatedMediaResourceLoader?)? {
        guard
            let built = AuthenticatedMediaResourceLoader.makeAuthenticatedAsset(
                endpoint: endpoint, path: path, mimeHint: "video/mp4",
                sessionConfiguration: makeStubSessionConfig())
        else { return nil }
        return (built.asset, { [weak loader = built.loader] in loader })
    }

    @Test func convertsCustomAndOriginalSchemesAndRejectsOthers() throws {
        let http = try #require(
            URL(string: "http://daemon.example:4870/v1/fs/media/clip.mp4?path=%2Ftmp%2Fclip.mp4"))
        let customHTTP = try #require(AuthenticatedMediaResourceLoader.customURL(from: http))
        #expect(customHTTP.scheme == AuthenticatedMediaResourceLoader.httpScheme)
        #expect(
            customHTTP.absoluteString
                == "mhmedia-http://daemon.example:4870/v1/fs/media/clip.mp4?path=%2Ftmp%2Fclip.mp4")
        #expect(AuthenticatedMediaResourceLoader.originalURL(from: customHTTP) == http)

        let https = try #require(
            URL(string: "https://daemon.example/v1/fs/media?path=%2Fa%20b%2Fclip.mov"))
        let customHTTPS = try #require(AuthenticatedMediaResourceLoader.customURL(from: https))
        #expect(customHTTPS.scheme == AuthenticatedMediaResourceLoader.httpsScheme)
        #expect(AuthenticatedMediaResourceLoader.originalURL(from: customHTTPS) == https)

        #expect(
            AuthenticatedMediaResourceLoader.customURL(from: URL(string: "file:///tmp/a.mp4")!)
                == nil)
        #expect(
            AuthenticatedMediaResourceLoader.customURL(
                from: URL(string: "ftp://daemon.example/a.mp4")!) == nil)
        #expect(AuthenticatedMediaResourceLoader.customURL(from: customHTTP) == nil)
        #expect(AuthenticatedMediaResourceLoader.originalURL(from: http) == nil)
    }

    @Test(arguments: [
        ("bytes 0-1/3625544", Int64(3_625_544)),
        ("bytes 100-199/500", Int64(500)),
        ("BYTES 0-0/1", Int64(1)),
        ("bytes */42", Int64(42)),
        ("bytes 0-1/*", nil),
        ("", nil),
        ("items 0-1/50", nil),
        ("bytes 0-1/abc", nil),
        ("bytes 0-1/-5", nil),
        ("bytes 5-2/10", nil),
    ])
    func parsesContentRangeTotalLength(header: String, expected: Int64?) {
        #expect(AuthenticatedMediaResourceLoader.parseContentRangeTotalLength(header) == expected)
    }

    @Test func parsesNilContentRangeAsNil() {
        #expect(AuthenticatedMediaResourceLoader.parseContentRangeTotalLength(nil) == nil)
    }

    @Test func resolvesUTIWithMimeExtensionAndAllowedTypes() {
        #expect(
            AuthenticatedMediaResourceLoader.resolveUTI(mimeType: "video/mp4")
                == AVFileType.mp4.rawValue)
        #expect(
            AuthenticatedMediaResourceLoader.resolveUTI(
                mimeType: #"video/mp4; codecs="avc1.42E01E""#) == AVFileType.mp4.rawValue)
        #expect(
            AuthenticatedMediaResourceLoader.resolveUTI(mimeType: "video/quicktime")
                == AVFileType.mov.rawValue)
        #expect(
            AuthenticatedMediaResourceLoader.resolveUTI(mimeType: "video/x-m4v")
                == AVFileType.m4v.rawValue)
        #expect(
            AuthenticatedMediaResourceLoader.resolveUTI(
                mimeType: "application/octet-stream", fallbackMime: "video/quicktime")
                == AVFileType.mov.rawValue)
        #expect(
            AuthenticatedMediaResourceLoader.resolveUTI(
                mimeType: nil, fallbackMime: nil, fileExtension: "m4v") == AVFileType.m4v.rawValue)
        #expect(
            AuthenticatedMediaResourceLoader.resolveUTI(
                mimeType: "video/mp4",
                allowedContentTypes: [AVFileType.mov.rawValue, AVFileType.mp4.rawValue])
                == AVFileType.mp4.rawValue)
        #expect(
            AuthenticatedMediaResourceLoader.resolveUTI(
                mimeType: "video/mp4", allowedContentTypes: [UTType.movie.identifier])
                == UTType.movie.identifier)
        #expect(
            AuthenticatedMediaResourceLoader.resolveUTI(
                mimeType: "video/mp4", allowedContentTypes: [UTType.jpeg.identifier]) == nil)
    }

    @Test func identifiesNativelySupportedVideoExtensions() {
        #expect(AuthenticatedMediaResourceLoader.isNativelySupportedVideoExtension("clip.mp4"))
        #expect(AuthenticatedMediaResourceLoader.isNativelySupportedVideoExtension("clip.MOV"))
        #expect(AuthenticatedMediaResourceLoader.isNativelySupportedVideoExtension("movie.m4v"))
        #expect(AuthenticatedMediaResourceLoader.isNativelySupportedVideoExtension("clip.3gp"))
        #expect(AuthenticatedMediaResourceLoader.isNativelySupportedVideoExtension("clip.3g2"))
        #expect(AuthenticatedMediaResourceLoader.isNativelySupportedVideoExtension("clip"))
        #expect(AuthenticatedMediaResourceLoader.isNativelySupportedVideoExtension(""))

        #expect(!AuthenticatedMediaResourceLoader.isNativelySupportedVideoExtension("clip.webm"))
        #expect(!AuthenticatedMediaResourceLoader.isNativelySupportedVideoExtension("clip.MKV"))
        #expect(!AuthenticatedMediaResourceLoader.isNativelySupportedVideoExtension("movie.avi"))
        #expect(!AuthenticatedMediaResourceLoader.isNativelySupportedVideoExtension("sample.ogv"))
        #expect(!AuthenticatedMediaResourceLoader.isNativelySupportedVideoExtension("legacy.flv"))
        #expect(!AuthenticatedMediaResourceLoader.isNativelySupportedVideoExtension("old.wmv"))
    }

    @Test func classifiesTerminalServerAndFormatErrors() {
        #expect(MediaStreamError.fsError(.notFound).isTerminalServerOrFormatError)
        #expect(MediaStreamError.fsError(.outsideAllowed).isTerminalServerOrFormatError)
        #expect(MediaStreamError.fsError(.permissionDenied).isTerminalServerOrFormatError)
        #expect(MediaStreamError.fsError(.isDirectory).isTerminalServerOrFormatError)
        #expect(MediaStreamError.fsError(.notAFile).isTerminalServerOrFormatError)
        #expect(MediaStreamError.fsError(.invalidPath).isTerminalServerOrFormatError)
        #expect(MediaStreamError.fsError(.unsupportedMedia).isTerminalServerOrFormatError)
        #expect(MediaStreamError.fsError(.tooLarge).isTerminalServerOrFormatError)
        #expect(!MediaStreamError.fsError(.offline).isTerminalServerOrFormatError)
        #expect(!MediaStreamError.fsError(.unreadable("io")).isTerminalServerOrFormatError)

        #expect(MediaStreamError.httpStatus(401).isTerminalServerOrFormatError)
        #expect(MediaStreamError.httpStatus(403).isTerminalServerOrFormatError)
        #expect(MediaStreamError.httpStatus(404).isTerminalServerOrFormatError)
        #expect(MediaStreamError.httpStatus(413).isTerminalServerOrFormatError)
        #expect(MediaStreamError.httpStatus(415).isTerminalServerOrFormatError)
        #expect(!MediaStreamError.httpStatus(500).isTerminalServerOrFormatError)
        #expect(!MediaStreamError.httpStatus(503).isTerminalServerOrFormatError)

        #expect(MediaStreamError.unsupportedFormat.isTerminalServerOrFormatError)
        #expect(!MediaStreamError.network("timeout").isTerminalServerOrFormatError)
        #expect(!MediaStreamError.invalidURL.isTerminalServerOrFormatError)
    }

    @Test func formatsDiagnosticErrorsWithChainAndRedactsSecrets() {
        let leaf = NSError(
            domain: "leaf.domain", code: 3,
            userInfo: [NSLocalizedDescriptionKey: "Failed with Bearer super-secret-tok"])
        let mid = NSError(
            domain: "mid.domain", code: 2,
            userInfo: [
                NSLocalizedDescriptionKey: "https://daemon.example/media?token=topsecret123",
                NSUnderlyingErrorKey: leaf,
            ])
        let root = NSError(
            domain: "root.domain", code: 1,
            userInfo: [NSLocalizedDescriptionKey: "top", NSUnderlyingErrorKey: mid])

        let formatted = AuthenticatedMediaResourceLoader.formatDiagnosticError(
            itemError: root,
            playerError: nil,
            errorLogEvents: [(status: 403, domain: "CoreMediaErrorDomain", comment: "denied")],
            loaderFailure: .fsError(.permissionDenied)
        )
        #expect(formatted.contains("root.domain(1)"))
        #expect(formatted.contains("mid.domain(2)"))
        #expect(formatted.contains("leaf.domain(3)"))
        #expect(formatted.contains("CoreMediaErrorDomain"))
        #expect(formatted.contains("permissionDenied"))
        #expect(!formatted.contains("super-secret-tok"))
        #expect(!formatted.contains("topsecret123"))
        #expect(formatted.contains("[REDACTED]"))
    }

    @Test func makeAuthenticatedAssetUsesCustomSchemeAndRetainsLoader() throws {
        let endpoint = Endpoint(
            url: try #require(URL(string: "http://retain.stub.example:4870")),
            token: "secret-auth-token-999"
        )
        let checked = try #require(
            Self.makeWeakCheck(endpoint: endpoint, path: "/v1/fs/media/demo.mp4?path=%2Fdemo.mp4"))
        #expect(checked.asset.url.scheme == AuthenticatedMediaResourceLoader.httpScheme)
        #expect(!checked.asset.url.absoluteString.contains("secret-auth-token-999"))
        #expect(!checked.asset.url.absoluteString.contains("token="))
        let loader = try #require(checked.weakLoader())
        loader.invalidate()
    }

    @Test func streamsByteRangesWithBearerHeaderAndNeverPutsTokenInURL() async throws {
        let host = "stream-\(UUID().uuidString.lowercased()).stub.example"
        let payload = Self.makeMinimalMP4()
        StubURLProtocol.register(host: host) { request in
            let (status, headers, body) = Self.slice(
                payload: payload, rangeHeader: request.value(forHTTPHeaderField: "Range"))
            return StubResponse(status: status, headers: headers, body: body)
        }
        defer { StubURLProtocol.unregister(host: host) }

        let endpoint = Endpoint(
            url: try #require(URL(string: "http://\(host)")),
            token: "bearer-secret-42"
        )
        let built = try #require(
            AuthenticatedMediaResourceLoader.makeAuthenticatedAsset(
                endpoint: endpoint,
                path: "/v1/fs/media/sample.mp4?path=%2Ftmp%2Fsample.mp4",
                mimeHint: "video/mp4",
                sessionConfiguration: Self.makeStubSessionConfig()
            ))
        defer { built.loader.invalidate() }

        #expect(built.asset.url.scheme == AuthenticatedMediaResourceLoader.httpScheme)
        #expect(!built.asset.url.absoluteString.contains("bearer-secret-42"))

        // Trigger AVAssetResourceLoader via asset metadata loading.
        _ = try? await built.asset.load(.duration)

        let requests = StubURLProtocol.requests(for: host)
        #expect(!requests.isEmpty)
        #expect(requests.allSatisfy { $0.authorization == "Bearer bearer-secret-42" })
        #expect(requests.contains { $0.range?.hasPrefix("bytes=") == true })
        #expect(
            requests.allSatisfy {
                !($0.url?.absoluteString.contains("bearer-secret-42") ?? false)
            })
        #expect(built.loader.currentFailure() == nil)
    }

    @Test func slices200ResponseWhenServerIgnoresRangeHeader() async throws {
        let host = "full200-\(UUID().uuidString.lowercased()).stub.example"
        let payload = Self.makeMinimalMP4()
        StubURLProtocol.register(host: host) { _ in
            StubResponse(
                status: 200,
                headers: [
                    "Content-Type": "video/mp4",
                    "Content-Length": "\(payload.count)",
                ],
                body: payload
            )
        }
        defer { StubURLProtocol.unregister(host: host) }

        let endpoint = Endpoint(
            url: try #require(URL(string: "http://\(host)")),
            token: "token-200"
        )
        let built = try #require(
            AuthenticatedMediaResourceLoader.makeAuthenticatedAsset(
                endpoint: endpoint,
                path: "/v1/fs/media/sample.mp4?path=%2Ftmp%2Fsample.mp4",
                mimeHint: "video/mp4",
                sessionConfiguration: Self.makeStubSessionConfig()
            ))
        defer { built.loader.invalidate() }

        _ = try? await built.asset.load(.duration)
        let requests = StubURLProtocol.requests(for: host)
        #expect(!requests.isEmpty)
        #expect(requests.allSatisfy { $0.authorization == "Bearer token-200" })
        #expect(built.loader.currentFailure() == nil)
    }

    @Test(arguments: [
        (401, "", MediaStreamError.httpStatus(401)),
        (
            403, #"{"code":"outside_allowed","error":"outside"}"#,
            MediaStreamError.fsError(.outsideAllowed)
        ),
        (
            404, #"{"code":"not_found","error":"missing"}"#,
            MediaStreamError.fsError(.notFound)
        ),
        (
            413, #"{"code":"too_large","error":"too large"}"#,
            MediaStreamError.fsError(.tooLarge)
        ),
        (
            415, #"{"code":"unsupported_media","error":"unsupported"}"#,
            MediaStreamError.fsError(.unsupportedMedia)
        ),
    ])
    func decodesHTTPErrorResponsesIntoMediaStreamError(
        status: Int, body: String, expected: MediaStreamError
    ) async throws {
        let host = "err\(status)-\(UUID().uuidString.lowercased()).stub.example"
        StubURLProtocol.register(host: host) { _ in
            StubResponse(
                status: status,
                headers: ["Content-Type": "application/json"],
                body: Data(body.utf8)
            )
        }
        defer { StubURLProtocol.unregister(host: host) }

        let endpoint = Endpoint(
            url: try #require(URL(string: "http://\(host)")),
            token: "err-token"
        )
        let built = try #require(
            AuthenticatedMediaResourceLoader.makeAuthenticatedAsset(
                endpoint: endpoint,
                path: "/v1/fs/media/sample.mp4?path=%2Ftmp%2Fsample.mp4",
                mimeHint: "video/mp4",
                sessionConfiguration: Self.makeStubSessionConfig()
            ))
        defer { built.loader.invalidate() }

        _ = try? await built.asset.load(.isPlayable)
        #expect(built.loader.currentFailure() == expected)
    }
}
