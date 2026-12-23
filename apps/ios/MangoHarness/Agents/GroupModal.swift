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
                IconButton(icon: "close", label: "Close", size: 18) { dismiss() }
            }
            .padding(.top, 18)
            .padding(.horizontal, 18)
            .frame(minHeight: 58)
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    LineField(label: "Group name", text: $draft.name)
                    Text("Group members").type(14, .semibold).foregroundStyle(Theme.text2)
                    VStack(spacing: 4) {
                        if candidates.isEmpty {
                            Text("No deployed or saved agents available yet.")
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
                            .buttonStyle(OutlineButtonStyle(ink: Theme.red))
                        }
                        Spacer(minLength: 0)
                        Button("Cancel") { dismiss() }
                            .buttonStyle(OutlineButtonStyle())
                        Button("Save group", action: save)
                            .buttonStyle(SaveButtonStyle())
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
        .background(Theme.canvas)
        .toast()
        .presentationDetents([.large])
        .presentationDragIndicator(.visible)
        .presentationCornerRadius(22)
        .presentationBackground(Theme.canvas)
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
                        Circle()
                            .strokeBorder(isChief ? Theme.blue : Theme.lineStrong, lineWidth: 1.5)
                            .background(
                                Circle().fill(isChief ? Theme.blue : .clear).padding(3)
                            )
                            .frame(width: 16, height: 16)
                        if isChief {
                            Text("Group Chief")
                                .type(12.5, .semibold)
                                .foregroundStyle(Theme.blue)
                        }
                    }
                    .padding(.horizontal, 7)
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
