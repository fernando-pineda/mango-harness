import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

struct AgentsSheet: View {
    @Environment(AppModel.self) private var app

    var body: some View {
        @Bindable var app = app
        NavigationStack(path: $app.agentPath) {
            AgentList()
                .navigationDestination(for: AppModel.AgentRoute.self) { route in
                    switch route {
                    case .agent(let id): AgentDetail(id: id)
                    case .group(let id): GroupChatView(id: id)
                    }
                }
        }
        .presentationDetents([.large])
        .presentationDragIndicator(.visible)
        .presentationCornerRadius(22)
        .presentationBackground(Theme.panel)
        .fullScreenCover(
            isPresented: Binding(get: { app.browser != nil }, set: { if !$0 { app.browser = nil } })
        ) {
            if let agent = app.browser { BrowserView(agent: agent) }
        }
    }
}

struct AgentList: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @State private var editor: GroupEditor?

    var body: some View {
        @Bindable var app = app
        let agents = client.workspace.agents
        let profiles = client.workspace.settings.agents
        let rows = app.agentFilter.apply(to: agents)
        let groups = GroupRoster.groups(
            agents.groups, query: app.agentFilter.query, state: agents, profiles: profiles)
        VStack(spacing: 0) {
            HStack(spacing: 6) {
                Text("Deployed agents").type(20, .bold).foregroundStyle(Theme.text)
                    .accessibilityAddTraits(.isHeader)
                Spacer(minLength: 8)
                IconButton(icon: "plus", label: "New group", size: 18, width: 36) {
                    editor = GroupEditor(draft: GroupDraft())
                }
                FilterButton(isOpen: $app.isFilterOpen, label: app.agentFilter.label(for: agents))
            }
            .frame(minHeight: 40)
            .padding(.top, 22)
            .padding(.horizontal, 16)
            if agents.ungroupedTopLevel.isEmpty && groups.isEmpty {
                NoAgents()
            } else {
                SearchField(prompt: "Filter by folder…", text: $app.agentFilter.query)
                    .padding(.top, 10)
                    .padding(.horizontal, 16)
                ScrollView {
                    LazyVStack(spacing: 0) {
                        ForEach(rows) { AgentRow(agent: $0) }
                        ForEach(groups) { group in
                            GroupRow(group: group) {
                                editor = GroupEditor(draft: GroupDraft(group: group))
                            }
                        }
                        if app.agentFilter.isSet { FilterFoot() }
                    }
                    .padding(.top, 8)
                    .padding(.bottom, 8)
                }
                .scrollIndicators(.hidden)
                .scrollDismissesKeyboard(.immediately)
            }
        }
        .overlay(alignment: .topTrailing) {
            if app.isFilterOpen { FilterMenu() }
        }
        .sheet(item: $editor) { editor in
            GroupModalSheet(draft: editor.draft)
        }
        .animation(.easeOut(duration: 0.16), value: app.isFilterOpen)
        .background(Theme.panel)
        .toolbarVisibility(.hidden, for: .navigationBar)
    }
}

private struct FilterButton: View {
    @Binding var isOpen: Bool
    let label: Text

    var body: some View {
        Button {
            isOpen.toggle()
        } label: {
            HStack(spacing: 7) {
                label.type(14.5).foregroundStyle(isOpen ? Theme.text : Theme.text2)
                Icon("chevron-down", 12).foregroundStyle(Theme.text2)
            }
            .lineLimit(1)
            .padding(.leading, 13)
            .padding(.trailing, 12)
            .frame(minHeight: 38)
            .background(isOpen ? Theme.selected : .clear, in: .rect(cornerRadius: 11))
            .overlay { RoundedRectangle(cornerRadius: 11).strokeBorder(Theme.lineStrong) }
            .contentShape(.rect.inset(by: -4))
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Filter agents, \(label)")
    }
}

private struct FilterMenu: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client

    var body: some View {
        let agents = client.workspace.agents
        ZStack(alignment: .topTrailing) {
            Color.clear
                .contentShape(.rect)
                .onTapGesture { app.isFilterOpen = false }
                .accessibilityLabel("Close filter")
                .accessibilityAddTraits(.isButton)
            VStack(alignment: .leading, spacing: 0) {
                label("Status")
                ForEach(AgentFilter.Status.allCases, id: \.self) { status in
                    item(
                        Text(status.label), count: AgentFilter.count(status, in: agents),
                        isOn: app.agentFilter.status == status
                    ) { app.agentFilter.status = status }
                }
                Rectangle().fill(Theme.line).frame(height: 1)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 6)
                label("Provider")
                ForEach(AgentFilter.providers, id: \.self) { provider in
                    item(
                        Text(provider), count: AgentFilter.count(provider: provider, in: agents),
                        isOn: app.agentFilter.provider == provider, dot: Theme.provider(provider)
                    ) {
                        let isOn = app.agentFilter.provider == provider
                        app.agentFilter.provider = isOn ? nil : provider
                    }
                }
            }
            .padding(6)
            .frame(width: 252)
            .floating(radius: 16)
            .padding(.top, 66)
            .padding(.trailing, 16)
        }
        .transition(.opacity)
    }

    private func label(_ text: LocalizedStringKey) -> some View {
        Text(text)
            .type(12.5, .semibold)
            .foregroundStyle(Theme.muted)
            .padding(.horizontal, 12)
            .padding(.top, 10)
            .padding(.bottom, 5)
    }

    private func item(
        _ title: Text, count: Int, isOn: Bool, dot: Color? = nil, choose: @escaping () -> Void
    ) -> some View {
        Button {
            choose()
            app.isFilterOpen = false
        } label: {
            HStack(spacing: 10) {
                if let dot { Dot(color: dot, size: 8) }
                title.type(16, isOn ? .medium : .regular).foregroundStyle(Theme.text)
                Text(verbatim: "\(count)").type(14).foregroundStyle(Theme.muted)
                Spacer(minLength: 0)
                if isOn { Icon("check", 15).foregroundStyle(Theme.text) }
            }
            .padding(.horizontal, 12)
            .frame(minHeight: 44)
            .background(isOn ? Theme.hover : .clear, in: .rect(cornerRadius: 11))
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(isOn ? .isSelected : [])
    }
}

extension AgentFilter {
    fileprivate func label(for agents: Agents.State) -> Text {
        let status = Text("\(Text(status.label)) (\(Self.count(status, in: agents)))")
        return provider.map { Text("\(status) · \($0)") } ?? status
    }
}

private struct FilterFoot: View {
    @Environment(AppModel.self) private var app

    var body: some View {
        HStack {
            Text(
                app.agentFilter.status == .active && app.agentFilter.provider == nil
                    ? "Active only" : "Filter applied"
            )
            .foregroundStyle(Theme.muted)
            Spacer()
            Button("Clear filter") {
                app.agentFilter.status = .all
                app.agentFilter.provider = nil
            }
            .buttonStyle(.plain)
            .font(.geist(13.5, .semibold))
            .foregroundStyle(Theme.text2)
            .contentShape(.rect.inset(by: -13))
        }
        .type(13.5)
        .padding(.horizontal, 16)
        .padding(.vertical, 14)
    }
}

private struct NoAgents: View {
    var body: some View {
        VStack(spacing: 0) {
            SleepingAgent().frame(width: 62, height: 62)
            Text("No agents deployed").type(18, .bold).foregroundStyle(Theme.text)
                .padding(.top, 18)
            Text("When you launch a task it shows up here with its folder, progress and provider.")
                .type(15)
                .lineSpacing(3)
                .foregroundStyle(Theme.text3)
                .padding(.top, 6)
        }
        .multilineTextAlignment(.center)
        .padding(.horizontal, 46)
        .padding(.bottom, 90)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

private struct SleepingAgent: View {
    var body: some View {
        Canvas { context, size in
            context.scaleBy(x: size.width / 44, y: size.height / 44)
            let paper = Path(
                roundedRect: CGRect(x: 7, y: 7, width: 30, height: 30), cornerRadius: 7)
            context.fill(
                paper.offsetBy(dx: 1.7, dy: 1.7), with: .color(Theme.emptyEdge))
            context.fill(paper, with: .color(Theme.emptyPaper))
            var eyes = Path()
            for x in [15.8, 23.6] {
                eyes.move(to: CGPoint(x: x, y: 23.2))
                eyes.addQuadCurve(
                    to: CGPoint(x: x + 4.6, y: 23.2), control: CGPoint(x: x + 2.3, y: 25.6))
            }
            context.stroke(
                eyes, with: .color(Theme.emptyInk),
                style: StrokeStyle(lineWidth: 1.9, lineCap: .round))
        }
        .accessibilityHidden(true)
    }
}
