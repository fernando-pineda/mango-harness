import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

struct GroupModalSheet: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    @State private var draft: GroupDraft

    init(draft: GroupDraft) {
        _draft = State(initialValue: draft)
    }

    var body: some View {
        let state = client.workspace.agents
        let profiles = client.workspace.settings.agents
        let candidates = GroupRoster.candidates(state: state, profiles: profiles)
        VStack(spacing: 0) {
            HStack(spacing: 12) {
                if draft.id == nil {
                    Text("New group")
                        .type(22, .bold)
                        .foregroundStyle(Theme.text)
                        .accessibilityAddTraits(.isHeader)
                } else {
                    Text("Edit group")
                        .type(22, .bold)
                        .foregroundStyle(Theme.text)
                        .accessibilityAddTraits(.isHeader)
                }
                Spacer(minLength: 0)
                BoardCloseButton(size: .sm, label: "Close") { dismiss() }
            }
            .padding(.top, 18)
            .padding(.horizontal, 18)
            .frame(minHeight: 58)
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    LineField(label: "Group name", text: $draft.name)
                    if !client.workspace.settings.projects.isEmpty {
                        ChoiceField(
                            label: "Default project",
                            options: [""] + client.workspace.settings.projects.map(\.id),
                            selection: Binding(
                                get: { draft.project ?? "" },
                                set: { draft.project = $0.isEmpty ? nil : $0 }
                            ))
                    }
                    AreaField(label: "Group rules", text: $draft.rules)
                    Text("Group members").type(14, .semibold).foregroundStyle(Theme.text2)
                    VStack(spacing: 4) {
                        if candidates.isEmpty {
                            Text("No saved agents in Settings > Agents yet.")
                                .type(15)
                                .foregroundStyle(Theme.text3)
                                .padding(.vertical, 16)
                        }
                        ForEach(candidates) { candidate in
                            candidateRow(candidate, state: state, profiles: profiles)
                        }
                    }
                    if draft.hasValidChief {
                        Text("Choose one of the members as Group Chief.")
                            .type(13.5)
                            .foregroundStyle(Theme.muted)
                    } else {
                        Text("Choose a Group Chief")
                            .type(13.5)
                            .foregroundStyle(Theme.amber)
                    }
                    HStack(spacing: 10) {
                        if let id = draft.id {
                            Button("Delete group") {
                                Task {
                                    if await app.attempt(
                                        .agents(.removeGroup(id: id)), done: "Group removed")
                                    {
                                        dismiss()
                                    }
                                }
                            }
                            .buttonStyle(BoardButtonStyle(kind: .danger, size: .medium))
                        }
                        Spacer(minLength: 0)
                        Button("Cancel") { dismiss() }
                            .buttonStyle(BoardButtonStyle(kind: .secondary, size: .medium))
                        Button("Save group", action: save)
                            .buttonStyle(BoardButtonStyle(kind: .primary, size: .medium))
                    }
                    .padding(.top, 8)
                }
                .padding(.horizontal, 18)
                .padding(.top, 4)
                .padding(.bottom, 24)
            }
            .scrollIndicators(.hidden)
            .scrollDismissesKeyboard(.interactively)
        }
        .background(Board.backgroundFull)
        .toast()
        .presentationDetents([.large])
        .presentationDragIndicator(.visible)
        .presentationCornerRadius(24)
        .presentationBackground(Board.backgroundFull)
    }

    private func candidateRow(
        _ candidate: GroupCandidate, state: Agents.State, profiles: [Settings.AgentProfile]
    ) -> some View {
        let checked = draft.members.contains(candidate.id)
        let isChief = draft.chief == candidate.id
        return HStack(spacing: 8) {
            Button {
                draft.toggleMember(candidate.id)
            } label: {
                HStack(spacing: 10) {
                    avatar(candidate, state: state, profiles: profiles)
                    VStack(alignment: .leading, spacing: 1) {
                        Text(candidate.name).type(15.5, .medium).foregroundStyle(Theme.text)
                        Text(candidate.detail).mono(11.5).foregroundStyle(Theme.muted)
                    }
                    Spacer(minLength: 0)
                    if checked { Icon("check", 15).foregroundStyle(Theme.blue) }
                }
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(candidate.name)
            .accessibilityAddTraits(checked ? .isSelected : [])
            if checked {
                Button {
                    draft.setChief(candidate.id)
                } label: {
                    HStack(spacing: 5) {
                        Image(systemName: isChief ? "crown.fill" : "crown")
                            .font(.system(size: 13, weight: .semibold))
                            .foregroundStyle(isChief ? Theme.amber : Theme.muted)
                        if isChief {
                            Text("Group Chief")
                                .type(12.5, .semibold)
                                .foregroundStyle(Theme.amber)
                        }
                    }
                    .padding(.horizontal, 8)
                    .frame(minHeight: 32)
                    .background(isChief ? Theme.selected : .clear, in: .rect(cornerRadius: 8))
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Make \(candidate.name) Group Chief")
                .accessibilityAddTraits(isChief ? .isSelected : [])
            }
        }
        .padding(.horizontal, 10)
        .frame(minHeight: 48)
        .background(checked ? Theme.selected : .clear, in: .rect(cornerRadius: 11))
    }

    @ViewBuilder
    private func avatar(
        _ candidate: GroupCandidate, state: Agents.State, profiles: [Settings.AgentProfile]
    ) -> some View {
        if candidate.isProfile,
            let profile = profiles.first(where: { $0.id == candidate.id })
        {
            ChiefAvatar(avatar: profile.avatar, size: 26)
        } else if let agent = state.agents.first(where: { $0.id == candidate.id }) {
            AgentAvatar(shape: agent.avatar.shape, size: 26)
        } else {
            AgentAvatar(shape: AgentAvatar.fallback, size: 26)
        }
    }

    private func save() {
        switch draft.problem {
        case .name: app.notify("Choose a group name")
        case .chief: app.notify("Choose a Group Chief")
        case nil:
            guard let command = draft.command else { return }
            Task {
                if await app.attempt(.agents(command), done: "Group saved") { dismiss() }
            }
        }
    }
}
