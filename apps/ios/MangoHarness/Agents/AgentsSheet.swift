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
                    case .bot(let id): BotDetailView(id: id)
                    case .botGroup(let id): BotGroupDetailView(id: id)
                    }
                }
        }
        .presentationDetents([.large])
        .presentationDragIndicator(.visible)
        .presentationCornerRadius(24)
        .presentationBackground(Board.backgroundFull)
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

    private var usageProviders: [Providers.Provider] {
        client.workspace.providers.deduplicated.filter { $0.usage != nil }
    }

    var body: some View {
        @Bindable var app = app
        let agents = client.workspace.agents
        let rows = app.agentFilter.apply(to: agents)
        let botsCount = agents.bots.count + agents.botGroups.count
        let deployedCount = agents.ungroupedTopLevel.count
        let isIdle = agents.ungroupedTopLevel.isEmpty
        VStack(spacing: 10) {
            VStack(spacing: 0) {
                HStack(spacing: 8) {
                    Image("app-mark")
                        .resizable()
                        .scaledToFill()
                        .frame(width: 24, height: 24)
                        .clipShape(RoundedRectangle(cornerRadius: 6, style: .continuous))
                        .accessibilityHidden(true)
                    Text(app.agentsTab == .bots ? "Bots" : "Deployed agents")
                        .type(17, .semibold)
                        .foregroundStyle(Board.textPrimary)
                        .accessibilityAddTraits(.isHeader)
                    Spacer()
                }
                .padding(.top, 14)
                .padding(.horizontal, 16)

                BoardSegmentedControl(
                    label: "Panel view",
                    options: [AppModel.AgentsTab.bots, AppModel.AgentsTab.deployed],
                    selection: app.agentsTab,
                    fullWidth: true,
                    title: { tab in
                        switch tab {
                        case .bots: Text("Bots \(botsCount)").monospacedDigit()
                        case .deployed: Text("Deployed agents \(deployedCount)").monospacedDigit()
                        }
                    },
                    onSelect: { app.agentsTab = $0 }
                )
                .padding(.top, 10)
                .padding(.horizontal, 16)

                if app.agentsTab == .bots {
                    BotsPanelList()
                } else {
                    SearchField(prompt: "Search agents...", text: $app.agentFilter.query)
                        .padding(.top, 12)
                        .padding(.horizontal, 16)
                    if isIdle {
                        NoAgents()
                    } else if rows.isEmpty {
                        NoMatches { app.agentFilter = AgentFilter() }
                    } else {
                        ScrollView {
                            LazyVStack(spacing: 0) {
                                ForEach(rows) { AgentRow(agent: $0) }
                            }
                            .padding(.top, 8)
                            .padding(.bottom, 8)
                        }
                        .scrollIndicators(.hidden)
                        .scrollDismissesKeyboard(.immediately)
                    }
                }

                sidebarFooter
            }
            .boardCardSurface(radius: 24, isSidebar: true)
            .padding(.horizontal, 12)
            .padding(.top, 8)
            .padding(.bottom, 12)
        }
        .background(Board.backgroundFull)
        .overlay {
            if app.chat.isUsageOpen {
                UsagePopover(alignment: .bottom, edgeInset: 78) {
                    app.chat.isUsageOpen = false
                }
            }
        }
        .animation(.easeOut(duration: 0.16), value: app.chat.isUsageOpen)
        .onDisappear { app.chat.isUsageOpen = false }
        .toolbarVisibility(.hidden, for: .navigationBar)
    }

    private var sidebarFooter: some View {
        VStack(spacing: 2) {
            sidebarNavRow(icon: "journeys", title: "Journeys") {
                app.chat.isUsageOpen = false
                app.sheet = nil
                app.pages = [.journeys]
            }
            sidebarNavRow(icon: "gear", title: "Settings") {
                app.chat.isUsageOpen = false
                app.settingsPath = []
                app.sheet = .settings
            }
            if !usageProviders.isEmpty {
                Button {
                    app.chat.isUsageOpen.toggle()
                } label: {
                    HStack(spacing: 8) {
                        HStack(spacing: 4) {
                            ForEach(usageProviders.prefix(4)) { provider in
                                UsageRing(provider: provider, size: 24)
                            }
                        }
                        Spacer(minLength: 6)
                        Text("Usage")
                            .type(13, .medium)
                            .foregroundStyle(Board.textSecondary)
                    }
                    .padding(.horizontal, 12)
                    .padding(.vertical, 8)
                    .frame(maxWidth: .infinity)
                    .background(Board.backgroundInnerDefault, in: .rect(cornerRadius: 14))
                    .boardShadow(.card)
                }
                .buttonStyle(.plain)
                .padding(.top, 4)
                .accessibilityLabel("Usage")
            }
        }
        .padding(.horizontal, 10)
        .padding(.top, 6)
        .padding(.bottom, 10)
    }

    private func sidebarNavRow(
        icon: String, title: LocalizedStringKey, action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            HStack(spacing: 10) {
                Icon(icon, 18)
                    .foregroundStyle(Board.foregroundIconSecondary)
                Text(title)
                    .type(14, .medium)
                    .foregroundStyle(Board.textSecondary)
                Spacer()
            }
            .padding(.horizontal, 10)
            .frame(minHeight: 38)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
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
