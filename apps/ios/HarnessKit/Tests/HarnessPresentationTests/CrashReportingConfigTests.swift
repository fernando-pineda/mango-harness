import Foundation
import HarnessPresentation
import Testing

struct CrashReportingConfigTests {
    @Test func disabledWhenDSNIsMissingEmptyOrUnexpanded() {
        let cases: [[String: Any]] = [
            [:],
            ["MHSentryDSN": ""],
            ["MHSentryDSN": "   \n  "],
            ["MHSentryDSN": "$(MH_SENTRY_DSN)"],
            ["MHSentryDSN": "http://key@o1.ingest.sentry.io/42"],
            ["MHSentryDSN": "https://o1.ingest.sentry.io/42"],
            ["MHSentryDSN": "https://key@o1.ingest.sentry.io/"],
        ]
        for info in cases {
            #expect(
                CrashReportingConfig.resolve(
                    infoDictionary: info, isDebug: false, isSandboxReceipt: true) == nil)
        }
    }

    @Test func resolvesReleaseDistAndEnvironmentFromInfoDictionary() throws {
        let info: [String: Any] = [
            "MHSentryDSN": "  https://publickey@o123.ingest.us.sentry.io/456  ",
            "CFBundleIdentifier": "app.mango.harness.ios",
            "CFBundleShortVersionString": "0.0.16",
            "CFBundleVersion": "11",
        ]

        let testflight = try #require(
            CrashReportingConfig.resolve(
                infoDictionary: info, isDebug: false, isSandboxReceipt: true))
        #expect(testflight.dsn == "https://publickey@o123.ingest.us.sentry.io/456")
        #expect(testflight.environment == "testflight")
        #expect(testflight.releaseName == "app.mango.harness.ios@0.0.16+11")
        #expect(testflight.dist == "11")

        let prod = try #require(
            CrashReportingConfig.resolve(
                infoDictionary: info, isDebug: false, isSandboxReceipt: false))
        #expect(prod.environment == "production")

        let debug = try #require(
            CrashReportingConfig.resolve(
                infoDictionary: info, isDebug: true, isSandboxReceipt: false))
        #expect(debug.environment == "debug")

        var custom = info
        custom["MHSentryEnvironment"] = "staging"
        let overridden = try #require(
            CrashReportingConfig.resolve(
                infoDictionary: custom, isDebug: false, isSandboxReceipt: true))
        #expect(overridden.environment == "staging")
    }

    @Test func scrubberRedactsPrivateAddressesLinksAndTokens() {
        let raw =
            "Failed connecting to http://100.64.1.2:4870/v1/ws and hosts box.tail1234.ts.net "
            + "and sub.box.tail1234.ts.net at fd7a:115c:a1e0::1 "
            + "with Bearer abc.def-123== and link mangoharness://connect?url=x&code=secret "
            + "from 192.168.1.42 in BoardTheme.swift:125"
        let cleaned = CrashReportScrubber.sanitize(raw)
        #expect(!cleaned.contains("100.64.1.2"))
        #expect(!cleaned.contains("tail1234.ts.net"))
        #expect(!cleaned.contains("sub.box"))
        #expect(!cleaned.contains("fd7a:115c"))
        #expect(!cleaned.contains("abc.def-123"))
        #expect(!cleaned.contains("=="))
        #expect(!cleaned.contains("code=secret"))
        #expect(!cleaned.contains("192.168.1.42"))
        #expect(cleaned.contains("BoardTheme.swift:125"))
        #expect(cleaned.contains("Bearer [redacted]"))
        #expect(cleaned.contains("[redacted-link]"))
        #expect(cleaned.contains("[redacted-url]"))
        #expect(cleaned.contains("[redacted-host]"))
        #expect(cleaned.contains("[redacted-ip]"))
    }
}
