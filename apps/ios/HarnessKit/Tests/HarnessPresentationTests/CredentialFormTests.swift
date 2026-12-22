import Foundation
import HarnessPresentation
import HarnessProtocol
import Testing

struct CredentialFormTests {
    private typealias Credential = Connectors.Credential

    private func form(
        _ asked: [Credential], _ values: [Credential: String] = [:], usesToken: Bool = false
    ) -> CredentialForm {
        var form = CredentialForm(asking: asked)
        form.usesToken = usesToken
        for (credential, value) in values { form[credential] = value }
        return form
    }

    @Test func asksExactlyForWhatIsMissing() {
        let missing: [Credential] = [.header("X-Api-Key"), .variable("DATABASE_URL"), .scopes]
        #expect(form(missing).fields == missing)
        #expect(!form(missing).offersToken)
    }

    @Test func aTokenReplacesOnlyTheClient() {
        let missing: [Credential] = [.clientId, .clientSecret, .scopes]
        #expect(form(missing).offersToken)
        #expect(form(missing, usesToken: true).fields == [.token, .scopes])
        #expect(!form([.clientSecret]).offersToken)
        #expect(!form([.token]).offersToken)
    }

    private func server(
        missing: [Credential], stored: [Credential] = [], connected: Bool = false,
        page: String? = nil
    ) throws -> Connectors.Server {
        let json = #"{"id":"notes","transport":"remote"}"#
        var server = try Wire.decoder().decode(Connectors.Server.self, from: Data(json.utf8))
        (server.missing, server.credentials) = (missing, stored)
        (server.connected, server.authorizationUrl) = (connected, page)
        return server
    }

    @Test func aRefusedValueCanBeRemoved() throws {
        var form = form([.clientId, .clientSecret], [.token: "bad"], usesToken: true)
        form.follow(try server(missing: [.token], stored: [.token]))
        #expect(form.fields == [.token])
        #expect(form[.token] == "")
        #expect(form.isComplete)
        #expect(try #require(form.credentials()).token == "")
        form.follow(try server(missing: [.clientId, .clientSecret]))
        #expect(form.offersToken)
        #expect(!form.usesToken)
        #expect(!form.isComplete)
    }

    @Test func theFormKeepsWhatWasTypedWhileTheServerTriesIt() throws {
        var form = form([.token], [.token: "typed"])
        form.follow(try server(missing: [], stored: [.token]))
        #expect(form[.token] == "typed")
        form.follow(try server(missing: [.token], stored: [.token]))
        #expect(form[.token] == "typed")
        form.follow(try server(missing: [.scopes], stored: [.token]))
        #expect(form.fields == [.scopes])
        #expect(form[.token] == "")
    }

    @Test func aServerSaysWhetherItNeedsTheForm() throws {
        #expect(try server(missing: [.clientId, .clientSecret]).needsCredentials)
        #expect(try !server(missing: [.clientSecret], stored: [.clientId]).needsCredentials)
        let refused = try server(missing: [.clientSecret], stored: [.clientId, .clientSecret])
        #expect(refused.needsCredentials)
        #expect(refused.refused == [.clientSecret])
        #expect(try !server(missing: [.token], connected: true).needsCredentials)
        #expect(try server(missing: []).isWaitingForCredentials)
        #expect(try !server(missing: [], connected: true).isWaitingForCredentials)
        #expect(try !server(missing: [], page: "https://a.example").isWaitingForCredentials)
    }

    @Test func onlyTheClientSecretMayStayEmpty() {
        #expect(!form([.clientId, .clientSecret], [.clientSecret: "s"]).isComplete)
        #expect(form([.clientId, .clientSecret], [.clientId: "id"]).isComplete)
        #expect(!form([.token], [.token: "  "]).isComplete)
    }

    @Test func sendsEveryFieldInItsPlace() throws {
        let values: [Credential: String] = [
            .clientId: " id ", .clientSecret: "secret\n", .scopes: "read, write  admin",
            .header("X-Api-Key"): "h", .variable("A"): "1", .variable("B"): "2",
        ]
        let sent = try #require(form(Array(values.keys), values).credentials())
        #expect(sent.clientId == "id")
        #expect(sent.clientSecret == "secret")
        #expect(sent.token == nil)
        #expect(sent.scopes == ["read", "write", "admin"])
        #expect(sent.headers == ["X-Api-Key": "h"])
        #expect(sent.variables == ["A": "1", "B": "2"])
    }

    @Test func aHiddenFieldIsNeverSent() throws {
        let both = form(
            [.clientId, .clientSecret], [.clientId: "id", .token: "t"], usesToken: true)
        let sent = try #require(both.credentials())
        #expect(sent.clientId == nil)
        #expect(sent.token == "t")
    }

    @Test func anEmptySecretForgetsOnlyAStoredOne() throws {
        var client = form([.clientId, .clientSecret], [.clientId: "id"])
        #expect(try #require(client.credentials()).clientSecret == nil)
        client.follow(try server(missing: [.clientId, .clientSecret], stored: [.clientSecret]))
        #expect(try #require(client.credentials()).clientSecret == "")
        #expect(form([]).credentials() == nil)
    }

    @Test func onlyTheClientIdAndTheScopesAreShown() {
        let all: [Credential] = [
            .clientId, .clientSecret, .token, .scopes, .header("a"), .variable("b"),
        ]
        #expect(all.filter { !$0.isSecret } == [.clientId, .scopes])
    }
}
