import Foundation
import Testing

@testable import HarnessSync

struct VendorReturnTests {
    private func vendor(
        redirect: String = "http%3A%2F%2Flocalhost%3A8080%2Foauth%2Fcallback",
        state: String = "&state=xyz"
    ) -> VendorReturn? {
        VendorReturn(
            authorization: URL(
                string: "https://vendor.example/authorize?redirect_uri=\(redirect)\(state)")!)
    }

    private func get(_ target: String) -> Data {
        Data("GET \(target) HTTP/1.1\r\nHost: x\r\n\r\n".utf8)
    }

    @Test func readsWhereTheVendorReturns() throws {
        #expect(try #require(vendor()).port == 8080)
        #expect(vendor(redirect: "https%3A%2F%2Fexample.com%2Fcallback") == nil)
        #expect(vendor(redirect: "http%3A%2F%2F100.64.0.7%3A8080%2Fcallback") == nil)
        #expect(vendor(state: "") == nil)
        #expect(vendor(state: "&state=a&state=b") == nil)
    }

    @Test func acceptsOnlyTheAnswerToThisSignIn() throws {
        let vendor = try #require(vendor())
        #expect(
            vendor.callback(get("/oauth/callback?code=a%2Bb&state=xyz"))
                == "http://localhost:8080/oauth/callback?code=a%2Bb&state=xyz")
        #expect(vendor.callback(get("/oauth/callback?code=a&state=other")) == nil)
        #expect(vendor.callback(get("/oauth/callback?code=a")) == nil)
        #expect(vendor.callback(get("/favicon.ico")) == nil)
        #expect(vendor.callback(Data("POST /oauth/callback?state=xyz HTTP/1.1".utf8)) == nil)
        #expect(vendor.callback(Data()) == nil)
    }
}
