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
        let agents = client.workspace.agents
        let rows = agents.ungroupedTopLevel
        let groups = agents.groups
        VStack(spacing: 0) {
            HStack(spacing: 6) {
                Text("Deployed agents").type(20, .bold).foregroundStyle(Theme.text)
                    .accessibilityAddTraits(.isHeader)
                Spacer(minLength: 8)
                IconButton(icon: "plus", label: "New group", size: 18, width: 36) {
                    editor = GroupEditor(draft: GroupDraft())
                }
            }
            .frame(minHeight: 40)
            .padding(.top, 22)
            .padding(.horizontal, 16)
            if rows.isEmpty && groups.isEmpty {
                NoAgents()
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
        .sheet(item: $editor) { editor in
            GroupModalSheet(draft: editor.draft)
        }
        .background(Theme.panel)
        .toolbarVisibility(.hidden, for: .navigationBar)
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
