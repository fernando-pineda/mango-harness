import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

enum SettingsPage: Hashable {
    case general, chief, agents, projects, rules, providers, connectors, browser, machines
    case agent(String?)
    case project(String?)
    case connector(String)
}

struct SettingsSheet: View {
    @Environment(AppModel.self) private var app

    var body: some View {
        @Bindable var app = app
        NavigationStack(path: $app.settingsPath) {
            SettingsHome()
                .navigationDestination(for: SettingsPage.self) { page in
                    switch page {
                    case .general: GeneralPage()
                    case .chief: ChiefPage()
                    case .agents: AgentsSettingsPage()
                    case .agent(let id): AgentProfilePage(id: id)
                    case .projects: ProjectsPage()
                    case .project(let id): ProjectPage(id: id)
                    case .rules: RulesPage()
                    case .providers: ProvidersPage()
                    case .connectors: ConnectorsPage()
                    case .connector(let id): ConnectorPage(id: id)
                    case .browser: BrowserPage()
                    case .machines: MachinesPage()
                    }
                }
        }
        .presentationDetents([.large])
        .presentationDragIndicator(.visible)
        .presentationCornerRadius(24)
        .presentationBackground(Board.backgroundFull)
    }
}

struct SettingsScaffold<Action: View, Content: View>: View {
    @Environment(AppModel.self) private var app
    @Environment(\.dismiss) private var dismiss
    let title: Text
    var subtitle: LocalizedStringKey?
    var back: LocalizedStringKey = "Settings"
    @ViewBuilder var action: Action
    @ViewBuilder var content: Content

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 0) {
                Button {
                    dismiss()
                } label: {
                    HStack(spacing: 5) {
                        Icon("back", 19)
                        Text(back).type(16)
                    }
                    .foregroundStyle(Theme.text2)
                    .padding(.leading, 8)
                    .padding(.trailing, 10)
                    .frame(minHeight: 44)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Back to \(Text(back))")
                Spacer(minLength: 0)
                if Action.self == EmptyView.self {
                    CloseSettings()
                } else {
                    action.padding(.trailing, 10)
                }
            }
            .padding(.top, 14)
            .padding(.horizontal, 6)
            .frame(minHeight: 62)
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    title.type(26, .bold).foregroundStyle(Theme.text)
                        .accessibilityAddTraits(.isHeader)
                    if let subtitle {
                        Text(subtitle).type(14.5).foregroundStyle(Theme.text3).padding(.top, 4)
                    }
                    content
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 16)
                .padding(.top, 4)
                .padding(.bottom, 24)
            }
            .scrollIndicators(.hidden)
            .scrollDismissesKeyboard(.interactively)
        }
        .background(Board.backgroundFull)
        .toolbarVisibility(.hidden, for: .navigationBar)
    }
}

extension SettingsScaffold where Action == EmptyView {
    init(
        title: Text, subtitle: LocalizedStringKey? = nil, back: LocalizedStringKey = "Settings",
        @ViewBuilder content: () -> Content
    ) {
        self.init(
            title: title, subtitle: subtitle, back: back, action: { EmptyView() }, content: content)
    }
}

private struct CloseSettings: View {
    @Environment(AppModel.self) private var app

    var body: some View {
        BoardCloseButton(size: .sm, label: "Close Settings") { app.sheet = nil }
            .padding(.trailing, 10)
    }
}

struct InfoRow<Value: View>: View {
    @Environment(\.dynamicTypeSize) private var typeSize
    let title: Text
    let note: Text
    var isLast = false
    @ViewBuilder let value: Value

    var body: some View {
        let layout =
            typeSize.isAccessibilitySize
            ? AnyLayout(VStackLayout(alignment: .leading, spacing: 10))
            : AnyLayout(HStackLayout(spacing: 13))
        VStack(spacing: 0) {
            Hairline()
            layout {
                VStack(alignment: .leading, spacing: 1) {
                    title.type(16).foregroundStyle(Theme.text)
                    note.type(13.5).foregroundStyle(Theme.muted)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                value.type(14.5).foregroundStyle(Theme.muted).fixedSize()
            }
            .padding(.vertical, 12)
            .frame(minHeight: 73)
            if isLast { Hairline() }
        }
        .accessibilityElement(children: .contain)
    }
}

struct NavigationRow<Leading: View>: View {
    @Environment(AppModel.self) private var app
    let page: SettingsPage
    let value: Text
    @ViewBuilder let leading: Leading

    var body: some View {
        VStack(spacing: 0) {
            Hairline()
            Button {
                app.settingsPath.append(page)
            } label: {
                HStack(spacing: 13) {
                    leading
                    Spacer(minLength: 0)
                    value.type(14.5).foregroundStyle(Theme.muted)
                    Icon("chevron-right", 13).foregroundStyle(Theme.muted.opacity(0.8))
                }
                .lineLimit(1)
                .frame(minHeight: 53)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
        }
    }
}

struct SettingsHome: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client

    var body: some View {
        let settings = client.workspace.settings
        let connected = client.workspace.connectors.servers.count(where: \.connected)
        let watchers = client.workspace.connectors.watchers.count
        VStack(spacing: 0) {
            HStack {
                Text("Settings").type(26, .bold).foregroundStyle(Theme.text)
                    .accessibilityAddTraits(.isHeader)
                Spacer()
                CloseSettings()
            }
            .padding(.leading, 10)
            .padding(.top, 14)
            .padding(.horizontal, 6)
            .frame(minHeight: 62)
            ScrollView {
                VStack(spacing: 0) {
                    Button {
                        app.settingsPath.append(.chief)
                    } label: {
                        HStack(spacing: 14) {
                            ChiefAvatar(avatar: settings.chief.avatar, size: 58)
                            VStack(alignment: .leading, spacing: 2) {
                                Text(settings.chief.displayName).type(18, .bold)
                                    .foregroundStyle(Theme.text)
                                Text("Main agent · \(Providers.displayLabel(for: settings.chief.provider))")
                                    .type(14)
                                    .foregroundStyle(Theme.text3)
                            }
                            Spacer(minLength: 0)
                            Icon("chevron-right", 13).foregroundStyle(Theme.muted.opacity(0.8))
                        }
                        .padding(.top, 14)
                        .padding(.bottom, 18)
                        .contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                    row(.general, "general", "General", Text(settings.general.theme.label))
                    systemRow(
                        .agents, "person.2", "Agents",
                        Text(verbatim: "\(settings.agents.count)"))
                    row(
                        .projects, "projects", "Projects",
                        Text(verbatim: "\(settings.projects.count)"))
                    row(
                        .rules, "rules", "Rules and skill",
                        settings.rules.autoCompact
                            ? Text("Compacts at \(settings.rules.compactThresholdPct)%")
                            : Text("No compaction")
                    )
                    row(
                        .providers, "providers", "Providers",
                        Text(verbatim: "\(client.workspace.providers.deduplicated.count)"))
                    row(
                        .connectors, "connectors", "Connectors",
                        watchers > 0
                            ? Text("\(connected) active · \(watchers) watchers")
                            : Text("\(connected) active"))
                    row(
                        .browser, "browser", "Browser session",
                        Text(settings.browser.sharedProfile ? "Shared" : "Separate"))
                    systemRow(
                        .machines, "desktopcomputer", "Machines",
                        Text(verbatim: "\(settings.devices.count)"))
                    Hairline()
                }
                .padding(.horizontal, 16)
                .padding(.bottom, 24)
            }
            .scrollIndicators(.hidden)
        }
        .background(Board.backgroundFull)
        .toolbarVisibility(.hidden, for: .navigationBar)
    }

    private func row(
        _ page: SettingsPage, _ icon: String, _ title: LocalizedStringKey, _ value: Text
    ) -> some View {
        NavigationRow(page: page, value: value) {
            Image(decorative: "settings-\(icon)").resizable().frame(width: 20, height: 20)
                .foregroundStyle(Theme.text3)
                .accessibilityHidden(true)
            Text(title).type(16).foregroundStyle(Theme.text)
        }
    }

    private func systemRow(
        _ page: SettingsPage, _ symbol: String, _ title: LocalizedStringKey, _ value: Text
    ) -> some View {
        NavigationRow(page: page, value: value) {
            Image(systemName: symbol)
                .font(.system(size: 16, weight: .medium))
                .frame(width: 20, height: 20)
                .foregroundStyle(Theme.text3)
                .accessibilityHidden(true)
            Text(title).type(16).foregroundStyle(Theme.text)
        }
    }
}

extension Settings.Theme {
    var label: LocalizedStringKey {
        switch self {
        case .dark: "Dark"
        case .light: "Light"
        case .system: "System"
        }
    }
}
