import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

struct CommandPaletteSheet: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    @State private var query = ""
    @FocusState private var isSearchFocused: Bool

    var body: some View {
        let q = query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let workspace = client.workspace
        let agents = workspace.agents.agents
            .filter { $0.parent == nil && $0.isActiveInPanel }
            .filter {
                q.isEmpty || $0.name.lowercased().contains(q) || $0.folder.lowercased().contains(q)
                    || $0.task.lowercased().contains(q)
            }
            .prefix(6)
        let groups = workspace.agents.botGroups
            .filter { q.isEmpty || $0.name.lowercased().contains(q) }
            .prefix(6)
        let projects = workspace.settings.projects
            .filter {
                q.isEmpty || $0.id.lowercased().contains(q) || $0.name.lowercased().contains(q)
            }
            .prefix(6)
        let messages = workspace.chat.messages
            .reversed()
            .filter {
                !q.isEmpty && $0.plainText.lowercased().contains(q)
            }
            .prefix(5)

        VStack(spacing: 0) {
            HStack(spacing: 8) {
                SearchField(prompt: "Search messages, agents, projects...", text: $query)
                    .focused($isSearchFocused)
                Button("Cancel") { dismiss() }
                    .buttonStyle(.plain)
                    .type(15, .medium)
                    .foregroundStyle(Theme.text2)
            }
            .padding(.horizontal, 14)
            .padding(.top, 16)
            .padding(.bottom, 10)
            Hairline()

            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    if !messages.isEmpty {
                        section("Messages") {
                            ForEach(Array(messages)) { message in
                                Button {
                                    app.chat.scrollToMessage = message.id
                                    dismiss()
                                } label: {
                                    VStack(alignment: .leading, spacing: 2) {
                                        (message.role == .owner
                                            ? Text("You")
                                            : Text(verbatim: workspace.settings.chief.displayName))
                                            .type(12.5, .semibold)
                                            .foregroundStyle(Theme.text3)
                                        Text(verbatim: message.plainText)
                                            .type(14.5)
                                            .foregroundStyle(Theme.text)
                                            .lineLimit(2)
                                    }
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .padding(.vertical, 8)
                                    .padding(.horizontal, 10)
                                    .contentShape(.rect)
                                }
                                .buttonStyle(.plain)
                            }
                        }
                    }

                    if !agents.isEmpty || !groups.isEmpty {
                        section("Agents and groups") {
                            ForEach(Array(agents)) { agent in
                                Button {
                                    dismiss()
                                    if agent.isBot {
                                        app.show(bot: agent.id)
                                    } else {
                                        app.show(agent: agent.id)
                                    }
                                } label: {
                                    HStack(spacing: 10) {
                                        DeployedAvatar(
                                            agent: agent, profiles: workspace.settings.agents,
                                            size: 26)
                                        VStack(alignment: .leading, spacing: 1) {
                                            Text(verbatim: agent.name)
                                                .type(15, .semibold)
                                                .foregroundStyle(Theme.text)
                                            Text(verbatim: agent.task)
                                                .type(13)
                                                .foregroundStyle(Theme.muted)
                                                .lineLimit(1)
                                        }
                                        Spacer(minLength: 0)
                                        FolderChip(folder: agent.folder)
                                    }
                                    .padding(.vertical, 7)
                                    .padding(.horizontal, 10)
                                    .contentShape(.rect)
                                }
                                .buttonStyle(.plain)
                            }
                            ForEach(Array(groups)) { group in
                                Button {
                                    dismiss()
                                    app.show(botGroup: group.id)
                                } label: {
                                    HStack(spacing: 10) {
                                        GroupStack(group: group, size: 24)
                                        Text(verbatim: group.name)
                                            .type(15, .semibold)
                                            .foregroundStyle(Theme.text)
                                        Spacer(minLength: 0)
                                        Text("\(group.members.count) bots")
                                            .type(13)
                                            .foregroundStyle(Theme.muted)
                                    }
                                    .padding(.vertical, 7)
                                    .padding(.horizontal, 10)
                                    .contentShape(.rect)
                                }
                                .buttonStyle(.plain)
                            }
                        }
                    }

                    if !projects.isEmpty {
                        section("Projects") {
                            ForEach(Array(projects)) { project in
                                Button {
                                    dismiss()
                                    if app.chat.draft.isEmpty
                                        || app.chat.draft.last?.isWhitespace == true
                                    {
                                        app.chat.draft += "#\(project.id) "
                                    } else {
                                        app.chat.draft += " #\(project.id) "
                                    }
                                } label: {
                                    HStack(spacing: 10) {
                                        Icon("folder", 17).foregroundStyle(Theme.muted)
                                        Text(verbatim: "#\(project.id)")
                                            .mono(14)
                                            .foregroundStyle(Theme.text)
                                        Spacer(minLength: 0)
                                        Text(verbatim: project.name)
                                            .type(13.5)
                                            .foregroundStyle(Theme.muted)
                                    }
                                    .padding(.vertical, 8)
                                    .padding(.horizontal, 10)
                                    .contentShape(.rect)
                                }
                                .buttonStyle(.plain)
                            }
                        }
                    }

                    section("Actions") {
                        actionRow("Deployed agents", icon: "route") {
                            dismiss()
                            app.agentPath = []
                            app.sheet = .agents
                        }
                        actionRow("Journeys", icon: "journeys") {
                            dismiss()
                            app.pages = [.journeys]
                        }
                        actionRow("Settings", icon: "gear") {
                            dismiss()
                            app.settingsPath = []
                            app.sheet = .settings
                        }
                        actionRow("Watchers", systemImage: "clock") {
                            dismiss()
                            app.settingsPath = [.connectors]
                            app.connectorsTab = 1
                            app.sheet = .settings
                        }
                    }
                }
                .padding(.horizontal, 14)
                .padding(.vertical, 14)
            }
            .scrollIndicators(.hidden)
            .scrollDismissesKeyboard(.interactively)
        }
        .background(Theme.canvas)
        .presentationDetents([.large])
        .presentationDragIndicator(.visible)
        .presentationCornerRadius(22)
        .presentationBackground(Theme.canvas)
        .onAppear { isSearchFocused = true }
    }

    private func section<Content: View>(
        _ title: LocalizedStringKey, @ViewBuilder content: () -> Content
    ) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(title)
                .type(12.5, .semibold)
                .foregroundStyle(Theme.muted)
                .padding(.horizontal, 10)
            content()
        }
    }

    private func actionRow(
        _ title: LocalizedStringKey, icon: String? = nil, systemImage: String? = nil,
        action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            HStack(spacing: 10) {
                if let icon {
                    Icon(icon, 16).foregroundStyle(Theme.text3)
                } else if let systemImage {
                    Image(systemName: systemImage)
                        .font(.system(size: 15, weight: .medium))
                        .foregroundStyle(Theme.text3)
                        .frame(width: 16)
                }
                Text(title).type(15, .medium).foregroundStyle(Theme.text)
                Spacer(minLength: 0)
                Icon("chevron-right", 12).foregroundStyle(Theme.muted)
            }
            .padding(.vertical, 9)
            .padding(.horizontal, 10)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
    }
}
