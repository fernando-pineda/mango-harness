import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

struct ConnectorsPage: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @State private var query = ""
    @State private var onlyActive = false
    @State private var form: Form?

    private enum Form: Identifiable {
        case add
        case credentials(String)

        var id: String {
            switch self {
            case .add: ""
            case .credentials(let server): server
            }
        }
    }

    var body: some View {
        let connectors = client.workspace.connectors
        SettingsScaffold(
            title: Text("Connectors"),
            subtitle: "Mango · one global endpoint shared by every agent"
        ) {
            VStack(alignment: .leading, spacing: 0) {
                Endpoint(url: connectors.gatewayUrl).padding(.top, 14)
                HStack(spacing: 4) {
                    Tab(title: "Servers", isOn: app.connectorsTab == 0) {
                        app.connectorsTab = 0
                    }
                    Tab(title: "Watchers", isOn: app.connectorsTab == 1) {
                        app.connectorsTab = 1
                    }
                    Spacer(minLength: 0)
                }
                .padding(.leading, -9)
                .padding(.top, 6)
                Hairline()

                if app.connectorsTab == 1 {
                    WatchersTabContent()
                } else {
                    SearchField(prompt: "Search servers or tools...", text: $query)
                        .padding(.top, 10)
                    HStack(spacing: 0) {
                        Tab(title: "Active servers", isOn: onlyActive) { onlyActive = true }
                        Tab(title: "All servers", isOn: !onlyActive) { onlyActive = false }
                        Spacer(minLength: 0)
                        Button("+ Add server") { form = .add }
                            .buttonStyle(OutlineButtonStyle())
                    }
                    .padding(.leading, -9)
                    .frame(minHeight: 48)
                    .padding(.top, 4)
                    .padding(.bottom, 2)
                    ForEach(shown(connectors.servers)) { server in
                        ServerRow(server: server) {
                            if form == nil {
                                form = server.isCustom ? .add : .credentials(server.id)
                            }
                        }
                    }
                }
            }
        }
        .sheet(item: $form) { form in
            switch form {
            case .add: AddServerSheet { ask(for: $0) }
            case .credentials(let id): CredentialsSheet(id: id)
            }
        }
    }

    private func ask(for server: Connectors.Server?) {
        form = server.flatMap { $0.needsCredentials ? .credentials($0.id) : nil }
    }

    private func shown(_ servers: [Connectors.Server]) -> [Connectors.Server] {
        let query = query.trimmingCharacters(in: .whitespaces)
        return servers.filter { server in
            (!onlyActive || server.connected)
                && (query.isEmpty
                    || ([server.name] + server.tools.map(\.name)).contains {
                        $0.localizedCaseInsensitiveContains(query)
                    })
        }
    }
}

private struct Endpoint: View {
    @Environment(AppModel.self) private var app
    let url: String

    var body: some View {
        Button {
            UIPasteboard.general.string = url
            app.notify("Endpoint copied")
        } label: {
            HStack {
                Text(url).mono(13.5).foregroundStyle(Theme.text2).lineLimit(1)
                Spacer(minLength: 8)
                Icon("copy", 16).foregroundStyle(Theme.muted)
            }
            .padding(.horizontal, 14)
            .frame(minHeight: 44)
            .overlay { RoundedRectangle(cornerRadius: 12).strokeBorder(Theme.line) }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Copy the Mango endpoint")
    }
}

struct ConnectorIcon: View {
    let id: String

    private static let known = [
        "github", "linear", "slack", "jira", "notion", "gcal", "sentry", "gmail", "stripe",
        "postgres",
    ]

    var body: some View {
        Image(decorative: "connector-\(Self.known.contains(id) ? id : "custom")")
            .resizable()
            .frame(width: 21, height: 21)
            .foregroundStyle(Theme.text2)
            .frame(width: 38, height: 38)
            .background(Theme.search, in: .rect(cornerRadius: 11))
            .accessibilityHidden(true)
    }
}

extension Connectors.Server {
    fileprivate var isCustom: Bool { id == "custom" }

    fileprivate var policy: Text {
        let allowed = tools.count(where: \.enabled)
        if allowed == tools.count { return Text("\(allowed) tools") }
        let blocked = Text("\(tools.count - allowed) blocked")
        return Text("\(Text("\(allowed) allowed")) · \(blocked)")
    }
}

private struct ServerRow: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    let server: Connectors.Server
    let onAsk: () -> Void
    @State private var isConnecting = false
    @State private var isDisconnecting = false

    var body: some View {
        HStack(spacing: 13) {
            ConnectorIcon(id: server.id)
            VStack(alignment: .leading, spacing: 0) {
                HStack(spacing: 4) {
                    Text(server.name).type(16, .semibold).foregroundStyle(Theme.text)
                    if server.added, !server.connected { options }
                }
                if server.connected {
                    HStack(spacing: 6) {
                        Dot(color: Theme.green)
                        server.policy.type(13)
                    }
                } else if server.needsCredentials {
                    HStack(spacing: 6) {
                        Dot(color: Theme.amber)
                        (server.refused.isEmpty
                            ? Text("Needs details to connect") : Text("Refused the saved details"))
                            .type(13)
                    }
                } else {
                    (server.isCustom ? Text("Remote URL or stdio") : Text(server.endpoint)).mono(
                        11.5)
                }
            }
            .lineLimit(1)
            .foregroundStyle(Theme.muted)
            Spacer(minLength: 0)
            if server.connected {
                Button {
                    app.settingsPath.append(.connector(server.id))
                } label: {
                    HStack(spacing: 6) {
                        Text("Manage").type(14.5, .medium).foregroundStyle(Theme.text2)
                        Icon("chevron-right", 13).foregroundStyle(Theme.muted.opacity(0.8))
                    }
                    .padding(.leading, 8)
                    .padding(.trailing, 2)
                    .frame(minHeight: 44)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Manage \(server.name)")
            } else if let link = URL.web(server.authorizationUrl) {
                AuthorizeButton(server: server, page: link)
            } else {
                Button(action: connect) {
                    if isConnecting { ProgressView() } else { Text("Connect") }
                }
                .buttonStyle(OutlineButtonStyle(height: 36, ink: Theme.text))
                .disabled(isConnecting)
                .accessibilityLabel("Connect \(server.name)")
            }
        }
        .frame(minHeight: 64)
        .modifier(DisconnectQuestion(server: server, isAsking: $isDisconnecting))
    }

    private var options: some View {
        Menu {
            Button("Disconnect", role: .destructive) { isDisconnecting = true }
        } label: {
            Icon("more", 18)
                .foregroundStyle(Theme.muted)
                .frame(width: 36, height: 20)
                .contentShape(.rect.inset(by: -12))
        }
        .accessibilityLabel("Options for \(server.name)")
    }

    private func connect() {
        guard !server.isCustom, !server.needsCredentials else { return onAsk() }
        isConnecting = true
        Task {
            _ = await app.attempt(.connectors(.connect(server: server.id)))
            isConnecting = false
            let now = client.workspace.connectors.servers.first { $0.id == server.id }
            if now?.needsCredentials == true { onAsk() }
        }
    }
}

private struct DisconnectQuestion: ViewModifier {
    @Environment(AppModel.self) private var app
    let server: Connectors.Server
    @Binding var isAsking: Bool

    func body(content: Content) -> some View {
        content.alert("Disconnect \(server.name)?", isPresented: $isAsking) {
            Button("Disconnect", role: .destructive) {
                Task {
                    let command = Command.connectors(.disconnect(server: server.id))
                    if await app.attempt(command) { app.leave(.connector(server.id)) }
                }
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            outcome
        }
    }

    private var outcome: Text {
        if server.added {
            Text("It leaves the list and its saved details are deleted.")
        } else if server.credentials.isEmpty {
            Text("Its saved session is deleted. It stays in the list.")
        } else {
            Text(
                "Its saved session is deleted. It stays in the list, with the details you entered.")
        }
    }
}

struct ConnectorPage: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    let id: String
    @State private var isDisconnecting = false

    var body: some View {
        if let server = client.workspace.connectors.servers.first(where: { $0.id == id }) {
            SettingsScaffold(title: Text(server.name), back: "Connectors") {
                Text(verbatim: "\(server.endpoint) · Global").mono(12.5).foregroundStyle(
                    Theme.text3
                )
                .padding(.top, 4)
                InfoRow(
                    title: Text("Exposed to every agent"),
                    note: Text(
                        "Mango exposes the allowed tools to every agent in the workspace."),
                    isLast: true
                ) {
                    toggle("Exposed to every agent", isOn: server.exposed) {
                        .setExposed(server: id, exposed: $0)
                    }
                }
                .padding(.top, 14)
                Text("Tools").type(13.5, .semibold).foregroundStyle(Theme.muted)
                    .padding(.top, 22)
                    .padding(.bottom, 6)
                    .accessibilityAddTraits(.isHeader)
                ForEach(server.tools) { tool in
                    Hairline()
                    HStack(spacing: 14) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(tool.name).mono(13, .semibold).foregroundStyle(Theme.text)
                            if tool.blocked {
                                Text("Blocked at the gateway").type(13).foregroundStyle(Theme.muted)
                            } else if !tool.description.isEmpty {
                                Text(tool.description).type(13).foregroundStyle(Theme.muted)
                            }
                        }
                        Spacer(minLength: 0)
                        toggle("Allow \(tool.name)", isOn: tool.enabled) {
                            .setToolEnabled(server: id, tool: tool.name, enabled: $0)
                        }
                        .disabled(tool.blocked)
                    }
                    .padding(.vertical, 9)
                    .frame(minHeight: 61)
                }
                Button("Disconnect \(server.name)") { isDisconnecting = true }
                    .buttonStyle(.plain)
                    .type(15, .medium)
                    .foregroundStyle(Theme.red)
                    .frame(minHeight: 44)
                    .padding(.top, 16)
                    .modifier(DisconnectQuestion(server: server, isAsking: $isDisconnecting))
            }
        } else {
            SettingsScaffold(title: Text("Connector"), back: "Connectors") {
                Text("This server no longer exists.").type(15).foregroundStyle(Theme.text3)
            }
        }
    }

    private func toggle(
        _ label: LocalizedStringKey, isOn: Bool, _ command: @escaping (Bool) -> Connectors.Command
    ) -> some View {
        Toggle(
            label,
            isOn: Binding {
                isOn
            } set: {
                app.perform(.connectors(command($0)))
            }
        )
        .labelsHidden()
        .tint(Theme.greenButton)
    }
}
