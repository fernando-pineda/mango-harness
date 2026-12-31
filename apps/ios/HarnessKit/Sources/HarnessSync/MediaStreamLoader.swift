import AVFoundation
import Foundation
import OSLog
import ObjectiveC
import UniformTypeIdentifiers

public enum MediaStreamError: Error, Equatable, Sendable {
    case fsError(FsReadError)
    case httpStatus(Int)
    case contentChanged
    case network(String)
    case invalidURL
    case unsupportedFormat

    public var isTerminalServerOrFormatError: Bool {
        switch self {
        case .fsError(let err):
            switch err {
            case .notFound, .outsideAllowed, .permissionDenied, .isDirectory, .notAFile,
                .invalidPath, .unsupportedMedia, .tooLarge:
                return true
            case .offline, .unreadable:
                return false
            }
        case .httpStatus(let status):
            return [401, 403, 404, 413, 415, 416].contains(status)
        case .contentChanged, .unsupportedFormat:
            return true
        case .network, .invalidURL:
            return false
        }
    }
}

public final class AuthenticatedMediaResourceLoader: NSObject, AVAssetResourceLoaderDelegate,
    URLSessionDataDelegate, @unchecked Sendable
{
    public static let httpScheme = "mhmedia-http"
    public static let httpsScheme = "mhmedia-https"
    public static let errorDomain = "app.mango.harness.media-stream"
    public static let maxLocalFallbackBytes: UInt64 = 64 * 1024 * 1024

    private static let maxErrorBodyBytes = 4096
    private static let log = Logger(subsystem: "app.mango.harness.ios", category: "InlineVideo")
    nonisolated(unsafe) private static var loaderAssociationKey: UInt8 = 0

    private static let unsupportedExtensions: Set<String> = [
        "webm", "mkv", "avi", "ogv", "flv", "wmv",
    ]

    private let endpoint: Endpoint
    private let mimeHint: String?
    private let queue = DispatchQueue(label: "app.mango.harness.media-stream-loader")
    private let stateLock = NSLock()
    private var lastFailure: MediaStreamError?
    private var session: URLSession!
    private let delegateProxy: SessionDelegateProxy

    // Accessed strictly on `queue`.
    private var transfers: [Int: ActiveTransfer] = [:]
    private var hasReceivedInitialMediaResponse = false
    private var cachedStrongETag: String?
    private var cachedLastModified: String?
    private var cachedTotalLength: Int64?
    private var isInvalidated = false

    private final class ActiveTransfer {
        let loadingRequest: AVAssetResourceLoadingRequest
        let task: URLSessionDataTask
        let realURL: URL
        let requestedRangeStart: Int64
        let requestedRangeEnd: Int64?
        let wantsAllToEnd: Bool
        let sentIfRange: Bool
        var hasReceivedResponse = false
        var responseStartOffset: Int64 = 0
        var receivedResponseBytes: Int64 = 0
        var respondedBytes: Int64 = 0
        var errorStatus: Int?
        var errorBody = Data()
        var finished = false

        init(
            loadingRequest: AVAssetResourceLoadingRequest,
            task: URLSessionDataTask,
            realURL: URL,
            requestedRangeStart: Int64,
            requestedRangeEnd: Int64?,
            wantsAllToEnd: Bool,
            sentIfRange: Bool
        ) {
            self.loadingRequest = loadingRequest
            self.task = task
            self.realURL = realURL
            self.requestedRangeStart = requestedRangeStart
            self.requestedRangeEnd = requestedRangeEnd
            self.wantsAllToEnd = wantsAllToEnd
            self.sentIfRange = sentIfRange
        }
    }

    private final class SessionDelegateProxy: NSObject, URLSessionDataDelegate, @unchecked Sendable
    {
        private let lock = NSLock()
        private weak var _owner: AuthenticatedMediaResourceLoader?

        var owner: AuthenticatedMediaResourceLoader? {
            get {
                lock.lock()
                defer { lock.unlock() }
                return _owner
            }
            set {
                lock.lock()
                defer { lock.unlock() }
                _owner = newValue
            }
        }

        func urlSession(
            _ session: URLSession,
            dataTask: URLSessionDataTask,
            didReceive response: URLResponse,
            completionHandler: @escaping (URLSession.ResponseDisposition) -> Void
        ) {
            guard let owner else {
                completionHandler(.cancel)
                return
            }
            owner.urlSession(
                session, dataTask: dataTask, didReceive: response,
                completionHandler: completionHandler)
        }

        func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
            owner?.urlSession(session, dataTask: dataTask, didReceive: data)
        }

        func urlSession(
            _ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?
        ) {
            owner?.urlSession(session, task: task, didCompleteWithError: error)
        }
    }

    public init(
        endpoint: Endpoint,
        mimeHint: String? = nil,
        sessionConfiguration: URLSessionConfiguration? = nil
    ) {
        self.endpoint = endpoint
        self.mimeHint = mimeHint
        self.delegateProxy = SessionDelegateProxy()
        super.init()

        let config: URLSessionConfiguration
        if let sessionConfiguration {
            config = sessionConfiguration
        } else {
            let ephemeral = URLSessionConfiguration.ephemeral
            ephemeral.timeoutIntervalForRequest = 30
            ephemeral.httpShouldSetCookies = false
            config = ephemeral
        }

        let delegateQueue = OperationQueue()
        delegateQueue.name = "app.mango.harness.media-stream-loader.delegate"
        delegateQueue.maxConcurrentOperationCount = 1
        delegateQueue.underlyingQueue = queue

        self.delegateProxy.owner = self
        self.session = URLSession(
            configuration: config, delegate: delegateProxy, delegateQueue: delegateQueue)
    }

    deinit {
        delegateProxy.owner = nil
        session?.invalidateAndCancel()
    }

    public static func customURL(from url: URL) -> URL? {
        guard var components = URLComponents(url: url, resolvingAgainstBaseURL: false),
            let scheme = components.scheme?.lowercased()
        else { return nil }
        switch scheme {
        case "http":
            components.scheme = httpScheme
        case "https":
            components.scheme = httpsScheme
        default:
            return nil
        }
        return components.url
    }

    public static func originalURL(from customURL: URL) -> URL? {
        guard var components = URLComponents(url: customURL, resolvingAgainstBaseURL: false),
            let scheme = components.scheme?.lowercased()
        else { return nil }
        switch scheme {
        case httpScheme:
            components.scheme = "http"
        case httpsScheme:
            components.scheme = "https"
        default:
            return nil
        }
        return components.url
    }

    public static func strongETag(_ raw: String?) -> String? {
        guard let trimmed = raw?.trimmingCharacters(in: .whitespacesAndNewlines),
            !trimmed.isEmpty,
            !trimmed.hasPrefix("W/"),
            !trimmed.hasPrefix("w/")
        else { return nil }
        return trimmed
    }

    public static func parseContentRangeTotalLength(_ header: String?) -> Int64? {
        parseContentRange(header)?.total
    }

    private static func parseContentRangeStartOffset(_ header: String?) -> Int64? {
        parseContentRange(header)?.start
    }

    private static func parseContentRange(_ header: String?) -> (start: Int64?, total: Int64?)? {
        guard let raw = header?.trimmingCharacters(in: .whitespacesAndNewlines), !raw.isEmpty
        else { return nil }
        let parts = raw.split(separator: " ", maxSplits: 1, omittingEmptySubsequences: true)
        guard parts.count == 2, parts[0].caseInsensitiveCompare("bytes") == .orderedSame else {
            return nil
        }
        let rangeAndTotal = parts[1].split(
            separator: "/", maxSplits: 1, omittingEmptySubsequences: false)
        guard rangeAndTotal.count == 2 else { return nil }

        let totalPart = rangeAndTotal[1].trimmingCharacters(in: .whitespaces)
        let total: Int64?
        if totalPart == "*" {
            total = nil
        } else if let parsed = Int64(totalPart), parsed >= 0 {
            total = parsed
        } else {
            return nil
        }

        let rangePart = rangeAndTotal[0].trimmingCharacters(in: .whitespaces)
        let start: Int64?
        if rangePart == "*" {
            start = nil
        } else {
            let bounds = rangePart.split(
                separator: "-", maxSplits: 1, omittingEmptySubsequences: false)
            guard bounds.count == 2,
                let parsedStart = Int64(bounds[0].trimmingCharacters(in: .whitespaces)),
                let parsedEnd = Int64(bounds[1].trimmingCharacters(in: .whitespaces)),
                parsedStart >= 0, parsedEnd >= parsedStart
            else { return nil }
            start = parsedStart
        }

        return (start, total)
    }

    public static func resolveUTI(
        mimeType: String?,
        fallbackMime: String? = nil,
        fileExtension: String? = nil,
        allowedContentTypes: [String]? = nil
    ) -> String? {
        let preferred =
            utiForMime(mimeType)
            ?? utiForMime(fallbackMime)
            ?? utiForExtension(fileExtension)

        guard let allowedContentTypes, !allowedContentTypes.isEmpty else {
            return preferred
        }
        guard let preferred else {
            return nil
        }
        if allowedContentTypes.contains(preferred) {
            return preferred
        }
        guard let preferredType = UTType(preferred) else {
            return nil
        }
        for candidate in allowedContentTypes {
            if let candidateType = UTType(candidate), candidateType.conforms(to: preferredType) {
                return candidate
            }
        }
        for candidate in allowedContentTypes {
            if let candidateType = UTType(candidate), preferredType.conforms(to: candidateType) {
                return candidate
            }
        }
        return nil
    }

    private static func utiForMime(_ raw: String?) -> String? {
        guard let raw else { return nil }
        let base =
            raw.split(separator: ";", maxSplits: 1, omittingEmptySubsequences: true)
            .first?
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .lowercased() ?? ""
        guard !base.isEmpty, base != "application/octet-stream", base != "binary/octet-stream" else {
            return nil
        }
        switch base {
        case "video/mp4":
            return AVFileType.mp4.rawValue
        case "video/quicktime":
            return AVFileType.mov.rawValue
        case "video/x-m4v":
            return AVFileType.m4v.rawValue
        default:
            if let type = UTType(mimeType: base), !type.identifier.hasPrefix("dyn.") {
                return type.identifier
            }
            return nil
        }
    }

    private static func utiForExtension(_ raw: String?) -> String? {
        guard let raw else { return nil }
        let ext = raw.trimmingCharacters(in: CharacterSet(charactersIn: ".")).lowercased()
        guard !ext.isEmpty else { return nil }
        switch ext {
        case "mp4":
            return AVFileType.mp4.rawValue
        case "mov":
            return AVFileType.mov.rawValue
        case "m4v":
            return AVFileType.m4v.rawValue
        default:
            if let type = UTType(filenameExtension: ext), !type.identifier.hasPrefix("dyn.") {
                return type.identifier
            }
            return nil
        }
    }

    public static func isNativelySupportedVideoExtension(_ fileName: String) -> Bool {
        let ext = (fileName as NSString).pathExtension.lowercased()
        if ext.isEmpty { return true }
        return !unsupportedExtensions.contains(ext)
    }

    public static func formatDiagnosticError(
        itemError: Error?,
        playerError: Error?,
        errorLogEvents: [(status: Int, domain: String, comment: String?)] = [],
        loaderFailure: MediaStreamError? = nil
    ) -> String {
        var parts: [String] = []
        if let itemError {
            parts.append("item=\(formatErrorChain(itemError))")
        }
        if let playerError {
            parts.append("player=\(formatErrorChain(playerError))")
        }
        for event in errorLogEvents {
            let comment = event.comment.map { sanitizeDiagnosticText($0) } ?? ""
            if comment.isEmpty {
                parts.append("log(status=\(event.status), domain=\(event.domain))")
            } else {
                parts.append(
                    "log(status=\(event.status), domain=\(event.domain), comment=\(comment))")
            }
        }
        if let loaderFailure {
            parts.append("loader=\(sanitizeDiagnosticText(String(describing: loaderFailure)))")
        }
        return parts.joined(separator: " | ")
    }

    public static func logInlineVideoEvent(_ message: String) {
        log.error("\(sanitizeDiagnosticText(message), privacy: .public)")
    }

    private static func formatErrorChain(_ error: Error) -> String {
        var segments: [String] = []
        var current: NSError? = error as NSError
        var depth = 0
        while let err = current, depth < 3 {
            let desc = sanitizeDiagnosticText(err.localizedDescription)
            segments.append("\(err.domain)(\(err.code)): \(desc)")
            current = err.userInfo[NSUnderlyingErrorKey] as? NSError
            depth += 1
        }
        return segments.joined(separator: " -> ")
    }

    private static func sanitizeDiagnosticText(_ input: String) -> String {
        var text = input
        text = text.replacingOccurrences(
            of: #"(?i)Bearer\s+[^\s,;]+"#,
            with: "Bearer [REDACTED]",
            options: .regularExpression
        )
        text = text.replacingOccurrences(
            of: #"(?i)([?&](?:token|access_token|auth|key|signature)=)[^&\s]+"#,
            with: "$1[REDACTED]",
            options: .regularExpression
        )
        return text
    }

    public static func makeAuthenticatedAsset(
        endpoint: Endpoint,
        path: String,
        mimeHint: String? = nil,
        sessionConfiguration: URLSessionConfiguration? = nil
    ) -> (asset: AVURLAsset, loader: AuthenticatedMediaResourceLoader)? {
        guard let realURL = endpoint.request(path).url,
            let customURL = customURL(from: realURL)
        else { return nil }

        let asset = AVURLAsset(url: customURL)
        let loader = AuthenticatedMediaResourceLoader(
            endpoint: endpoint, mimeHint: mimeHint, sessionConfiguration: sessionConfiguration)
        asset.resourceLoader.setDelegate(loader, queue: loader.queue)
        objc_setAssociatedObject(
            asset, &loaderAssociationKey, loader, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
        return (asset, loader)
    }

    public func currentFailure() -> MediaStreamError? {
        stateLock.lock()
        defer { stateLock.unlock() }
        return lastFailure
    }

    private func recordFailure(_ failure: MediaStreamError) {
        stateLock.lock()
        defer { stateLock.unlock() }
        lastFailure = failure
    }

    public func invalidate() {
        queue.async { [weak self] in
            guard let self, !self.isInvalidated else { return }
            self.isInvalidated = true
            let active = Array(self.transfers.values)
            self.transfers.removeAll()
            let cancelError = NSError(domain: NSURLErrorDomain, code: NSURLErrorCancelled)
            for transfer in active {
                transfer.task.cancel()
                if !transfer.finished,
                    !transfer.loadingRequest.isFinished,
                    !transfer.loadingRequest.isCancelled
                {
                    transfer.finished = true
                    transfer.loadingRequest.finishLoading(with: cancelError)
                }
            }
            self.delegateProxy.owner = nil
            self.session.invalidateAndCancel()
        }
    }

    // MARK: - AVAssetResourceLoaderDelegate

    public func resourceLoader(
        _ resourceLoader: AVAssetResourceLoader,
        shouldWaitForLoadingOfRequestedResource loadingRequest: AVAssetResourceLoadingRequest
    ) -> Bool {
        guard let requestURL = loadingRequest.request.url else {
            return false
        }
        guard let scheme = requestURL.scheme?.lowercased(),
            scheme == Self.httpScheme || scheme == Self.httpsScheme
        else {
            return false
        }

        if isInvalidated {
            if !loadingRequest.isFinished, !loadingRequest.isCancelled {
                loadingRequest.finishLoading(
                    with: NSError(domain: NSURLErrorDomain, code: NSURLErrorCancelled))
            }
            return true
        }

        guard let realURL = Self.originalURL(from: requestURL) else {
            let failure = MediaStreamError.invalidURL
            recordFailure(failure)
            loadingRequest.finishLoading(with: Self.makeNSError(for: failure))
            return true
        }

        var request = URLRequest(url: realURL)
        request.cachePolicy = .reloadIgnoringLocalCacheData
        request.setValue("Bearer \(endpoint.token)", forHTTPHeaderField: "Authorization")

        let ifRangeValue = cachedStrongETag ?? cachedLastModified
        if let ifRangeValue {
            request.setValue(ifRangeValue, forHTTPHeaderField: "If-Range")
        }

        let dataRequest = loadingRequest.dataRequest
        let requestedStart: Int64
        let requestedEnd: Int64?
        let wantsAllToEnd: Bool

        if let dataRequest {
            let start = max(dataRequest.requestedOffset, 0)
            requestedStart = start
            if dataRequest.requestsAllDataToEndOfResource {
                wantsAllToEnd = true
                requestedEnd = nil
                request.setValue("bytes=\(start)-", forHTTPHeaderField: "Range")
            } else if dataRequest.requestedLength > 0 {
                wantsAllToEnd = false
                let length = Int64(dataRequest.requestedLength)
                requestedEnd = start + length
                request.setValue("bytes=\(start)-\(start + length - 1)", forHTTPHeaderField: "Range")
            } else {
                wantsAllToEnd = false
                requestedEnd = start
                if loadingRequest.contentInformationRequest != nil {
                    request.setValue("bytes=0-1", forHTTPHeaderField: "Range")
                }
            }
        } else {
            requestedStart = 0
            requestedEnd = 0
            wantsAllToEnd = false
            request.setValue("bytes=0-1", forHTTPHeaderField: "Range")
        }

        let task = session.dataTask(with: request)
        let transfer = ActiveTransfer(
            loadingRequest: loadingRequest,
            task: task,
            realURL: realURL,
            requestedRangeStart: requestedStart,
            requestedRangeEnd: requestedEnd,
            wantsAllToEnd: wantsAllToEnd,
            sentIfRange: ifRangeValue != nil
        )
        transfers[task.taskIdentifier] = transfer
        task.resume()
        return true
    }

    public func resourceLoader(
        _ resourceLoader: AVAssetResourceLoader,
        didCancel loadingRequest: AVAssetResourceLoadingRequest
    ) {
        guard let (taskID, transfer) = transfers.first(where: { $0.value.loadingRequest === loadingRequest })
        else { return }
        transfer.finished = true
        transfers.removeValue(forKey: taskID)
        transfer.task.cancel()
    }

    // MARK: - URLSessionDataDelegate

    public func urlSession(
        _ session: URLSession,
        dataTask: URLSessionDataTask,
        didReceive response: URLResponse,
        completionHandler: @escaping (URLSession.ResponseDisposition) -> Void
    ) {
        guard let transfer = transfers[dataTask.taskIdentifier] else {
            completionHandler(.cancel)
            return
        }
        guard !transfer.finished,
            !transfer.loadingRequest.isFinished,
            !transfer.loadingRequest.isCancelled
        else {
            transfer.finished = true
            transfers.removeValue(forKey: dataTask.taskIdentifier)
            completionHandler(.cancel)
            return
        }

        guard let httpResponse = response as? HTTPURLResponse else {
            let failure = MediaStreamError.network("Non-HTTP media response")
            recordFailure(failure)
            finishTransfer(transfer, taskID: dataTask.taskIdentifier, error: Self.makeNSError(for: failure))
            completionHandler(.cancel)
            return
        }

        transfer.hasReceivedResponse = true
        let status = httpResponse.statusCode
        guard status == 200 || status == 206 else {
            transfer.errorStatus = status
            transfer.errorBody = Data()
            completionHandler(.allow)
            return
        }

        let contentRange = httpResponse.value(forHTTPHeaderField: "Content-Range")
        let responseStrongETag = Self.strongETag(httpResponse.value(forHTTPHeaderField: "ETag"))
        let rawLastModified = httpResponse.value(forHTTPHeaderField: "Last-Modified")?
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let responseLastModified = (rawLastModified?.isEmpty == false) ? rawLastModified : nil
        let responseTotalLength: Int64?
        if status == 206 {
            responseTotalLength = Self.parseContentRangeTotalLength(contentRange)
        } else if httpResponse.expectedContentLength > 0 {
            responseTotalLength = httpResponse.expectedContentLength
        } else {
            responseTotalLength = nil
        }

        if hasReceivedInitialMediaResponse {
            let ifRangeRejected = (status == 200 && transfer.sentIfRange)
            let etagMismatch: Bool
            if let expectedETag = cachedStrongETag {
                etagMismatch = (responseStrongETag != expectedETag)
            } else {
                etagMismatch = false
            }
            let totalLengthMismatch: Bool
            if let expectedTotal = cachedTotalLength, let responseTotalLength {
                totalLengthMismatch = (responseTotalLength != expectedTotal)
            } else {
                totalLengthMismatch = false
            }
            if ifRangeRejected || etagMismatch || totalLengthMismatch {
                let failure = MediaStreamError.contentChanged
                recordFailure(failure)
                Self.logInlineVideoEvent(
                    "Stream validator mismatch status=\(status) path=\(transfer.realURL.path) "
                        + "ifRangeRejected=\(ifRangeRejected) etagMismatch=\(etagMismatch) "
                        + "totalLengthMismatch=\(totalLengthMismatch)"
                )
                finishTransfer(
                    transfer, taskID: dataTask.taskIdentifier,
                    error: Self.makeNSError(for: failure))
                completionHandler(.cancel)
                return
            }
            if cachedTotalLength == nil, let responseTotalLength {
                cachedTotalLength = responseTotalLength
            }
        } else {
            hasReceivedInitialMediaResponse = true
            cachedStrongETag = responseStrongETag
            cachedLastModified = responseLastModified
            cachedTotalLength = responseTotalLength
        }

        if status == 206 {
            transfer.responseStartOffset =
                Self.parseContentRangeStartOffset(contentRange) ?? transfer.requestedRangeStart
        } else {
            transfer.responseStartOffset = 0
        }

        if let contentInfo = transfer.loadingRequest.contentInformationRequest {
            let headerMime = httpResponse.value(forHTTPHeaderField: "Content-Type") ?? httpResponse.mimeType
            let fileExtension = Self.fileExtension(for: transfer.realURL)
            if let uti = Self.resolveUTI(
                mimeType: headerMime,
                fallbackMime: mimeHint,
                fileExtension: fileExtension,
                allowedContentTypes: contentInfo.allowedContentTypes
            ) {
                contentInfo.contentType = uti
            }

            if let totalLength = responseTotalLength {
                contentInfo.contentLength = totalLength
            }

            let acceptRanges = httpResponse.value(forHTTPHeaderField: "Accept-Ranges")?
                .trimmingCharacters(in: .whitespacesAndNewlines)
            contentInfo.isByteRangeAccessSupported =
                (status == 206) || (acceptRanges?.caseInsensitiveCompare("bytes") == .orderedSame)
            contentInfo.isEntireLengthAvailableOnDemand = true
        }

        if transfer.loadingRequest.dataRequest == nil {
            finishTransfer(transfer, taskID: dataTask.taskIdentifier, error: nil)
            completionHandler(.cancel)
            return
        }
        if let requestedEnd = transfer.requestedRangeEnd, requestedEnd <= transfer.requestedRangeStart {
            finishTransfer(transfer, taskID: dataTask.taskIdentifier, error: nil)
            completionHandler(.cancel)
            return
        }

        completionHandler(.allow)
    }

    public func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
        guard let transfer = transfers[dataTask.taskIdentifier], !transfer.finished else { return }

        if transfer.errorStatus != nil {
            let remaining = Self.maxErrorBodyBytes - transfer.errorBody.count
            if remaining > 0 {
                transfer.errorBody.append(data.prefix(remaining))
            }
            return
        }

        guard !transfer.loadingRequest.isFinished, !transfer.loadingRequest.isCancelled else {
            transfer.finished = true
            transfers.removeValue(forKey: dataTask.taskIdentifier)
            dataTask.cancel()
            return
        }

        guard let dataRequest = transfer.loadingRequest.dataRequest else {
            finishTransfer(transfer, taskID: dataTask.taskIdentifier, error: nil)
            dataTask.cancel()
            return
        }

        let chunkLength = Int64(data.count)
        let chunkStart = transfer.responseStartOffset + transfer.receivedResponseBytes
        let chunkEnd = chunkStart + chunkLength
        transfer.receivedResponseBytes += chunkLength

        let sliceStart = max(chunkStart, transfer.requestedRangeStart)
        let sliceEnd = min(chunkEnd, transfer.requestedRangeEnd ?? chunkEnd)
        if sliceEnd > sliceStart {
            let lowerOffset = Int(sliceStart - chunkStart)
            let upperOffset = Int(sliceEnd - chunkStart)
            let lowerIndex = data.index(data.startIndex, offsetBy: lowerOffset)
            let upperIndex = data.index(data.startIndex, offsetBy: upperOffset)
            let slice = data[lowerIndex..<upperIndex]
            dataRequest.respond(with: slice)
            transfer.respondedBytes += Int64(slice.count)
        }

        if let requestedEnd = transfer.requestedRangeEnd,
            !transfer.wantsAllToEnd,
            chunkEnd >= requestedEnd
        {
            finishTransfer(transfer, taskID: dataTask.taskIdentifier, error: nil)
            dataTask.cancel()
        }
    }

    public func urlSession(
        _ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?
    ) {
        guard let transfer = transfers.removeValue(forKey: task.taskIdentifier) else { return }
        guard !transfer.finished else { return }
        transfer.finished = true

        if transfer.loadingRequest.isFinished || transfer.loadingRequest.isCancelled {
            return
        }

        if let status = transfer.errorStatus {
            let failure = Self.classifyHTTPError(status: status, body: transfer.errorBody)
            recordFailure(failure)
            Self.logInlineVideoEvent(
                "Stream HTTP failure status=\(status) path=\(transfer.realURL.path) failure=\(failure)"
            )
            transfer.loadingRequest.finishLoading(with: Self.makeNSError(for: failure))
            return
        }

        if let error {
            let nsError = error as NSError
            if nsError.domain != NSURLErrorDomain || nsError.code != NSURLErrorCancelled {
                recordFailure(.network(nsError.localizedDescription))
            }
            transfer.loadingRequest.finishLoading(with: error)
            return
        }

        if !transfer.hasReceivedResponse {
            let failure = MediaStreamError.network("Empty media response")
            recordFailure(failure)
            transfer.loadingRequest.finishLoading(with: Self.makeNSError(for: failure))
            return
        }

        transfer.loadingRequest.finishLoading()
    }

    private func finishTransfer(_ transfer: ActiveTransfer, taskID: Int, error: Error?) {
        guard !transfer.finished else { return }
        transfer.finished = true
        transfers.removeValue(forKey: taskID)
        guard !transfer.loadingRequest.isFinished, !transfer.loadingRequest.isCancelled else {
            return
        }
        if let error {
            transfer.loadingRequest.finishLoading(with: error)
        } else {
            transfer.loadingRequest.finishLoading()
        }
    }

    private static func fileExtension(for url: URL) -> String? {
        let pathExt = (url.path as NSString).pathExtension
        if !pathExt.isEmpty {
            return pathExt
        }
        if let components = URLComponents(url: url, resolvingAgainstBaseURL: false),
            let pathItem = components.queryItems?.first(where: { $0.name == "path" })?.value
        {
            let queryExt = (pathItem as NSString).pathExtension
            if !queryExt.isEmpty {
                return queryExt
            }
        }
        return nil
    }

    private static func classifyHTTPError(status: Int, body: Data) -> MediaStreamError {
        let fsError = SyncClient.decodeFsError(status: status, data: body)
        switch fsError {
        case .unreadable:
            return .httpStatus(status)
        default:
            return .fsError(fsError)
        }
    }

    private static func makeNSError(for failure: MediaStreamError) -> NSError {
        let code: Int
        let description: String
        switch failure {
        case .httpStatus(let status):
            code = status
            description = "HTTP \(status)"
        case .contentChanged:
            code = 412
            description = "Media file changed while streaming"
        case .fsError(let fsErr):
            switch fsErr {
            case .notFound: code = 404
            case .outsideAllowed, .permissionDenied: code = 403
            case .isDirectory, .notAFile, .invalidPath: code = 400
            case .unsupportedMedia: code = 415
            case .tooLarge: code = 413
            case .offline: code = NSURLErrorNotConnectedToInternet
            case .unreadable: code = NSURLErrorBadServerResponse
            }
            description = String(describing: fsErr)
        case .network(let message):
            code = NSURLErrorCannotLoadFromNetwork
            description = message
        case .invalidURL:
            code = NSURLErrorBadURL
            description = "Invalid media URL"
        case .unsupportedFormat:
            code = 415
            description = "Unsupported media format"
        }
        return NSError(
            domain: errorDomain,
            code: code,
            userInfo: [NSLocalizedDescriptionKey: description]
        )
    }
}
