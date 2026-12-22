import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

struct CredentialsSheet: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    let id: String
    @State private var form = CredentialForm()
    @State private var isSending = false

    private var server: Connectors.Server? {
        client.workspace.connectors.servers.first { $0.id == id }
    }

    var body: some View {
        SheetForm(
            title: "Connect \(server?.name ?? id)", action: "Connect", isSending: isSending,
            isReady: form.isComplete, onSend: send
        ) {
            CredentialFields(form: $form, refused: server?.refused ?? [])
            if form.offersToken {
                Button(form.usesToken ? "Use a client ID" : "Use a token instead") {
                    form.usesToken.toggle()
                }
                .buttonStyle(.plain)
                .type(15, .medium)
                .foregroundStyle(Theme.blue)
                .frame(minHeight: 44)
            }
            Help(text: "They go to your daemon and are not kept on this phone.")
        }
        .onChange(of: server, initial: true) {
            guard let server, server.isWaitingForCredentials else { return dismiss() }
            form.follow(server)
        }
    }

    private func send() {
        let command = Command.connectors(.connect(server: id, credentials: form.credentials()))
        isSending = true
        Task {
            _ = await app.attempt(command)
            isSending = false
            if server?.refused.isEmpty == false {
                AccessibilityNotification.Announcement(app.words(CredentialFields.refusal)).post()
            }
        }
    }
}

struct AddServerSheet: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    let onAdded: (Connectors.Server?) -> Void
    @State private var name = ""
    @State private var target = ""
    @State private var form = CredentialForm()
    @State private var isSending = false
    @State private var isNaming = false
    @State private var isOpen = true
    @State private var naming = Naming.header
    @State private var key = ""

    private enum Naming {
        case header, variable
    }

    var body: some View {
        SheetForm(
            title: "Add server", action: "Add", isSending: isSending,
            isReady: !target.trimmingCharacters(in: .whitespaces).isEmpty, onSend: send
        ) {
            LineField(label: "Name", text: $name)
            VStack(alignment: .leading, spacing: 7) {
                LineField(label: "URL or command", text: $target, isCode: true)
                Help(text: "A command runs on the computer where the daemon lives.")
            }
            CredentialFields(form: $form)
            Menu {
                Button("Token") { form.ask(for: .token) }
                Button("Client ID and secret") {
                    form.ask(for: .clientId)
                    form.ask(for: .clientSecret)
                }
                Button("Scopes") { form.ask(for: .scopes) }
                Button("Header") { (naming, key, isNaming) = (.header, "", true) }
                Button("Environment variable") { (naming, key, isNaming) = (.variable, "", true) }
            } label: {
                Text("+ Add credential").type(15, .medium).foregroundStyle(Theme.blue)
                    .frame(minHeight: 44)
                    .contentShape(.rect)
            }
        }
        .onDisappear { isOpen = false }
        .alert(naming == .header ? "Header" : "Environment variable", isPresented: $isNaming) {
            TextField("Name", text: $key)
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
            Button("Cancel", role: .cancel) {}
            Button("Add") {
                let key = key.trimmingCharacters(in: .whitespaces)
                if !key.isEmpty { form.ask(for: naming == .header ? .header(key) : .variable(key)) }
            }
        }
    }

    private func send() {
        let known = Set(client.workspace.connectors.servers.map(\.id))
        let command = Command.connectors(
            .addServer(
                name: name.isEmpty ? nil : name, target: target, credentials: form.credentials()))
        isSending = true
        Task {
            if await app.attempt(command, done: "Server added"), isOpen {
                let added = client.workspace.connectors.servers.filter { !known.contains($0.id) }
                onAdded(added.count == 1 ? added[0] : nil)
            }
            isSending = false
        }
    }
}

private struct CredentialFields: View {
    static let refusal: LocalizedStringResource =
        "The server refused the saved value. Enter it again, or leave it empty to remove it."

    @Binding var form: CredentialForm
    var refused: [Connectors.Credential] = []

    var body: some View {
        ForEach(form.fields, id: \.self) { credential in
            VStack(alignment: .leading, spacing: 7) {
                LineField(
                    label: credential.label, text: $form[credential], isCode: true,
                    isSecret: credential.isSecret)
                if refused.contains(credential) {
                    Text(Self.refusal).type(13.5).lineSpacing(2).foregroundStyle(Theme.red)
                } else if credential == .clientSecret {
                    Help(text: "Leave it empty if there is none.")
                } else if credential == .scopes {
                    Help(text: "Separated by spaces.")
                }
            }
        }
    }
}

private struct SheetForm<Fields: View>: View {
    let title: LocalizedStringKey
    let action: LocalizedStringKey
    let isSending: Bool
    let isReady: Bool
    let onSend: () -> Void
    @ViewBuilder let fields: Fields

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                Text(title).type(20, .bold).foregroundStyle(Theme.text)
                    .accessibilityAddTraits(.isHeader)
                Group { fields }.disabled(isSending)
                Button(action: onSend) {
                    if isSending { ProgressView().tint(.white) } else { Text(action) }
                }
                .buttonStyle(ActionButtonStyle(kind: .go))
                .disabled(isSending || !isReady)
                .accessibilityLabel(action)
            }
            .padding(.horizontal, 16)
            .padding(.top, 28)
            .padding(.bottom, 20)
        }
        .scrollBounceBehavior(.basedOnSize)
        .scrollDismissesKeyboard(.interactively)
        .toast()
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
        .presentationCornerRadius(22)
        .presentationBackground(Theme.canvas)
    }
}

extension Connectors.Credential {
    fileprivate var label: LocalizedStringKey {
        switch self {
        case .clientId: "Client ID"
        case .clientSecret: "Client secret"
        case .token: "Token"
        case .scopes: "Scopes"
        case .header(let name), .variable(let name): "\(name)"
        }
    }
}
