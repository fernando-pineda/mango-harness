import Foundation
import Testing

@testable import HarnessSync

struct EndpointTests {
    @Test func readsThePairingLink() {
        let link = PairingLink(
            " mangoharness://connect?url=http%3A%2F%2F100.64.0.7%3A4870&code=K7QF-2M9X\n")
        #expect(link?.daemon == URL(string: "http://100.64.0.7:4870"))
        #expect(link?.code == "K7QF-2M9X")
    }

    @Test func readsTailscaleIPv4PairingLink() {
        let link = PairingLink(
            "mangoharness://connect?url=http%3A%2F%2F100.64.0.7%3A4870&code=K7QF-2M9X")
        #expect(link?.daemon == URL(string: "http://100.64.0.7:4870"))
        #expect(link?.code == "K7QF-2M9X")
    }

    @Test func readsTailscaleServeHTTPSPairingLink() {
        let link = PairingLink(
            "mangoharness://connect?url=https%3A%2F%2Fmy-mac.tail1234.ts.net&code=K7QF-2M9X")
        #expect(link?.daemon == URL(string: "https://my-mac.tail1234.ts.net"))
        #expect(link?.code == "K7QF-2M9X")
    }

    @Test func readsMixedCasePairingLink() {
        let link = PairingLink(
            "MANGOHARNESS://CONNECT?url=HTTPS%3A%2F%2Fmy-mac.tail1234.ts.net&code=abc")
        #expect(link?.daemon == URL(string: "HTTPS://my-mac.tail1234.ts.net"))
        #expect(link?.code == "abc")
    }

    @Test(arguments: [
        "", "hola", "https://example.com",
        "mangoharness://connect?url=http%3A%2F%2F100.64.0.7%3A4870",
        "mangoharness://connect?url=http%3A%2F%2F100.64.0.7%3A4870&code=",
        "mangoharness://connect?url=file%3A%2F%2F%2Fetc&code=a",
        "mangoharness://other?url=http%3A%2F%2F100.64.0.7%3A4870&code=a",
    ])
    func refusesAnythingElse(_ text: String) {
        #expect(PairingLink(text) == nil)
    }

    private func link(to daemon: URL) throws -> PairingLink {
        let url = try #require(
            daemon.absoluteString.addingPercentEncoding(withAllowedCharacters: .alphanumerics))
        return try #require(PairingLink("mangoharness://connect?url=\(url)&code=K7QF"))
    }

    @Test func exchangesTheCodeForTheTokenOfThisPhone() async throws {
        let (requests, seen) = AsyncStream<String>.makeStream()
        let (listener, daemon) = try await answer(
            "200 OK", #"{"token":"t-1","device_id":"d-1"}"#
        ) { seen.yield($0) }
        defer { listener.cancel() }
        let endpoint = try await link(to: daemon).redeem(as: "iPhone de Fer")
        #expect(endpoint == Endpoint(url: daemon, token: "t-1", deviceID: "d-1"))
        let request = await requests.first { _ in true }
        #expect(request?.hasPrefix("POST /v1/pair HTTP/1.1") == true)
    }

    @Test func aUsedCodeIsRefused() async throws {
        let (listener, daemon) = try await answer("403 Forbidden")
        defer { listener.cancel() }
        await #expect(throws: PairingError.refused) {
            try await link(to: daemon).redeem(as: "iPhone")
        }
    }

    @Test(arguments: [("204 No Content", true), ("404 Not Found", false), ("403 Forbidden", false)])
    func onlyADaemonWithARelayCanNotify(status: String, canNotify: Bool) async throws {
        let (requests, seen) = AsyncStream<String>.makeStream()
        let (listener, daemon) = try await answer(status) { seen.yield($0) }
        defer { listener.cancel() }
        #expect(try await Endpoint(url: daemon, token: "t-1").canNotify() == canNotify)
        let request = try #require(await requests.first { _ in true })
        #expect(request.hasPrefix("GET /v1/push HTTP/1.1") && request.contains("Bearer t-1"))
    }

    @Test(arguments: ["http://100.64.0.7:4870", "http://mac.ts.net/harness", "http://mac.ts.net/"])
    func requestsKeepTheBasePathAndCarryTheToken(base: String) throws {
        let endpoint = Endpoint(url: try #require(URL(string: base)), token: "abc")
        let request = endpoint.request("/v1/ws?full=1")
        let root = base.hasSuffix("/") ? String(base.dropLast()) : base
        #expect(request.url?.absoluteString == "\(root)/v1/ws?full=1")
        #expect(request.value(forHTTPHeaderField: "Authorization") == "Bearer abc")
    }
}
