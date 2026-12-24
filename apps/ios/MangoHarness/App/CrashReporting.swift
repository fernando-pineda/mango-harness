import Foundation
import HarnessPresentation
import OSLog
import Sentry

nonisolated enum CrashReporting {
    private static let logger = Logger(
        subsystem: "app.mango.harness.ios", category: "CrashReporting")

    static func start(skipDemo: Bool) {
        guard !skipDemo else { return }
        #if DEBUG
            let isDebug = true
        #else
            let isDebug = false
        #endif
        let isSandboxReceipt = Bundle.main.appStoreReceiptURL?.lastPathComponent == "sandboxReceipt"
        guard
            let config = CrashReportingConfig.resolve(
                infoDictionary: Bundle.main.infoDictionary ?? [:],
                isDebug: isDebug,
                isSandboxReceipt: isSandboxReceipt
            )
        else {
            logger.debug("Crash reporting disabled (no MHSentryDSN configured)")
            return
        }

        SentrySDK.start { options in
            options.dsn = config.dsn
            options.environment = config.environment
            options.releaseName = config.releaseName
            options.dist = config.dist

            // Privacy-first, zero-swizzling crash-only configuration:
            // capture native crashes, app hangs, watchdog terminations and MetricKit diagnostics
            // without session analytics, network tracking, screenshots or view hierarchies.
            options.sendDefaultPii = false
            options.attachScreenshot = false
            options.attachViewHierarchy = false
            options.attachStacktrace = true
            options.enableCrashHandler = true
            options.enableAppHangTracking = true
            options.enableWatchdogTerminationTracking = true
            options.enableMetricKit = true
            options.enableAutoSessionTracking = false
            options.enableAutoPerformanceTracing = false
            options.enableUIViewControllerTracing = false
            options.enableUserInteractionTracing = false
            options.enableNetworkTracking = false
            options.enableNetworkBreadcrumbs = false
            options.enableCaptureFailedRequests = false
            options.enableFileIOTracing = false
            options.enableCoreDataTracing = false
            options.enableAutoBreadcrumbTracking = false
            options.enableSwizzling = false
            options.tracesSampleRate = nil
            options.beforeSend = Self.scrub
        }
        logger.info(
            "Crash reporting initialized release=\(config.releaseName, privacy: .public) env=\(config.environment, privacy: .public)"
        )
    }

    static func scrub(_ event: Event) -> Event? {
        event.user = nil
        event.serverName = nil
        event.request = nil
        if let message = event.message {
            let formatted = CrashReportScrubber.sanitize(message.formatted)
            let sanitized = SentryMessage(formatted: formatted)
            if let raw = message.message {
                sanitized.message = CrashReportScrubber.sanitize(raw)
            }
            event.message = sanitized
        }
        if let exceptions = event.exceptions {
            for exception in exceptions {
                if let value = exception.value {
                    exception.value = CrashReportScrubber.sanitize(value)
                }
            }
        }
        if let breadcrumbs = event.breadcrumbs {
            for breadcrumb in breadcrumbs {
                if let text = breadcrumb.message {
                    breadcrumb.message = CrashReportScrubber.sanitize(text)
                }
                if let data = breadcrumb.data {
                    breadcrumb.data = sanitizeDictionary(data)
                }
            }
        }
        if let extra = event.extra {
            event.extra = sanitizeDictionary(extra)
        }
        if let tags = event.tags {
            event.tags = tags.mapValues { CrashReportScrubber.sanitize($0) }
        }
        if let context = event.context {
            event.context = context.mapValues { sanitizeDictionary($0) }
        }
        return event
    }

    private static func sanitizeDictionary(_ dict: [String: Any]) -> [String: Any] {
        dict.mapValues { sanitizeValue($0) }
    }

    private static func sanitizeValue(_ value: Any) -> Any {
        switch value {
        case let text as String:
            return CrashReportScrubber.sanitize(text)
        case let dict as [String: Any]:
            return sanitizeDictionary(dict)
        case let array as [Any]:
            return array.map { sanitizeValue($0) }
        default:
            return value
        }
    }
}
