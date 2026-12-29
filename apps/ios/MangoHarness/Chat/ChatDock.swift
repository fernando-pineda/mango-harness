import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

nonisolated enum DockLayout {
    static func aboveTop(_ dimensions: ViewDimensions) -> CGFloat {
        dimensions[.bottom] + 4
    }
}

struct ChatDock: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @FocusState.Binding var focus: ChatField?

    var body: some View {
        let chiefSubagents = SubagentsModel.build(for: client.workspace.chat.chiefSubagents)
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 6) {
                if client.isOut {
                    OfflineLine(
                        waiting: client.isReadOnly ? 0 : client.outbox.count { $0.error == nil })
                } else {
                    HStack(spacing: 8) {
                        if client.workspace.learning.activeChiefTasksCount(
                            agents: client.workspace.agents.agents) > 0
                            || app.chat.isLearningOpen
                        {
                            LearningLine()
                        }
                        if client.workspace.chat.chiefBusy {
                            ChiefWorkingLine()
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                Spacer(minLength: 4)
                if let chiefSubagents {
                    SubagentsPill(model: chiefSubagents, isOpen: app.chat.isSubagentsOpen) {
                        app.chat.isSubagentsOpen.toggle()
                        if app.chat.isSubagentsOpen {
                            app.chat.isWatchersOpen = false
                            app.chat.isLearningOpen = false
                            app.chat.isPickerOpen = false
                        }
                    }
                }
                WatchersIndicator()
            }
            Composer(focus: $focus)
        }
        .overlay(alignment: .top) {
            Group {
                if app.chat.isPickerOpen {
                    ComposerPickerOverlay(
                        kind: app.chat.pickerKind,
                        draft: app.chat.draft,
                        providerId: client.workspace.settings.chief.provider,
                        search: Binding(
                            get: { app.chat.pickerSearch },
                            set: { app.chat.pickerSearch = $0 }
                        ),
                        focus: $focus,
                        onChooseProject: { folder in
                            app.chat.choose(folder)
                            focus = .message
                        },
                        onChooseMention: { name in
                            app.chat.chooseMention(name)
                            focus = .message
                        },
                        onChooseCommand: { name in
                            app.chat.chooseCommand(name)
                            focus = .message
                        })
                } else if app.chat.isSubagentsOpen, let chiefSubagents {
                    SubagentsPopover(model: chiefSubagents) { app.chat.isSubagentsOpen = false }
                } else if app.chat.isLearningOpen {
                    LearningPanel()
                } else if app.chat.isWatchersOpen {
                    WatchersPopover()
                }
            }
            .alignmentGuide(.top, computeValue: DockLayout.aboveTop)
        }
        .padding(.horizontal, 10)
        .padding(.bottom, 10)
        .onChange(of: client.workspace.chat.chiefSubagents.isEmpty) { _, isEmpty in
            if isEmpty { app.chat.isSubagentsOpen = false }
        }
        .onChange(of: focus) { _, focus in if focus == nil { app.chat.isPickerOpen = false } }
        .animation(.easeOut(duration: 0.16), value: app.chat.isPickerOpen)
        .animation(.easeOut(duration: 0.16), value: app.chat.isLearningOpen)
        .animation(.easeOut(duration: 0.16), value: app.chat.isWatchersOpen)
        .animation(.easeOut(duration: 0.16), value: app.chat.isSubagentsOpen)
    }
}

extension SyncClient {
    var isOut: Bool { link == .offline || link == .incompatible }
}

private struct OfflineLine: View {
    let waiting: Int

    var body: some View {
        HStack(spacing: 6) {
            BoardStatusDot(tone: .yellow)
            Text("Offline").boardFont(.body2Medium).foregroundStyle(Board.textPrimary)
            if waiting > 0 {
                Text("\(waiting) messages queued, sent when you reconnect")
                    .boardFont(.body2Regular)
                    .foregroundStyle(Board.textSecondary)
            }
        }
        .lineLimit(1)
        .minimumScaleFactor(0.8)
        .padding(.horizontal, 6)
        .frame(minHeight: 30)
        .padding(.leading, 4)
        .accessibilityElement(children: .combine)
    }
}

struct ChiefWorkingLine: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.frozenNow) private var frozenNow
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var startedAt = Date.now

    var body: some View {
        let chief = client.workspace.settings.chief
        let activity = client.workspace.chat.chiefActivity
        Group {
            if frozenNow != nil || reduceMotion {
                row(name: chief.displayName, activity: activity, phase: 0, elapsed: nil)
            } else {
                TimelineView(.periodic(from: .now, by: 0.2)) { timeline in
                    let elapsed = max(timeline.date.timeIntervalSince(startedAt), 0)
                    let phase = Int((elapsed * 5).rounded(.down)) % 3
                    row(name: chief.displayName, activity: activity, phase: phase, elapsed: elapsed)
                }
            }
        }
        .onAppear { startedAt = .now }
        .accessibilityElement(children: .combine)
    }

    private func row(
        name: String, activity: Chat.ChiefActivity?, phase: Int, elapsed: TimeInterval?
    ) -> some View {
        HStack(spacing: 6) {
            HStack(spacing: 2.5) {
                ForEach(0..<3, id: \.self) { index in
                    Circle()
                        .fill(Theme.blue.opacity(index == phase ? 1 : 0.35))
                        .frame(width: 4, height: 4)
                }
            }
            .accessibilityHidden(true)
            Text(workingLabel(name: name, activity: activity))
                .type(12.5, .medium)
                .foregroundStyle(Theme.text2)
                .lineLimit(1)
            if let elapsed {
                Text(verbatim: String(format: "%.1fs", elapsed))
                    .mono(11)
                    .foregroundStyle(Theme.muted)
                    .fixedSize()
            }
        }
        .padding(.leading, 6)
        .frame(minHeight: 30)
    }
}

private struct LearningLine: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client

    var body: some View {
        let learning = client.workspace.learning
        let tasks = learning.activeChiefTasksCount(agents: client.workspace.agents.agents)
        Button {
            app.chat.isLearningOpen.toggle()
            if app.chat.isLearningOpen {
                app.chat.isWatchersOpen = false
                app.chat.isSubagentsOpen = false
                app.chat.isPickerOpen = false
            }
        } label: {
            HStack(spacing: 6) {
                ChiefAvatar(
                    avatar: client.workspace.settings.chief.avatar, size: 19,
                    isAnimated: tasks > 0)
                Pulse(color: Theme.blue)
                Text("Learning · \(tasks) tasks").type(13, .semibold).foregroundStyle(Theme.text2)
            }
            .lineLimit(1)
            .padding(.leading, 6)
            .padding(.trailing, 9)
            .frame(minHeight: 30)
            .background(app.chat.isLearningOpen ? Theme.hover : .clear, in: .rect(cornerRadius: 10))
            .contentShape(.rect.inset(by: -5))
        }
        .buttonStyle(.plain)
        .padding(.leading, 4)
        .accessibilityLabel(
            "Learning in the background, \(Text("\(tasks) tasks")). Open memories and wiki"
        )
    }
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

private struct LearningPanel: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @State private var isAdding = false
    @State private var newFolder = ""
    @State private var newCategory: Learning.Category = .lesson
    @State private var newText = ""

    var body: some View {
        let entries = client.workspace.learning.entries
            .filter { $0.store == app.chat.learningStore }
            .sorted { $0.at > $1.at }
        BoardPopoverSurface(radius: 20, padding: 14, spacing: 0) {
            HStack(spacing: 6) {
                Text("Learning")
                    .boardFont(.headlineMedium)
                    .foregroundStyle(Board.textPrimary)
                Spacer(minLength: 0)
                BoardIconButton(icon: "plus", label: "Add entry", iconSize: 16, size: 28) {
                    if newFolder.isEmpty {
                        newFolder = client.workspace.settings.projects.first?.id ?? "general"
                    }
                    isAdding.toggle()
                }
                BoardCloseButton(size: .xs, label: "Close learning") {
                    app.chat.isLearningOpen = false
                }
            }
            BoardTabList(
                options: Learning.Store.allCases,
                selection: app.chat.learningStore,
                title: { $0 == .memorias ? "Memories" : "Wiki" }
            ) { app.chat.learningStore = $0 }
            .padding(.top, 4)

            if isAdding {
                VStack(alignment: .leading, spacing: 8) {
                    HStack(spacing: 8) {
                        TextField("Folder", text: $newFolder)
                            .mono(12.5)
                            .foregroundStyle(Board.textPrimary)
                            .autocorrectionDisabled()
                            .textInputAutocapitalization(.never)
                            .padding(.horizontal, 10)
                            .frame(minHeight: 34)
                            .modifier(BoardFieldBox(radius: 10))
                        Menu {
                            ForEach(
                                [Learning.Category.decision, .lesson, .avoidedMistake], id: \.self
                            ) { cat in
                                Button(cat.label) { newCategory = cat }
                            }
                        } label: {
                            BoardSelectTrigger(text: Text(newCategory.label), minHeight: 34)
                                .fixedSize(horizontal: true, vertical: false)
                        }
                    }
                    TextField("Write a memory or wiki note...", text: $newText, axis: .vertical)
                        .boardFont(.bodyRegular)
                        .foregroundStyle(Board.textPrimary)
                        .lineLimit(2...4)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 8)
                        .modifier(BoardFieldBox(radius: 10))
                    HStack(spacing: 8) {
                        Spacer()
                        Button("Cancel") {
                            isAdding = false
                            newText = ""
                        }
                        .buttonStyle(BoardButtonStyle(kind: .secondary, size: .small))
                        Button("Save") { saveEntry() }
                            .buttonStyle(BoardButtonStyle(kind: .primary, size: .small))
                    }
                }
                .padding(.vertical, 10)
                BoardHairline()
            }

            ScrollView {
                VStack(spacing: 0) {
                    if entries.isEmpty {
                        Text("Nothing saved yet.")
                            .boardFont(.bodyRegular)
                            .foregroundStyle(Board.textSecondary)
                            .padding(.vertical, 18)
                    }
                    ForEach(entries) { entry in
                        if entry.id != entries.first?.id { BoardHairline() }
                        LessonRow(entry: entry)
                    }
                }
            }
            .scrollBounceBehavior(.basedOnSize)
            .frame(maxHeight: 300)
            .fixedSize(horizontal: false, vertical: true)
        }
        .boardPopoverTransition(anchor: .bottom)
    }

    private func saveEntry() {
        let folder = newFolder.trimmingCharacters(in: .whitespacesAndNewlines)
        let text = newText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !folder.isEmpty, !text.isEmpty else { return }
        Task {
            if await app.attempt(
                .learning(
                    .add(
                        store: app.chat.learningStore, folder: folder, category: newCategory,
                        text: text)),
                done: "Changes saved")
            {
                newText = ""
                isAdding = false
            }
        }
    }
}

private struct LessonRow: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    let entry: Learning.Entry

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 6) {
                Text(entry.folder).mono(11.5).foregroundStyle(Theme.text3)
                Text(verbatim: "·")
                Text(entry.category.label).type(12.5, .semibold)
                    .foregroundStyle(entry.category == .lesson ? Theme.amber : Theme.green)
                Spacer(minLength: 6)
                Ticking(every: 60) { source(now: $0) }
                Button {
                    app.perform(.learning(.forget(id: entry.id)))
                } label: {
                    Icon("close", 12)
                        .foregroundStyle(Theme.muted)
                        .frame(width: 22, height: 22)
                        .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Delete")
            }
            .type(12.5)
            .foregroundStyle(Theme.muted)
            .lineLimit(1)
            Text(entry.text)
                .type(15)
                .foregroundStyle(Theme.text)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.top, 9)
        .padding(.bottom, 10)
        .accessibilityElement(children: .contain)
    }

    private func source(now: Int) -> Text {
        let when =
            entry.status == .reviewing
            ? Text("in review") : Moment.ago(entry.at, now: now, isShort: true)
        let agent = client.workspace.agents.agents.first { $0.id == entry.agent }
        return agent.map { Text("\($0.name) · \(when)") } ?? when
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
                let mentions: [ComposerPicker.MentionCandidate] =
                    if let botGroupMembers {
                        ComposerPicker.botGroupMentions(
                            members: botGroupMembers, query: triggerQuery, search: search)
                    } else {
                        ComposerPicker.mentions(
                            for: triggerQuery, search: search, in: client.workspace.state)
                    }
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
        case .mention: botGroupMembers != nil ? "Search bots..." : "Search agents..."
        case .command: "Search commands..."
        }
    }

    private var accessibilityTitle: LocalizedStringKey {
        switch kind {
        case .project: "Assign a project"
        case .mention: "Mention an agent"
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
