import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

struct GroupChatView: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    let id: String
    @State private var draft = ""
    @State private var editor: GroupEditor?
    @FocusState private var isFocused: Bool

    var body: some View {
        let state = client.workspace.agents
        let profiles = client.workspace.settings.agents
        if let group = state.groups.first(where: { $0.id == id }) {
            let chief = GroupRoster.chiefName(for: group, state: state, profiles: profiles)
            let agents = GroupRoster.agents(in: group, of: state)
            let working = agents.filter(\.isActive)
            VStack(spacing: 0) {
                header(group, chief: chief)
                if group.chief == nil {
                    Text("Choose a Group Chief in Edit group so messages reach the team.")
                        .type(13.5)
                        .foregroundStyle(Theme.amber)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, 16)
                        .padding(.bottom, 6)
                }
                ScrollView {
                    if group.messages.isEmpty {
                        Text(
                            "Start the group conversation. The Group Chief answers and coordinates the team."
                        )
                        .type(15)
                        .foregroundStyle(Theme.text3)
                        .multilineTextAlignment(.center)
                        .padding(.horizontal, 28)
                        .padding(.top, 64)
                    } else {
                        LazyVStack(alignment: .leading, spacing: 18) {
                            ForEach(group.messages) { message in
                                GroupMessageRow(message: message, group: group)
                            }
                        }
                        .padding(.horizontal, 16)
                        .padding(.top, 12)
                        .padding(.bottom, 18)
                    }
                }
                .defaultScrollAnchor(.bottom)
                .scrollIndicators(.hidden)
                .scrollDismissesKeyboard(.interactively)
                .accessibilityLabel("Group conversation")
                VStack(spacing: 6) {
                    ForEach(working) { agent in
                        WorkingLine(name: agent.name, activity: agent.activity)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.leading, 6)
                            .padding(.bottom, 4)
                    }
                    composer
                }
                .padding(.horizontal, 10)
                .padding(.bottom, 10)
            }
            .background(Theme.canvas)
            .toolbarVisibility(.hidden, for: .navigationBar)
            .sheet(item: $editor) { editor in
                GroupModalSheet(draft: editor.draft)
            }
        } else {
            VStack(spacing: 16) {
                Text("This group no longer exists.")
                    .type(15)
                    .foregroundStyle(Theme.text3)
                Button("Back to Deployed agents") { app.agentPath = [] }
                    .buttonStyle(OutlineButtonStyle())
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(Theme.canvas)
            .toolbarVisibility(.hidden, for: .navigationBar)
        }
    }

    private func header(_ group: Agents.Group, chief: String?) -> some View {
        HStack(spacing: 8) {
            IconButton(icon: "back", label: "Back to Deployed agents", size: 19, width: 38) {
                app.agentPath = []
            }
            GroupStack(group: group, size: 26)
            VStack(alignment: .leading, spacing: 1) {
                HStack(spacing: 6) {
                    Text(group.name).type(17, .bold).foregroundStyle(Theme.text)
                        .lineLimit(1)
                        .accessibilityAddTraits(.isHeader)
                    Text(verbatim: "·").type(13.5).foregroundStyle(Theme.text2)
                    Text("\(group.members.count) agents")
                        .type(13.5)
                        .foregroundStyle(Theme.text2)
                        .lineLimit(1)
                }
                let chiefText =
                    if let chief {
                        Text("Group Chief · \(chief)")
                    } else {
                        Text("No Group Chief")
                    }
                chiefText
                    .type(13, .semibold)
                    .foregroundStyle(chief == nil ? Theme.muted : Theme.blue)
                    .lineLimit(1)
            }
            Spacer(minLength: 0)
            IconButton(icon: "edit", label: "Edit group", size: 18, width: 36) {
                editor = GroupEditor(draft: GroupDraft(group: group))
            }
            IconButton(icon: "close", label: "Close", size: 18, width: 34) {
                app.sheet = nil
            }
        }
        .padding(.top, 12)
        .padding(.leading, 4)
        .padding(.trailing, 8)
        .frame(minHeight: 62)
    }

    private var composer: some View {
        HStack(alignment: .bottom, spacing: 8) {
            TextField(
                "Message the group", text: $draft, prompt: Text("Message the group").foregroundStyle(
                    Theme.muted), axis: .vertical
            )
            .type(16)
            .foregroundStyle(Theme.text)
            .lineLimit(1...6)
            .focused($isFocused)
            .padding(.leading, 14)
            .padding(.vertical, 11)
            Button(action: send) {
                Icon("send", 18)
                    .foregroundStyle(.white)
                    .frame(width: 40, height: 40)
                    .background(Theme.blueButton, in: .circle)
                    .contentShape(.circle.inset(by: -4))
            }
            .buttonStyle(.plain)
            .disabled(client.isReadOnly)
            .accessibilityLabel("Send message")
            .padding(.trailing, 5)
            .padding(.bottom, 4)
        }
        .background(Theme.composer, in: .rect(cornerRadius: 24))
        .overlay {
            RoundedRectangle(cornerRadius: 24).strokeBorder(Theme.composerBorder)
        }
        .disabled(client.isReadOnly)
    }

    private func send() {
        let text = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }
        Task {
            if await app.attempt(.agents(.sendGroupMessage(group: id, text: text))) {
                draft = ""
            }
        }
    }
}

private struct GroupMessageRow: View {
    @Environment(SyncClient.self) private var client
    let message: Agents.GroupMessage
    let group: Agents.Group

    var body: some View {
        switch message.sender {
        case .owner:
            HStack {
                Spacer(minLength: 40)
                Text(message.text)
                    .type(16)
                    .lineSpacing(3)
                    .foregroundStyle(Theme.text)
                    .padding(.horizontal, 15)
                    .padding(.vertical, 11)
                    .background(Theme.bubble, in: .rect(cornerRadius: 16))
            }
        case .chief:
            senderRow(
                name: client.workspace.settings.chief.displayName,
                folder: nil,
                avatar: AnyView(
                    ChiefAvatar(avatar: client.workspace.settings.chief.avatar, size: 22)),
                text: message.text)
        case .agent(let id, let name, let folder, let avatar):
            let live = client.workspace.agents.agents.first(where: { $0.id == id })
            senderRow(
                name: name, folder: folder,
                avatar: AnyView(
                    AgentAvatar(shape: live?.avatar.shape ?? avatar.shape, size: 22)),
                text: message.text)
        }
    }

    private func senderRow(
        name: String, folder: String?, avatar: AnyView, text: String
    ) -> some View {
        HStack(alignment: .top, spacing: 10) {
            avatar
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 8) {
                    Text(name).type(14, .semibold).foregroundStyle(Theme.text)
                    if let folder, !folder.isEmpty {
                        Text(folder).mono(11.5).foregroundStyle(Theme.chipText)
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background(Theme.chip, in: .rect(cornerRadius: 6))
                    }
                }
                MarkdownText(source: text, isArriving: false)
            }
            Spacer(minLength: 0)
        }
        .accessibilityElement(children: .contain)
    }
}
