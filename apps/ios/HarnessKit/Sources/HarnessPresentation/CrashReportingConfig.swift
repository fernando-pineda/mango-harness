import Foundation

/// Configuration for optional iOS crash reporting resolved from `Info.plist`.
/// Secrets never live in the repository: release builds inject `MHSentryDSN` at archive time.
public struct CrashReportingConfig: Equatable, Sendable {
    public let dsn: String
    public let environment: String
    public let releaseName: String
    public let dist: String

    public init(dsn: String, environment: String, releaseName: String, dist: String) {
        self.dsn = dsn
        self.environment = environment
        self.releaseName = releaseName
        self.dist = dist
    }

    public static func resolve(
        infoDictionary: [String: Any],
        isDebug: Bool,
        isSandboxReceipt: Bool
    ) -> CrashReportingConfig? {
        guard let rawDsn = infoDictionary["MHSentryDSN"] as? String,
            let dsn = validatedDSN(rawDsn)
        else { return nil }

        let explicitEnv =
            (infoDictionary["MHSentryEnvironment"] as? String)?
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let environment: String
        if let explicitEnv, !explicitEnv.isEmpty, !explicitEnv.contains("$(") {
            environment = explicitEnv
        } else if isDebug {
            environment = "debug"
        } else if isSandboxReceipt {
            environment = "testflight"
        } else {
            environment = "production"
        }

        let bundleId =
            (infoDictionary["CFBundleIdentifier"] as? String)
            .flatMap { $0.isEmpty ? nil : $0 } ?? "app.mango.harness.ios"
        let version =
            (infoDictionary["CFBundleShortVersionString"] as? String)
            .flatMap { $0.isEmpty ? nil : $0 } ?? "0"
        let build =
            (infoDictionary["CFBundleVersion"] as? String)
            .flatMap { $0.isEmpty ? nil : $0 } ?? "0"

        return CrashReportingConfig(
            dsn: dsn,
            environment: environment,
            releaseName: "\(bundleId)@\(version)+\(build)",
            dist: build
        )
    }

    public static func validatedDSN(_ raw: String) -> String? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, !trimmed.contains("$("),
            let components = URLComponents(string: trimmed),
            components.scheme?.lowercased() == "https",
            let user = components.user, !user.isEmpty,
            let host = components.host, !host.isEmpty
        else { return nil }
        let projectId = components.path.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        guard !projectId.isEmpty else { return nil }
        return trimmed
    }
}

/// Strips private addresses, pairing links, URLs, and bearer tokens from crash payload strings
/// before they leave the device.
public enum CrashReportScrubber {
    private static let rawPatterns:
        [(pattern: String, options: NSRegularExpression.Options, replacement: String)] = [
            (#"mangoharness://\S+"#, [.caseInsensitive], "[redacted-link]"),
            (#"(?:https?|wss?)://\S+"#, [.caseInsensitive], "[redacted-url]"),
            (#"\b(?:[a-z0-9-]+\.)+ts\.net\b"#, [.caseInsensitive], "[redacted-host]"),
            (#"\b(?:\d{1,3}\.){3}\d{1,3}\b"#, [], "[redacted-ip]"),
            (#"\b(?:fd[0-9a-f]{2}|fe80):[0-9a-f:]+\b"#, [.caseInsensitive], "[redacted-ip]"),
            (#"\bBearer\s+[A-Za-z0-9._~+/=-]+"#, [.caseInsensitive], "Bearer [redacted]"),
        ]

    private static let patterns: [(regex: NSRegularExpression, replacement: String)] =
        rawPatterns.compactMap { entry in
            guard
                let regex = try? NSRegularExpression(
                    pattern: entry.pattern, options: entry.options)
            else { return nil }
            return (regex, entry.replacement)
        }

    public static func sanitize(_ text: String) -> String {
        guard !text.isEmpty else { return text }
        var output = text
        for (regex, replacement) in patterns {
            let range = NSRange(output.startIndex..<output.endIndex, in: output)
            output = regex.stringByReplacingMatches(
                in: output, options: [], range: range, withTemplate: replacement)
        }
        return output
    }
}
