import Darwin
import HarnessSync
import ImageIO
import SwiftUI

struct RemoteImage: View {
    enum Target: Equatable {
        case daemon(String)
        case external(URL)
    }

    @Environment(SyncClient.self) private var client
    @Environment(\.displayScale) private var scale
    let target: Target
    var refresh: Duration?
    var detail: Int?
    var contentMode: ContentMode = .fill
    var onLoad: (CGSize) -> Void = { _ in }
    var onFailure: () -> Void = {}
    @State private var image: CGImage?
    @State private var isBroken = false
    @State private var width: CGFloat = 0

    init(
        path: String,
        refresh: Duration? = nil,
        detail: Int? = nil,
        contentMode: ContentMode = .fill,
        onLoad: @escaping (CGSize) -> Void = { _ in },
        onFailure: @escaping () -> Void = {}
    ) {
        self.target = .daemon(path)
        self.refresh = refresh
        self.detail = detail
        self.contentMode = contentMode
        self.onLoad = onLoad
        self.onFailure = onFailure
    }

    init(
        url: URL,
        refresh: Duration? = nil,
        detail: Int? = nil,
        contentMode: ContentMode = .fill,
        onLoad: @escaping (CGSize) -> Void = { _ in },
        onFailure: @escaping () -> Void = {}
    ) {
        self.target = .external(url)
        self.refresh = refresh
        self.detail = detail
        self.contentMode = contentMode
        self.onLoad = onLoad
        self.onFailure = onFailure
    }

    var body: some View {
        Color.clear
            .overlay {
                if let image {
                    if contentMode == .fit {
                        Image(decorative: image, scale: scale).resizable().scaledToFit()
                    } else {
                        Image(decorative: image, scale: scale).resizable().scaledToFill()
                    }
                } else if isBroken {
                    Text("No image").type(12).foregroundStyle(Theme.muted)
                }
            }
            .clipped()
            .onGeometryChange(for: CGFloat.self) {
                max($0.size.width, $0.size.height)
            } action: {
                width = $0
            }
            .onChange(of: target) { (image, isBroken) = (nil, false) }
            .task(id: Request(target: target, pixels: pixels, isReady: isReadyToLoad)) {
                await load()
            }
    }

    private var pixels: Int { detail ?? Int(width * scale) }

    private var isReadyToLoad: Bool {
        switch target {
        case .daemon: client.link == .online
        case .external: true
        }
    }

    private struct Request: Equatable {
        let target: Target
        let pixels: Int
        let isReady: Bool
    }

    private func load() async {
        guard pixels > 0 else { return }
        while !Task.isCancelled {
            let loaded: CGImage?
            switch target {
            case .daemon(let path):
                let request = client.endpoint.request(path)
                loaded = await Self.fetchDaemon(request, pixels: pixels)
            case .external(let url):
                loaded = await Self.fetchExternal(url, pixels: pixels)
            }
            guard !Task.isCancelled else { return }
            if let loaded {
                image = loaded
                onLoad(CGSize(width: loaded.width, height: loaded.height))
            }
            isBroken = image == nil
            if isBroken { onFailure() }
            guard let refresh else { return }
            try? await Task.sleep(for: refresh)
        }
    }

    @concurrent
    private static func fetchDaemon(_ request: URLRequest, pixels: Int) async -> CGImage? {
        guard let (data, response) = try? await URLSession.shared.data(for: request),
            (response as? HTTPURLResponse).map({ $0.statusCode == 200 }) ?? true
        else { return nil }
        return decodeThumbnail(data, pixels: pixels)
    }

    @concurrent
    private static func fetchExternal(_ url: URL, pixels: Int) async -> CGImage? {
        guard ExternalImagePolicy.isAllowed(url, requireHTTPS: false) else { return nil }
        let startedHTTPS = url.scheme?.lowercased() == "https"
        let guardDelegate = ExternalRedirectGuard(requireHTTPS: startedHTTPS)
        var request = URLRequest(url: url)
        request.timeoutInterval = 20
        request.httpShouldHandleCookies = false
        guard
            let (bytes, response) = try? await ExternalImagePolicy.session.bytes(
                for: request, delegate: guardDelegate),
            let http = response as? HTTPURLResponse,
            (200..<300).contains(http.statusCode),
            ExternalImagePolicy.isAllowedContentType(http.value(forHTTPHeaderField: "Content-Type")),
            http.expectedContentLength <= Int64(ExternalImagePolicy.maxBytes)
        else { return nil }

        var data = Data()
        if http.expectedContentLength > 0 {
            data.reserveCapacity(min(Int(http.expectedContentLength), 262_144))
        }
        do {
            for try await byte in bytes {
                data.append(byte)
                if data.count > ExternalImagePolicy.maxBytes { return nil }
            }
        } catch {
            return nil
        }
        return decodeThumbnail(data, pixels: pixels)
    }

    nonisolated private static func decodeThumbnail(_ data: Data, pixels: Int) -> CGImage? {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil) else { return nil }
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: pixels,
        ]
        return CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
    }
}

nonisolated private enum ExternalImagePolicy {
    static let maxBytes = 32 * 1024 * 1024
    static let maxRedirects = 5

    static let session: URLSession = {
        let config = URLSessionConfiguration.ephemeral
        config.httpCookieStorage = nil
        config.urlCredentialStorage = nil
        config.httpShouldSetCookies = false
        config.timeoutIntervalForRequest = 20
        config.timeoutIntervalForResource = 30
        return URLSession(configuration: config)
    }()

    static func isAllowedContentType(_ raw: String?) -> Bool {
        guard let raw else { return true }
        let essence =
            raw.split(separator: ";").first?
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .lowercased() ?? ""
        return essence.isEmpty || essence.hasPrefix("image/")
            || essence == "application/octet-stream"
    }

    static func isAllowed(_ url: URL, requireHTTPS: Bool) -> Bool {
        guard let scheme = url.scheme?.lowercased(),
            scheme == "https" || (!requireHTTPS && scheme == "http"),
            url.user() == nil, url.password() == nil,
            let rawHost = url.host(), !rawHost.isEmpty
        else { return false }
        let host = rawHost.trimmingCharacters(in: CharacterSet(charactersIn: "[]")).lowercased()
        if host == "localhost" || host.hasSuffix(".localhost") || host.hasSuffix(".local")
            || host.hasSuffix(".ts.net") || host.hasSuffix(".internal")
        {
            return false
        }
        if isForbiddenIPString(host) { return false }
        return resolvesOnlyPublicIPs(host: host)
    }

    private static func isForbiddenIPString(_ host: String) -> Bool {
        var v4 = in_addr()
        if inet_pton(AF_INET, host, &v4) == 1 {
            return isForbiddenV4(UInt32(bigEndian: v4.s_addr))
        }
        var v6 = in6_addr()
        if inet_pton(AF_INET6, host, &v6) == 1 {
            return isForbiddenV6(v6)
        }
        return false
    }

    private static func resolvesOnlyPublicIPs(host: String) -> Bool {
        var hints = addrinfo()
        hints.ai_family = AF_UNSPEC
        hints.ai_socktype = SOCK_STREAM
        var result: UnsafeMutablePointer<addrinfo>?
        guard getaddrinfo(host, nil, &hints, &result) == 0, let head = result else {
            return false
        }
        defer { freeaddrinfo(head) }
        var foundAny = false
        var current: UnsafeMutablePointer<addrinfo>? = head
        while let info = current {
            if info.pointee.ai_family == AF_INET, let addr = info.pointee.ai_addr {
                foundAny = true
                let sin = addr.withMemoryRebound(to: sockaddr_in.self, capacity: 1) { $0.pointee }
                if isForbiddenV4(UInt32(bigEndian: sin.sin_addr.s_addr)) { return false }
            } else if info.pointee.ai_family == AF_INET6, let addr = info.pointee.ai_addr {
                foundAny = true
                let sin6 = addr.withMemoryRebound(to: sockaddr_in6.self, capacity: 1) { $0.pointee }
                if isForbiddenV6(sin6.sin6_addr) { return false }
            }
            current = info.pointee.ai_next
        }
        return foundAny
    }

    private static func isForbiddenV4(_ ip: UInt32) -> Bool {
        let a = (ip >> 24) & 0xFF
        let b = (ip >> 16) & 0xFF
        let c = (ip >> 8) & 0xFF
        if a == 0 || a == 10 || a == 127 { return true }
        if a == 100 && (b & 0xC0) == 64 { return true }  // 100.64.0.0/10 CGNAT / Tailscale
        if a == 169 && b == 254 { return true }  // link-local / metadata
        if a == 172 && (b & 0xF0) == 16 { return true }
        if a == 192 && b == 168 { return true }
        if a == 192 && b == 0 && c == 2 { return true }
        if a == 198 && b == 51 && c == 100 { return true }
        if a == 203 && b == 0 && c == 113 { return true }
        if a >= 224 { return true }  // multicast / reserved / broadcast
        return false
    }

    private static func isForbiddenV6(_ addr: in6_addr) -> Bool {
        let bytes = withUnsafeBytes(of: addr) { Array($0) }
        guard bytes.count == 16 else { return true }
        // :: (unspecified) or ::1 (loopback)
        if bytes[0..<15].allSatisfy({ $0 == 0 }) && (bytes[15] == 0 || bytes[15] == 1) {
            return true
        }
        // ::ffff:0:0/96 (IPv4-mapped)
        if bytes[0..<10].allSatisfy({ $0 == 0 }) && bytes[10] == 0xFF && bytes[11] == 0xFF {
            let v4 =
                (UInt32(bytes[12]) << 24) | (UInt32(bytes[13]) << 16)
                | (UInt32(bytes[14]) << 8) | UInt32(bytes[15])
            return isForbiddenV4(v4)
        }
        // fc00::/7 (unique local), fe80::/10 (link-local), ff00::/8 (multicast)
        if (bytes[0] & 0xFE) == 0xFC { return true }
        if bytes[0] == 0xFE && (bytes[1] & 0xC0) == 0x80 { return true }
        if bytes[0] == 0xFF { return true }
        return false
    }
}

nonisolated private final class ExternalRedirectGuard: NSObject, URLSessionTaskDelegate,
    @unchecked Sendable
{
    private let requireHTTPS: Bool
    private let lock = NSLock()
    private var hops = 0

    init(requireHTTPS: Bool) {
        self.requireHTTPS = requireHTTPS
    }

    func urlSession(
        _ session: URLSession,
        task: URLSessionTask,
        willPerformHTTPRedirection response: HTTPURLResponse,
        newRequest request: URLRequest,
        completionHandler: @escaping (URLRequest?) -> Void
    ) {
        let allowedCount: Bool = lock.withLock {
            hops += 1
            return hops <= ExternalImagePolicy.maxRedirects
        }
        guard allowedCount, let url = request.url,
            ExternalImagePolicy.isAllowed(url, requireHTTPS: requireHTTPS)
        else {
            completionHandler(nil)
            return
        }
        var sanitized = request
        sanitized.httpShouldHandleCookies = false
        completionHandler(sanitized)
    }
}
