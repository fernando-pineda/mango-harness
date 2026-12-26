import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

struct AgentsPeek: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client

    var body: some View {
        let agents = client.workspace.agents.ungroupedTopLevel
        let groups = client.workspace.agents.deployedGroups
        let gates = client.workspace.agents.topLevel.filter { $0.isActiveInPanel && $0.status == .gate }
        let faces = (gates + agents.filter(\.isActive)).prefix(4)
        Button(action: open) {
            HStack(spacing: 12) {
                if agents.isEmpty && groups.isEmpty {
                    Text("No agents deployed").foregroundStyle(Theme.muted)
                    Spacer()
                } else {
                    if !faces.isEmpty {
                        HStack(spacing: -5) {
                            ForEach(faces) {
                                DeployedAvatar(
                                    agent: $0, profiles: client.workspace.settings.agents, size: 28)
                            }
                        }
                    }
                    Text("\(agents.count) agents")
                    if !groups.isEmpty {
                        Text("\(groups.count) groups").foregroundStyle(Theme.muted)
                    }
                    Spacer()
                    if !gates.isEmpty {
                        HStack(spacing: 6) {
                            Dot(color: Theme.amber)
                            Text("\(gates.count) gates").type(14, .medium)
                                .foregroundStyle(Theme.text2)
                        }
                    }
                }
                Icon("chevron-up", 16).foregroundStyle(Theme.muted)
            }
            .type(15, .semibold)
            .foregroundStyle(Theme.text)
            .frame(minHeight: 32)
            .padding(.top, 15)
            .padding(.horizontal, 16)
            .padding(.bottom, 5)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .background(alignment: .top) {
            UnevenRoundedRectangle(topLeadingRadius: 20, topTrailingRadius: 20)
                .fill(Theme.panel)
                .strokeBorder(Theme.line)
                .padding(.horizontal, -1)
                .padding(.bottom, -1)
                .ignoresSafeArea()
        }
        .overlay(alignment: .top) {
            Capsule().fill(Theme.lineStrong).frame(width: 36, height: 4).padding(.top, 6)
        }
        .gesture(
            DragGesture(minimumDistance: 12).onEnded { if $0.translation.height < -20 { open() } }
        )
        .accessibilityLabel(
            agents.isEmpty && groups.isEmpty
                ? Text("Open Deployed agents")
                : Text(
                    "Open Deployed agents, \(Text("\(agents.count) agents")), \(Text("\(groups.count) groups")), \(Text("\(gates.count) gates"))"
                )
        )
    }

    private func open() {
        app.agentPath = []
        app.sheet = .agents
    }
}
