import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

nonisolated enum DockLayout {
    static func aboveTop(_ dimensions: ViewDimensions) -> CGFloat {
        dimensions[.bottom] + 4
    }
}

extension SyncClient {
    var isOut: Bool { link == .offline || link == .incompatible }
}

struct BotLearningLine: View {
    let bot: Agents.Agent
    let isLearning: Bool
    let isOpen: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 6) {
                ChiefAvatar(
                    avatar: bot.botAvatar, size: 19,
                    isAnimated: isLearning)
                Pulse(color: Theme.blue)
                Text("\(bot.name) is learning")
                    .type(13, .semibold)
                    .foregroundStyle(isOpen ? Theme.text : Theme.text2)
            }
            .lineLimit(1)
            .padding(.leading, 6)
            .padding(.trailing, 9)
            .frame(minHeight: 30)
            .background(isOpen ? Theme.hover : .clear, in: .rect(cornerRadius: 10))
            .contentShape(.rect.inset(by: -5))
        }
        .buttonStyle(.plain)
        .accessibilityLabel(
            "\(bot.name) is learning in the background. Open memories and wiki"
        )
    }
}

struct BotLearningPanel: View {
    let bot: Agents.Agent
    let onOpenAll: ((Learning.Store) -> Void)?
    let onClose: () -> Void
    @State private var store: Learning.Store = .memorias

    var body: some View {
        let memories = (bot.bot?.memories ?? []).sorted { $0.updatedAt > $1.updatedAt }
        let wiki = (bot.bot?.wiki ?? []).sorted { $0.updatedAt > $1.updatedAt }
        BoardPopoverSurface(radius: 20, padding: 14, spacing: 0) {
            HStack(spacing: 6) {
                Text("Memories & wiki")
                    .boardFont(.headlineMedium)
                    .foregroundStyle(Board.textPrimary)
                Spacer(minLength: 0)
                if let onOpenAll {
                    Button("Open all") { onOpenAll(store) }
                        .buttonStyle(.plain)
                        .type(12.5, .medium)
                        .foregroundStyle(Theme.text2)
                        .padding(.horizontal, 6)
                        .frame(minHeight: 28)
                }
                BoardCloseButton(size: .xs, label: "Close learning", action: onClose)
            }
            BoardTabList(
                options: Learning.Store.allCases,
                selection: store,
                title: { $0 == .memorias ? "Memories" : "Wiki" }
            ) { store = $0 }
            .padding(.top, 4)

            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    if store == .memorias {
                        if memories.isEmpty {
                            Text("Nothing learned yet.")
                                .boardFont(.bodyRegular)
                                .foregroundStyle(Board.textSecondary)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .padding(.vertical, 18)
                        }
                        ForEach(memories.prefix(5)) { mem in
                            if mem.id != memories.first?.id { BoardHairline() }
                            BotMemoryPopoverRow(bot: bot, memory: mem)
                        }
                    } else {
                        if wiki.isEmpty {
                            Text("Nothing learned yet.")
                                .boardFont(.bodyRegular)
                                .foregroundStyle(Board.textSecondary)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .padding(.vertical, 18)
                        }
                        ForEach(wiki.prefix(5)) { page in
                            if page.id != wiki.first?.id { BoardHairline() }
                            BotWikiPopoverRow(bot: bot, page: page)
                        }
                    }
                }
            }
            .scrollBounceBehavior(.basedOnSize)
            .frame(maxHeight: 260)
            .fixedSize(horizontal: false, vertical: true)
        }
        .boardPopoverTransition(anchor: .bottom)
    }
}

private struct BotMemoryPopoverRow: View {
    let bot: Agents.Agent
    let memory: Agents.BotMemory

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 6) {
                Text(memory.category.label)
                    .type(12.5, .semibold)
                    .foregroundStyle(memory.category == .lesson ? Theme.amber : Theme.green)
                Spacer(minLength: 6)
                Ticking(every: 60) { now in
                    let when = Moment.ago(memory.updatedAt, now: now, isShort: true)
                    if let fromAgent = memory.fromAgent, !fromAgent.isEmpty {
                        Text("\(fromAgent) · \(when)")
                    } else if memory.source == .bot {
                        Text("\(bot.name) · \(when)")
                    } else {
                        Text("\(Text("You")) · \(when)")
                    }
                }
            }
            .type(12.5)
            .foregroundStyle(Theme.muted)
            .lineLimit(1)
            Text(verbatim: memory.text)
                .type(14.5)
                .foregroundStyle(Theme.text)
                .lineLimit(2)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.top, 9)
        .padding(.bottom, 10)
    }
}

private struct BotWikiPopoverRow: View {
    let bot: Agents.Agent
    let page: Agents.BotWikiEntry

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 6) {
                Text(verbatim: page.title)
                    .type(12.5, .semibold)
                    .foregroundStyle(Theme.text)
                    .lineLimit(1)
                Spacer(minLength: 6)
                Ticking(every: 60) { now in
                    let when = Moment.ago(page.updatedAt, now: now, isShort: true)
                    let who = (page.updatedBy?.isEmpty == false ? page.updatedBy : nil) ?? bot.name
                    Text("\(who) · \(when)")
                }
                .type(12.5)
                .foregroundStyle(Theme.muted)
            }
            Text(verbatim: page.content)
                .type(14)
                .foregroundStyle(Theme.text2)
                .lineLimit(2)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.top, 9)
        .padding(.bottom, 10)
    }
}

struct ComposerPickerOverlay: View {
    @Environment(SyncClient.self) private var client
    let kind: ComposerPicker.Kind
    let draft: String
    let providerId: String
    var botGroupMembers: [Agents.Agent]? = nil
    @Binding var search: String
    @FocusState.Binding var focus: ChatField?
    let onChooseProject: (String) -> Void
    let onChooseMention: (String) -> Void
    let onChooseCommand: (String) -> Void

    var body: some View {
        let triggerQuery = ComposerPicker.trigger(in: draft)?.query ?? ""
        VStack(spacing: 4) {
            SearchField(prompt: searchPrompt, text: $search)
                .focused($focus, equals: .search)
            switch kind {
            case .project:
                let folders = ProjectTag.suggestions(
                    for: triggerQuery, search: search, in: client.workspace.state)
                listBody(isEmpty: folders.isEmpty) {
                    ForEach(folders, id: \.self) { folder in
                        let isOn = folder == folders.first
                        Button {
                            onChooseProject(folder)
                        } label: {
                            HStack(spacing: 11) {
                                Icon("folder", 17).foregroundStyle(Theme.muted)
                                Text(folder).mono(14.5)
                                    .foregroundStyle(isOn ? Theme.text : Theme.text2)
                                Spacer(minLength: 0)
                            }
                            .padding(.horizontal, 12)
                            .frame(minHeight: 44)
                            .background(isOn ? Theme.hover : .clear, in: .rect(cornerRadius: 11))
                            .contentShape(.rect)
                        }
                        .buttonStyle(.plain)
                    }
                }
            case .mention:
                let members = botGroupMembers ?? client.workspace.agents.bots
                let mentions = ComposerPicker.botGroupMentions(
                    members: members, query: triggerQuery, search: search)
                listBody(isEmpty: mentions.isEmpty) {
                    ForEach(mentions) { candidate in
                        let isOn = candidate.id == mentions.first?.id
                        Button {
                            onChooseMention(candidate.name)
                        } label: {
                            HStack(spacing: 10) {
                                switch candidate.face {
                                case .profile(let avatar):
                                    ChiefAvatar(avatar: avatar, size: 22)
                                case .deployed(let avatar):
                                    AgentAvatar(shape: avatar.shape, size: 22)
                                }
                                Text(verbatim: "@\(candidate.name)")
                                    .type(14.5, .medium)
                                    .foregroundStyle(isOn ? Theme.text : Theme.text2)
                                    .lineLimit(1)
                                    .truncationMode(.tail)
                                Spacer(minLength: 0)
                                Text(verbatim: candidate.detail)
                                    .mono(11.5)
                                    .foregroundStyle(Theme.muted)
                            }
                            .padding(.horizontal, 12)
                            .frame(minHeight: 44)
                            .background(isOn ? Theme.hover : .clear, in: .rect(cornerRadius: 11))
                            .contentShape(.rect)
                        }
                        .buttonStyle(.plain)
                    }
                }
            case .command:
                let commands = ComposerPicker.commands(
                    for: providerId, query: triggerQuery, search: search,
                    in: client.workspace.state)
                listBody(isEmpty: commands.isEmpty) {
                    ForEach(Array(commands.enumerated()), id: \.offset) { index, cmd in
                        let isOn = index == 0
                        Button {
                            onChooseCommand(cmd.name)
                        } label: {
                            VStack(alignment: .leading, spacing: 2) {
                                HStack(spacing: 6) {
                                    Text(verbatim: "/\(cmd.name)")
                                        .mono(14, .semibold)
                                        .foregroundStyle(isOn ? Theme.text : Theme.text2)
                                    if let hint = cmd.inputHint, !hint.isEmpty {
                                        Text(verbatim: hint)
                                            .mono(12)
                                            .foregroundStyle(Theme.muted)
                                    }
                                    Spacer(minLength: 0)
                                }
                                if !cmd.description.isEmpty {
                                    Text(verbatim: cmd.description)
                                        .type(12.5)
                                        .foregroundStyle(Theme.text3)
                                        .lineLimit(1)
                                }
                            }
                            .padding(.horizontal, 12)
                            .padding(.vertical, 6)
                            .frame(minHeight: 44)
                            .background(isOn ? Theme.hover : .clear, in: .rect(cornerRadius: 11))
                            .contentShape(.rect)
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
        }
        .padding(6)
        .floating(radius: 18)
        .transition(.opacity)
        .accessibilityLabel(accessibilityTitle)
    }

    private var searchPrompt: LocalizedStringKey {
        switch kind {
        case .project: "Search projects..."
        case .mention: "Search bots..."
        case .command: "Search commands..."
        }
    }

    private var accessibilityTitle: LocalizedStringKey {
        switch kind {
        case .project: "Assign a project"
        case .mention: "Mention a bot"
        case .command: "Provider commands"
        }
    }

    @ViewBuilder
    private func listBody<Content: View>(
        isEmpty: Bool, @ViewBuilder content: () -> Content
    ) -> some View {
        if isEmpty {
            Text("No matches")
                .type(14.5)
                .foregroundStyle(Theme.muted)
                .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                .padding(.horizontal, 12)
        } else {
            ScrollView {
                VStack(spacing: 0) { content() }
            }
            .scrollBounceBehavior(.basedOnSize)
            .frame(maxHeight: 220)
            .fixedSize(horizontal: false, vertical: true)
        }
    }
}
