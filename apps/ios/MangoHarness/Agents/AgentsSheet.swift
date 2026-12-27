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
                    case .bot(let id): BotDetailView(id: id)
                    case .botGroup(let id): BotGroupDetailView(id: id)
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
        let trimmed = app.agentFilter.query.trimmingCharacters(in: .whitespaces)
        let rows = app.agentFilter.apply(to: agents)
        let groups = agents.deployedGroups.filter { group in
            trimmed.isEmpty
                || group.name.localizedCaseInsensitiveContains(trimmed)
                || (group.project?.localizedCaseInsensitiveContains(trimmed) ?? false)
                || GroupRoster.agents(in: group, of: agents).contains { $0.matches(query: trimmed) }
        }
        let botsCount = agents.bots.count + agents.botGroups.count
        let deployedCount = agents.ungroupedTopLevel.count + agents.deployedGroups.count
        let isIdle = agents.ungroupedTopLevel.isEmpty && agents.deployedGroups.isEmpty
        VStack(spacing: 0) {
            BoardSegmentedControl(
                label: "Panel view",
                options: [AppModel.AgentsTab.bots, AppModel.AgentsTab.deployed],
                selection: app.agentsTab,
                fullWidth: true,
                title: { tab in
                    switch tab {
                    case .bots: Text("Bots \(botsCount)")
                    case .deployed: Text("Deployed agents \(deployedCount)")
                    }
                },
                onSelect: { app.agentsTab = $0 }
            )
            .padding(.top, 18)
            .padding(.horizontal, 16)

            if app.agentsTab == .bots {
                BotsPanelList()
            } else {
                HStack(spacing: 12) {
                    Text("Agents").type(20, .bold).foregroundStyle(Theme.text)
                        .accessibilityAddTraits(.isHeader)
                        .fixedSize()
                    SearchField(prompt: "Search agents...", text: $app.agentFilter.query)
                }
                .frame(minHeight: 40)
                .padding(.top, 12)
                .padding(.horizontal, 16)
                if isIdle {
                    NoAgents()
                } else if rows.isEmpty && groups.isEmpty {
                    NoMatches { app.agentFilter = AgentFilter() }
                } else {
                    ScrollView {
                        LazyVStack(spacing: 0) {
                            ForEach(rows) { AgentRow(agent: $0) }
                            ForEach(groups) { group in
                                GroupRow(group: group) {
                                    editor = GroupEditor(draft: GroupDraft(group: group))
                                }
                            }
                        }
                        .padding(.top, 8)
                        .padding(.bottom, 8)
                    }
                    .scrollIndicators(.hidden)
                    .scrollDismissesKeyboard(.immediately)
                }
            }
        }
        .sheet(item: $editor) { editor in
            GroupModalSheet(draft: editor.draft)
        }
        .background(Theme.panel)
        .toolbarVisibility(.hidden, for: .navigationBar)
    }
}

private struct NoMatches: View {
    let onClear: () -> Void

    var body: some View {
        VStack(spacing: 0) {
            Text("No matches").type(18, .bold).foregroundStyle(Theme.text)
            Text("No agent matches this filter.")
                .type(15)
                .foregroundStyle(Theme.text3)
                .padding(.top, 6)
            Button("Clear filter", action: onClear)
                .buttonStyle(OutlineButtonStyle(height: 36, ink: Theme.text))
                .padding(.top, 14)
        }
        .multilineTextAlignment(.center)
        .padding(.horizontal, 46)
        .padding(.bottom, 90)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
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
        Canvas(
            renderer: Self.makeRenderer(
                edge: Theme.emptyEdge, paper: Theme.emptyPaper, ink: Theme.emptyInk)
        )
        .accessibilityHidden(true)
    }

    nonisolated private static func makeRenderer(
        edge: Color, paper: Color, ink: Color
    ) -> (inout GraphicsContext, CGSize) -> Void {
        { context, size in
            guard size.width > 0, size.height > 0 else { return }
            context.scaleBy(x: size.width / 44, y: size.height / 44)
            let rect = Path(
                roundedRect: CGRect(x: 7, y: 7, width: 30, height: 30), cornerRadius: 7)
            context.fill(rect.offsetBy(dx: 1.7, dy: 1.7), with: .color(edge))
            context.fill(rect, with: .color(paper))
            var eyes = Path()
            for x in [15.8, 23.6] {
                eyes.move(to: CGPoint(x: x, y: 23.2))
                eyes.addQuadCurve(
                    to: CGPoint(x: x + 4.6, y: 23.2), control: CGPoint(x: x + 2.3, y: 25.6))
            }
            context.stroke(
                eyes, with: .color(ink),
                style: StrokeStyle(lineWidth: 1.9, lineCap: .round))
        }
    }
}
