import HarnessPresentation
import HarnessProtocol
import HarnessSync
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

struct AgentDetail: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    let id: String

    var body: some View {
        let agent = client.workspace.agents.agents.first { $0.id == id }
        VStack(spacing: 0) {
            detailHead(agent)
            if let agent {
                AgentChatBody(
                    agent: agent,
                    showProviderPicker: true,
                    showTaskFallback: true,
                    nextTask: nil
                )
                .id(agent.id)
            } else if client.link == .connecting {
                ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                Text("This agent is no longer deployed.")
                    .type(15)
                    .foregroundStyle(Theme.text3)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .background(Theme.drawer)
        .toolbarVisibility(.hidden, for: .navigationBar)
    }

    private func detailHead(_ agent: Agents.Agent?) -> some View {
        let isWorking = agent?.isActive ?? false
        return HStack(spacing: 8) {
            IconButton(icon: "back", label: "Back to Deployed agents", size: 19, width: 38) {
                app.agentPath = []
            }
            if let agent {
                DeployedAvatar(
                    agent: agent, profiles: client.workspace.settings.agents, size: 30,
                    isAnimated: isWorking)
                Text(agent.name).type(17, .bold).foregroundStyle(Theme.text)
                    .lineLimit(1)
                    .accessibilityAddTraits(.isHeader)
                FolderChip(folder: agent.folder)
            }
            Spacer(minLength: 4)
            if let agent, agent.hasLiveBrowser(in: client.workspace.browser) {
                BoardUsingBrowserPill(label: "Using browser") {
                    app.browser = agent.id
                }
                .accessibilityLabel("Open the live browser of \(agent.name)")
            }
            BoardCloseButton(size: .sm, label: "Close") { app.sheet = nil }
                .padding(.trailing, 4)
        }
        .padding(.top, 14)
        .padding(.leading, 4)
        .padding(.trailing, 8)
        .frame(minHeight: 62)
    }
}

struct AgentChatBody: View {
    private static let bottomAnchorId = "__agent-chat-bottom__"

    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @Environment(\.frozenNow) private var frozenNow
    @Environment(\.scenePhase) private var scenePhase

    let agent: Agents.Agent
    let showProviderPicker: Bool
    let showTaskFallback: Bool
    let nextTask: Agents.ScheduledTask?

    @State private var draft = ""
    @State private var stagedAttachments: [ChatModel.StagedAttachment] = []
    @State private var isPhotoPickerOpen = false
    @State private var isFileImporterOpen = false
    @State private var photoSelection: [PhotosPickerItem] = []
    @State private var isProviderPickerOpen = false
    @State private var isProgressOpen = false
    @State private var isSubagentsOpen = false
    @State private var expandedToolIds: Set<String> = []
    @State private var expandedToolGroups: Set<String> = []
    @State private var isPickerOpen = false
    @State private var pickerKind: ComposerPicker.Kind = .project
    @State private var pickerSearch = ""
    private struct ScrollSnapshot: Equatable {
        let isNearBottom: Bool
        let containerHeight: CGFloat
        let contentHeight: Int
    }

    @State private var isSending = false
    @State private var isPinnedToBottom = true
    @State private var isUserScrolling = false
    @State private var lastNearBottom = true
    @State private var lastContainerHeight: CGFloat = 0
    @State private var lastContentHeight: CGFloat = 0
    @State private var scrollToBottomTrigger = 0
    @State private var scrollTask: Task<Void, Never>?
    @State private var recorder = Recorder()
    @State private var pendingAudio: (mime: String, dataB64: String, durationMs: Int)?
    @FocusState private var focus: ChatField?

    var body: some View {
        VStack(spacing: 0) {
            agentConversation(agent)
            agentComposerDock(agent)
        }
        .onChange(of: focus) { _, next in
            if next == nil { isPickerOpen = false }
        }
        .onDisappear {
            scrollTask?.cancel()
            scrollTask = nil
            if recorder.isRecording { recorder.cancel() }
        }
        .photosPicker(
            isPresented: $isPhotoPickerOpen,
            selection: $photoSelection,
            maxSelectionCount: 10,
            matching: .any(of: [.images, .videos])
        )
        .onChange(of: photoSelection) { _, items in
            guard !items.isEmpty else { return }
            photoSelection = []
            Task { await importPhotos(items) }
        }
        .fileImporter(
            isPresented: $isFileImporterOpen,
            allowedContentTypes: [.item],
            allowsMultipleSelection: true
        ) { result in
            switch result {
            case .success(let urls): Task { await importFiles(urls) }
            case .failure: app.notify("Could not open the selected file.")
            }
        }
        .sheet(isPresented: $isProviderPickerOpen) {
            let providerId = Providers.canonicalId(agent.provider)
            let effort =
                agent.effort.flatMap { $0.isEmpty ? nil : $0 }
                ?? (client.workspace.settings.chief.effort.isEmpty
                    ? "high" : client.workspace.settings.chief.effort)
            ProviderPickerSheet(
                providers: client.workspace.providers.deduplicated,
                selectedProvider: providerId,
                selectedModel: agent.model ?? "",
                selectedEffort: effort,
                allowProviderChange: false,
                allowModelChange: false,
                onSelectProvider: { _ in },
                onSelectModel: { _, _ in },
                onSelectEffort: { nextEffort in
                    app.perform(.agents(.setEffort(agent: agent.id, effort: nextEffort)))
                }
            )
            .preferredColorScheme(client.colorScheme)
        }
    }

    private func agentConversation(_ agent: Agents.Agent) -> some View {
        let items = buildTimeline(for: agent)
        let lastItemId = items.last?.id
        let lastMessageLine: AgentChatLine? = items.last(where: {
            if case .message = $0 { true } else { false }
        }).flatMap {
            if case .message(let l) = $0 { l } else { nil }
        }
        let lastAgentId: String? = items.last(where: {
            if case .message(let l) = $0 { l.sender == .agent } else { false }
        }).flatMap {
            if case .message(let l) = $0 { l.id } else { nil }
        }
        let lastLineTextCount = lastMessageLine?.text.count ?? 0

        return ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 18) {
                    ForEach(items) { item in
                        Group {
                            switch item {
                            case .message(let line):
                                if let notice = line.scheduledRun {
                                    ScheduledRunNoticePill(notice: notice, isGroup: false)
                                } else {
                                    AgentMessageRow(
                                        line: line,
                                        agent: agent,
                                        isArriving: agent.isActive && line.id == lastAgentId,
                                        onCopy: { text in
                                            UIPasteboard.general.string = text
                                            app.notify("Copied")
                                        },
                                        onReuse: { text in
                                            appendDraft(text)
                                            focus = .message
                                        })
                                }
                            case .toolGroup(let groupKey, let calls):
                                AgentToolCallGroupView(
                                    groupKey: groupKey,
                                    calls: calls,
                                    expandedToolIds: $expandedToolIds,
                                    expandedToolGroups: $expandedToolGroups)
                            }
                        }
                        .id(item.id)
                    }
                    Color.clear
                        .frame(height: 1)
                        .id(Self.bottomAnchorId)
                }
                .scrollTargetLayout()
                .padding(.horizontal, 16)
                .padding(.top, 12)
                .padding(.bottom, 18)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .defaultScrollAnchor(.bottom, for: .initialOffset)
            .scrollIndicators(.hidden)
            .scrollDismissesKeyboard(.interactively)
            .onScrollPhaseChange { _, newPhase in
                switch newPhase {
                case .tracking, .interacting, .decelerating:
                    isUserScrolling = true
                    scrollTask?.cancel()
                    scrollTask = nil
                case .animating where scrollTask == nil:
                    isUserScrolling = true
                case .idle:
                    if isUserScrolling {
                        isPinnedToBottom = lastNearBottom
                        isUserScrolling = false
                    }
                default:
                    break
                }
            }
            .onScrollGeometryChange(for: ScrollSnapshot.self) { geo in
                ScrollSnapshot(
                    isNearBottom: ChatScrollStickiness.isNearBottom(
                        contentHeight: geo.contentSize.height,
                        contentInsetBottom: geo.contentInsets.bottom,
                        offsetY: geo.contentOffset.y,
                        containerHeight: geo.containerSize.height),
                    containerHeight: geo.containerSize.height,
                    contentHeight: Int(geo.contentSize.height.rounded()))
            } action: { _, snap in
                let shouldReanchor = ChatScrollStickiness.shouldReanchor(
                    previousContainerHeight: Double(lastContainerHeight),
                    containerHeight: Double(snap.containerHeight),
                    previousContentHeight: Double(lastContentHeight),
                    contentHeight: Double(snap.contentHeight),
                    isPinnedToBottom: isPinnedToBottom,
                    isUserScrolling: isUserScrolling)
                lastContainerHeight = snap.containerHeight
                lastContentHeight = CGFloat(snap.contentHeight)
                lastNearBottom = snap.isNearBottom
                if snap.isNearBottom || isUserScrolling {
                    isPinnedToBottom = snap.isNearBottom
                }
                if shouldReanchor {
                    scrollToBottom(proxy: proxy, lastItemId: lastItemId)
                }
            }
            .onAppear {
                if isPinnedToBottom && !isUserScrolling {
                    scrollToBottom(proxy: proxy, lastItemId: lastItemId)
                }
            }
            .task(id: agent.id) {
                if isPinnedToBottom && !isUserScrolling {
                    scrollToBottom(proxy: proxy, lastItemId: lastItemId)
                }
            }
            .onChange(of: scenePhase) { _, phase in
                if phase == .active && isPinnedToBottom && !isUserScrolling {
                    scrollToBottom(proxy: proxy, lastItemId: lastItemId)
                }
            }
            .onChange(of: scrollToBottomTrigger) { _, _ in
                isPinnedToBottom = true
                scrollToBottom(proxy: proxy, lastItemId: lastItemId)
            }
            .onChange(of: items.count) { oldCount, newCount in
                guard newCount > oldCount else { return }
                let latestIsOwner: Bool =
                    if case .message(let line) = items.last {
                        line.sender == .owner
                    } else {
                        false
                    }
                if isPinnedToBottom || latestIsOwner {
                    isPinnedToBottom = true
                    scrollToBottom(proxy: proxy, lastItemId: lastItemId)
                }
            }
            .onChange(of: lastMessageLine?.id) { _, _ in
                if isPinnedToBottom || lastMessageLine?.sender == .owner {
                    isPinnedToBottom = true
                    scrollToBottom(proxy: proxy, lastItemId: lastItemId)
                }
            }
            .onChange(of: lastLineTextCount) { _, _ in
                if isPinnedToBottom && !isUserScrolling {
                    proxy.scrollTo(Self.bottomAnchorId, anchor: .bottom)
                }
            }
            .onChange(of: agent.toolCalls.count) { _, _ in
                if isPinnedToBottom && !isUserScrolling {
                    scrollToBottom(proxy: proxy, lastItemId: lastItemId)
                }
            }
            .onChange(of: agent.isActive) { _, _ in
                if isPinnedToBottom && !isUserScrolling {
                    scrollToBottom(proxy: proxy, lastItemId: lastItemId)
                }
            }
        }
        .accessibilityLabel("Conversation")
    }

    private func scrollToBottom(proxy: ScrollViewProxy, lastItemId: String?) {
        scrollTask?.cancel()
        guard isPinnedToBottom, !isUserScrolling else { return }
        if let lastItemId {
            proxy.scrollTo(lastItemId, anchor: .bottom)
        }
        proxy.scrollTo(Self.bottomAnchorId, anchor: .bottom)
        scrollTask = Task { @MainActor in
            defer { scrollTask = nil }
            for delayMs in [0, 50, 160, 320] {
                if delayMs > 0 {
                    try? await Task.sleep(for: .milliseconds(delayMs))
                } else {
                    await Task.yield()
                }
                guard !Task.isCancelled, isPinnedToBottom, !isUserScrolling else { return }
                if let lastItemId {
                    proxy.scrollTo(lastItemId, anchor: .bottom)
                }
                proxy.scrollTo(Self.bottomAnchorId, anchor: .bottom)
            }
        }
    }

    private func agentComposerDock(_ agent: Agents.Agent) -> some View {
        let isWorking = agent.isActive
        let progressModel = AgentProgressModel.build(for: agent)
        let subagentsModel = SubagentsModel.build(for: agent.id, in: client.workspace.agents)
        let providerId = Providers.canonicalId(agent.provider)
        let providerInfo = client.workspace.providers.providers.first {
            Providers.canonicalId($0.id) == providerId
        }
        let modelLabel =
            agent.model.flatMap { $0.isEmpty ? nil : providerInfo?.displayName(for: $0) ?? $0 }
            ?? ""
        let effort =
            agent.effort.flatMap { $0.isEmpty ? nil : $0 }
            ?? client.workspace.settings.chief.effort
        let hasDraft =
            !draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            || !stagedAttachments.isEmpty
            || pendingAudio != nil

        return VStack(alignment: .leading, spacing: 4) {
            if let nextTask {
                let syncedLang = client.workspace.settings.general.language
                let lang = syncedLang.isEmpty ? app.language : syncedLang
                let nowMs = frozenNow ?? Int(Date().timeIntervalSince1970 * 1000)
                let when: String =
                    if let nextTs = nextTask.nextRunAt ?? nextTask.schedule.nextRunAt(afterMs: nowMs)
                    {
                        BotScheduleFormatter.relativeNext(
                            nextAt: nextTs,
                            nowMs: nowMs,
                            schedule: nextTask.schedule,
                            lang: lang)
                    } else {
                        BotScheduleFormatter.shortTime(nextTask.schedule)
                    }
                HStack(spacing: 6) {
                    Image(systemName: "clock")
                        .font(.system(size: 11))
                        .foregroundStyle(Theme.text3)
                    Text("Next:")
                        .type(12)
                        .foregroundStyle(Theme.text3)
                    Text(verbatim: "\(when) · \(nextTask.name)")
                        .type(12, .medium)
                        .foregroundStyle(Theme.text2)
                        .lineLimit(1)
                    Spacer()
                }
                .padding(.horizontal, 6)
                .padding(.bottom, 2)
            }

            if isWorking || progressModel != nil || subagentsModel != nil {
                HStack(spacing: 6) {
                    if isWorking {
                        AgentWorkingLine(name: agent.name, activity: agent.activity)
                    }
                    Spacer(minLength: 4)
                    if let subagentsModel {
                        SubagentsPill(model: subagentsModel, isOpen: isSubagentsOpen) {
                            isSubagentsOpen.toggle()
                            if isSubagentsOpen {
                                isProgressOpen = false
                                isPickerOpen = false
                            }
                        }
                    }
                    if let progressModel {
                        AgentProgressPill(model: progressModel, isOpen: isProgressOpen) {
                            isProgressOpen.toggle()
                            if isProgressOpen {
                                isSubagentsOpen = false
                                isPickerOpen = false
                            }
                        }
                    }
                }
                .padding(.horizontal, 4)
            }

            BoardComposerCard(isActive: focus == .message || recorder.isRecording) {
                if recorder.isRecording {
                    RecordingBar(recorder: recorder) {
                        sendRecording(to: agent)
                    }
                } else if let pending = pendingAudio {
                    HStack {
                        VoiceLength(seconds: pending.durationMs / 1000)
                        Spacer(minLength: 0)
                        if !isSending {
                            IconButton(icon: "close", label: "Discard recording", size: 14) {
                                pendingAudio = nil
                            }
                        }
                        BoardComposerSendButton(
                            size: 36, disabled: isSending || client.isReadOnly
                        ) {
                            retryPendingAudio(to: agent)
                        }
                    }
                    .frame(minHeight: 36)
                } else {
                    if !stagedAttachments.isEmpty {
                        StagedAttachmentStrip(items: stagedAttachments) { rid in
                            stagedAttachments.removeAll { $0.id == rid }
                        }
                    }
                    let prompt: LocalizedStringKey = "Message \(agent.name)..."
                    TextField(
                        prompt, text: $draft,
                        prompt: Text(prompt).foregroundStyle(Board.textTertiary),
                        axis: .vertical
                    )
                    .type(16)
                    .foregroundStyle(Board.textPrimary)
                    .lineLimit(1...7)
                    .focused($focus, equals: .message)
                    .frame(minHeight: 24)
                    .padding(.trailing, 8)
                    .onChange(of: draft) { old, new in draftChanged(from: old, to: new) }

                    HStack(spacing: 4) {
                        Menu {
                            Button {
                                isPhotoPickerOpen = true
                            } label: {
                                Label("Photos & Videos", systemImage: "photo.on.rectangle.angled")
                            }
                            Button {
                                isFileImporterOpen = true
                            } label: {
                                Label("Files", systemImage: "doc")
                            }
                        } label: {
                            Icon("plus", 18)
                                .foregroundStyle(Board.foregroundIconSecondary)
                                .frame(width: 36, height: 36)
                                .contentShape(.circle.inset(by: -4))
                        }
                        .buttonStyle(BoardComposerRoundButtonStyle(size: 36))
                        .accessibilityLabel("Attach files")
                        .padding(.leading, -8)

                        if showProviderPicker {
                            ProviderTriggerButton(
                                providerId: providerId,
                                modelName: modelLabel,
                                effort: effort,
                                isOpen: isProviderPickerOpen
                            ) {
                                isProviderPickerOpen = true
                            }
                        }

                        Spacer(minLength: 0)

                        MicButton(recorder: recorder) {
                            focus = nil
                            isPickerOpen = false
                        }

                        if isWorking {
                            BoardComposerStopButton(size: 36) {
                                app.perform(.agents(.stop(agent: agent.id)))
                            }
                        }
                        if !isWorking || hasDraft {
                            BoardComposerSendButton(
                                size: 36, disabled: isSending || client.isReadOnly
                            ) {
                                send(to: agent)
                            }
                        }
                    }
                    .frame(height: 36)
                }
            }
            .disabled(client.isReadOnly)
        }
        .overlay(alignment: .top) {
            Group {
                if isPickerOpen {
                    ComposerPickerOverlay(
                        kind: pickerKind,
                        draft: draft,
                        providerId: agent.provider,
                        search: $pickerSearch,
                        focus: $focus,
                        onChooseProject: { folder in
                            draft = ComposerPicker.insertProject(folder, in: draft)
                            isPickerOpen = false
                            focus = .message
                        },
                        onChooseMention: { name in
                            draft = ComposerPicker.insertMention(name, in: draft)
                            isPickerOpen = false
                            focus = .message
                        },
                        onChooseCommand: { name in
                            draft = ComposerPicker.insertCommand(name, in: draft)
                            isPickerOpen = false
                            focus = .message
                        })
                } else if isSubagentsOpen, let subagentsModel {
                    SubagentsPopover(model: subagentsModel) { isSubagentsOpen = false }
                } else if isProgressOpen, let progressModel {
                    AgentProgressPopover(model: progressModel) { isProgressOpen = false }
                }
            }
            .alignmentGuide(.top, computeValue: DockLayout.aboveTop)
        }
        .padding(.horizontal, 10)
        .padding(.bottom, 10)
        .animation(.easeOut(duration: 0.16), value: isPickerOpen)
        .animation(.easeOut(duration: 0.16), value: isProgressOpen)
        .animation(.easeOut(duration: 0.16), value: isSubagentsOpen)
    }

    private func buildTimeline(for agent: Agents.Agent) -> [AgentTimelineItem] {
        let lines = buildLines(for: agent)
        let messageIds = Set(agent.messages.map(\.id))
        var items: [AgentTimelineItem] = []

        func appendTools(after anchor: String?) {
            var idx = 0
            while idx < agent.toolCalls.count {
                let matches: Bool =
                    if let anchor {
                        agent.toolCalls[idx].afterMessage == anchor
                    } else {
                        agent.toolCalls[idx].afterMessage == nil
                            || !messageIds.contains(agent.toolCalls[idx].afterMessage ?? "")
                    }
                if !matches {
                    idx += 1
                    continue
                }
                let start = idx
                while idx < agent.toolCalls.count {
                    let same: Bool =
                        if let anchor {
                            agent.toolCalls[idx].afterMessage == anchor
                        } else {
                            agent.toolCalls[idx].afterMessage == nil
                                || !messageIds.contains(agent.toolCalls[idx].afterMessage ?? "")
                        }
                    if !same { break }
                    idx += 1
                }
                let slice = Array(agent.toolCalls[start..<idx])
                items.append(.toolGroup(key: "tools-\(slice[0].id)", calls: slice))
            }
        }

        var insertedInitialTools = false
        for line in lines {
            if line.id == "task-0" {
                items.append(.message(line))
                appendTools(after: nil)
                insertedInitialTools = true
            } else {
                if !insertedInitialTools {
                    appendTools(after: nil)
                    insertedInitialTools = true
                }
                items.append(.message(line))
                if messageIds.contains(line.id) {
                    appendTools(after: line.id)
                }
            }
        }
        if !insertedInitialTools {
            appendTools(after: nil)
        }
        return items
    }

    private func buildLines(for agent: Agents.Agent) -> [AgentChatLine] {
        var lines: [AgentChatLine] = []
        if showTaskFallback {
            let taskInMessages: Bool = {
                guard let first = agent.messages.first else { return false }
                let isLeader = first.sender == .chief || first.sender == .owner
                let nearStart = abs(first.at - agent.startedAt) <= 1000
                return isLeader && (nearStart || noteRepeats(agent.task, in: first.text))
            }()
            if !agent.task.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
                !taskInMessages
            {
                lines.append(
                    AgentChatLine(
                        id: "task-0", sender: .chief, text: agent.task, attachments: [],
                        error: nil, scheduledRun: nil))
            }
        }
        for message in agent.messages {
            lines.append(
                AgentChatLine(
                    id: message.id, sender: message.sender, text: message.text,
                    attachments: message.attachments, error: message.error,
                    scheduledRun: message.scheduledRun))
        }
        if showTaskFallback {
            let hasAgentMessage = agent.messages.contains { $0.sender == .agent }
            if !agent.answer.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
                !hasAgentMessage
            {
                lines.append(
                    AgentChatLine(
                        id: "task-1", sender: .agent, text: agent.answer, attachments: [],
                        error: nil, scheduledRun: nil))
            }
            if agent.messages.isEmpty, case .task(let note) = agent.inspector {
                let trimmed = note.trimmingCharacters(in: .whitespacesAndNewlines)
                if !trimmed.isEmpty, !noteRepeats(trimmed, in: agent.answer) {
                    lines.append(
                        AgentChatLine(
                            id: "task-note",
                            sender: .agent,
                            text: agent.status == .failed ? "" : trimmed,
                            attachments: [],
                            error: agent.status == .failed ? trimmed : nil,
                            scheduledRun: nil))
                }
            }
        }
        return lines
    }

    private func noteRepeats(_ note: String, in answer: String) -> Bool {
        let trimmedNote = note.trimmingCharacters(in: .whitespacesAndNewlines)
        let trimmedAnswer = answer.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedNote.isEmpty, !trimmedAnswer.isEmpty else { return false }
        let clean =
            trimmedNote.hasSuffix("...")
            ? String(trimmedNote.dropLast(3)).trimmingCharacters(in: .whitespaces)
            : trimmedNote
        return !clean.isEmpty && trimmedAnswer.hasPrefix(clean)
    }

    private func draftChanged(from old: String, to new: String) {
        guard let trigger = ComposerPicker.trigger(in: new) else {
            isPickerOpen = false
            return
        }
        pickerKind = trigger.kind
        let justTyped =
            new.count == old.count + 1
            && (new.last == "#" || new.last == "@" || new.last == "/")
        if justTyped {
            pickerSearch = ""
            isPickerOpen = true
            isProgressOpen = false
            isSubagentsOpen = false
        }
    }

    private func appendDraft(_ text: String) {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        if draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            draft = trimmed
        } else {
            draft += "\n\(trimmed)"
        }
    }

    private func send(to agent: Agents.Agent) {
        guard !isSending else { return }
        if stagedAttachments.contains(where: {
            if case .uploading = $0.state { true } else { false }
        }) {
            app.notify("Wait for attachments to finish uploading.")
            return
        }
        let sentDraft = draft
        let text = sentDraft.trimmingCharacters(in: .whitespacesAndNewlines)
        let readyItems = stagedAttachments.compactMap { item -> (UUID, Chat.Attachment)? in
            if case .ready(let attachment) = item.state { (item.id, attachment) } else { nil }
        }
        let ready = readyItems.map(\.1)
        let sentAttachmentIds = Set(readyItems.map(\.0))
        guard !text.isEmpty || !ready.isEmpty else {
            focus = .message
            return
        }
        isSending = true
        Task {
            if await app.attempt(
                .agents(.sendMessage(agent: agent.id, text: text, attachments: ready)))
            {
                if draft == sentDraft {
                    draft = ""
                    isPickerOpen = false
                }
                stagedAttachments.removeAll { sentAttachmentIds.contains($0.id) }
                scrollToBottomTrigger += 1
            }
            isSending = false
        }
    }

    private func sendRecording(to agent: Agents.Agent) {
        do {
            guard case .audio(let mime, let data, let durationMs) = try recorder.finish() else {
                return
            }
            let encoded = data.base64EncodedString()
            pendingAudio = (mime: mime, dataB64: encoded, durationMs: durationMs)
            retryPendingAudio(to: agent)
        } catch {
            app.notify("Could not read the recording.")
        }
    }

    private func retryPendingAudio(to agent: Agents.Agent) {
        guard let pending = pendingAudio, !isSending else { return }
        isSending = true
        Task {
            if await app.attempt(
                .agents(
                    .requestChangesAudio(
                        agent: agent.id, gate: nil, mime: pending.mime, dataB64: pending.dataB64)))
            {
                pendingAudio = nil
                scrollToBottomTrigger += 1
            }
            isSending = false
        }
    }

    private func importPhotos(_ items: [PhotosPickerItem]) async {
        for (index, item) in items.enumerated() {
            guard let data = try? await item.loadTransferable(type: Data.self), !data.isEmpty
            else {
                app.notify("Could not read the selected media.")
                continue
            }
            let type = item.supportedContentTypes.first ?? .data
            let mime = type.preferredMIMEType ?? "application/octet-stream"
            let ext = type.preferredFilenameExtension ?? "bin"
            let isVideo = type.conforms(to: .movie) || mime.hasPrefix("video/")
            let name = isVideo ? "video-\(index + 1).\(ext)" : "photo-\(index + 1).\(ext)"
            let thumb = isVideo ? nil : UIImage(data: data)
            let kind: Chat.AttachmentKind = isVideo ? .video : .image
            await stageAndUpload(name: name, mime: mime, kind: kind, data: data, thumbnail: thumb)
        }
    }

    private func importFiles(_ urls: [URL]) async {
        for url in urls {
            let granted = url.startAccessingSecurityScopedResource()
            defer { if granted { url.stopAccessingSecurityScopedResource() } }
            guard let data = try? Data(contentsOf: url), !data.isEmpty else {
                app.notify("Could not read \(url.lastPathComponent).")
                continue
            }
            let type = UTType(filenameExtension: url.pathExtension)
            let mime = type?.preferredMIMEType ?? "application/octet-stream"
            let kind: Chat.AttachmentKind =
                if mime.hasPrefix("image/") { .image }
                else if mime.hasPrefix("video/") { .video }
                else { .file }
            let thumb = kind == .image ? UIImage(data: data) : nil
            await stageAndUpload(
                name: url.lastPathComponent, mime: mime, kind: kind, data: data, thumbnail: thumb)
        }
    }

    private func stageAndUpload(
        name: String, mime: String, kind: Chat.AttachmentKind, data: Data, thumbnail: UIImage?
    ) async {
        let staged = ChatModel.StagedAttachment(
            name: name, kind: kind, thumbnail: thumbnail, state: .uploading)
        stagedAttachments.append(staged)
        do {
            let uploaded = try await client.uploadAttachment(name: name, mime: mime, data: data)
            if let index = stagedAttachments.firstIndex(where: { $0.id == staged.id }) {
                stagedAttachments[index].state = .ready(uploaded)
            }
        } catch {
            stagedAttachments.removeAll { $0.id == staged.id }
            app.notify("Could not upload \(name).")
        }
    }
}

private enum AgentTimelineItem: Identifiable {
    case message(AgentChatLine)
    case toolGroup(key: String, calls: [Agents.ToolCall])

    var id: String {
        switch self {
        case .message(let line): "msg-\(line.id)"
        case .toolGroup(let key, _): key
        }
    }
}

private struct AgentToolCallGroupView: View {
    @Environment(\.frozenNow) private var frozenNow
    let groupKey: String
    let calls: [Agents.ToolCall]
    @Binding var expandedToolIds: Set<String>
    @Binding var expandedToolGroups: Set<String>

    private static let compactThreshold = 4

    var body: some View {
        let hasRunning = calls.contains { $0.status == .running }
        if hasRunning {
            Ticking(every: 1) { nowMs in
                content(nowMs: nowMs)
            }
        } else {
            content(nowMs: frozenNow ?? Int(Date().timeIntervalSince1970 * 1000))
        }
    }

    @ViewBuilder
    private func content(nowMs: Int) -> some View {
        if calls.count <= Self.compactThreshold {
            VStack(alignment: .leading, spacing: 2) {
                ForEach(calls) { call in
                    toolRow(call, nowMs: nowMs, nested: false)
                }
            }
        } else {
            let running = calls.count { $0.status == .running }
            let anyFailed = calls.contains { $0.status == .failed }
            let isOpen = expandedToolGroups.contains(groupKey)
            VStack(alignment: .leading, spacing: 2) {
                Button {
                    if !expandedToolGroups.remove(groupKey).isNil {
                        return
                    }
                    expandedToolGroups.insert(groupKey)
                } label: {
                    HStack(spacing: 7) {
                        if running > 0 {
                            OrangeSpinnerGlyph(size: 13, lineWidth: 1.8)
                        } else if anyFailed {
                            Image(systemName: "exclamationmark.circle.fill")
                                .font(.system(size: 13))
                                .foregroundStyle(Theme.red)
                        } else {
                            Image(systemName: "chevron.left.forwardslash.chevron.right")
                                .font(.system(size: 12, weight: .medium))
                                .foregroundStyle(Theme.text3)
                        }
                        summaryTitle(count: calls.count, running: running)
                            .type(12.5, .medium)
                            .foregroundStyle(running > 0 ? Theme.text : Theme.text2)
                            .lineLimit(1)
                        Spacer(minLength: 4)
                        Image(systemName: "chevron.right")
                            .font(.system(size: 11, weight: .semibold))
                            .foregroundStyle(Theme.text3)
                            .rotationEffect(.degrees(isOpen ? 90 : 0))
                    }
                    .frame(minHeight: 26)
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)

                if isOpen {
                    VStack(alignment: .leading, spacing: 2) {
                        ForEach(calls) { call in
                            toolRow(call, nowMs: nowMs, nested: true)
                        }
                    }
                    .padding(.leading, 12)
                    .overlay(alignment: .leading) {
                        Rectangle()
                            .fill(Board.separatorBorder)
                            .frame(width: 1)
                            .padding(.leading, 5)
                    }
                } else if let active = calls.last(where: { $0.status == .running }) {
                    toolRow(active, nowMs: nowMs, nested: true)
                        .padding(.leading, 18)
                }
            }
        }
    }

    @ViewBuilder
    private func summaryTitle(count: Int, running: Int) -> Text {
        if running > 0 {
            count == 1 ? Text("Running 1 tool") : Text("Using \(count) tools")
        } else {
            count == 1 ? Text("Used 1 tool") : Text("Used \(count) tools")
        }
    }

    @ViewBuilder
    private func toolRow(_ call: Agents.ToolCall, nowMs: Int, nested: Bool) -> some View {
        let hasDetails =
            !call.targets.isEmpty
            || !(call.detail?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true)
        let isOpen = hasDetails && expandedToolIds.contains(call.id)
        let dur = durationLabel(call, nowMs: nowMs)
        VStack(alignment: .leading, spacing: 4) {
            Button {
                guard hasDetails else { return }
                if expandedToolIds.remove(call.id) == nil {
                    expandedToolIds.insert(call.id)
                }
            } label: {
                HStack(spacing: 7) {
                    toolGlyph(call)
                    Group {
                        if call.status == .failed {
                            Text("Failed") + Text(verbatim: " · ") + Text(toolCallLabel(call))
                        } else {
                            Text(toolCallLabel(call))
                        }
                    }
                        .type(nested ? 12 : 12.5, call.status == .running ? .medium : .regular)
                        .foregroundStyle(
                            call.status == .running
                                ? Theme.text
                                : (call.status == .failed ? Theme.red : Theme.text2)
                        )
                        .lineLimit(1)
                    Spacer(minLength: 4)
                    if let dur {
                        Text(verbatim: dur)
                            .mono(10.5)
                            .foregroundStyle(Theme.text3)
                    }
                    if hasDetails {
                        Image(systemName: "chevron.right")
                            .font(.system(size: 11, weight: .semibold))
                            .foregroundStyle(Theme.text3)
                            .rotationEffect(.degrees(isOpen ? 90 : 0))
                    }
                }
                .frame(minHeight: nested ? 24 : 26)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .disabled(!hasDetails)

            if isOpen {
                VStack(alignment: .leading, spacing: 5) {
                    if !call.targets.isEmpty {
                        ScrollView(.horizontal, showsIndicators: false) {
                            HStack(spacing: 5) {
                                ForEach(call.targets, id: \.self) { chip in
                                    Text(verbatim: chip)
                                        .mono(11)
                                        .foregroundStyle(Theme.text2)
                                        .padding(.horizontal, 6)
                                        .padding(.vertical, 2)
                                        .background(Theme.hover, in: .rect(cornerRadius: 5))
                                }
                            }
                        }
                    }
                    if let detail = call.detail?.trimmingCharacters(in: .whitespacesAndNewlines),
                        !detail.isEmpty
                    {
                        Text(verbatim: detail)
                            .mono(call.kind == .running && call.status != .failed ? 11 : 11.5)
                            .foregroundStyle(call.status == .failed ? Theme.red : Theme.text3)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
                .padding(.leading, 20)
                .padding(.bottom, 4)
            }
        }
    }

    @ViewBuilder
    private func toolGlyph(_ call: Agents.ToolCall) -> some View {
        switch call.status {
        case .running:
            OrangeSpinnerGlyph(size: 13, lineWidth: 1.8)
        case .failed:
            Image(systemName: "exclamationmark.circle.fill")
                .font(.system(size: 13))
                .foregroundStyle(Theme.red)
        case .done:
            Image(systemName: sfSymbol(for: call.kind))
                .font(.system(size: 12, weight: .medium))
                .foregroundStyle(Theme.text3)
                .frame(width: 14)
        }
    }

    private func sfSymbol(for kind: Chat.ActivityKind) -> String {
        switch kind {
        case .reading: "doc.text"
        case .editing: "pencil"
        case .searching: "magnifyingglass"
        case .running: "chevron.left.forwardslash.chevron.right"
        case .browsing: "globe"
        case .delegating: "person.2"
        case .thinking: "sparkles"
        case .replying: "bubble.left"
        }
    }

    private func durationLabel(_ call: Agents.ToolCall, nowMs: Int) -> String? {
        guard call.startedAt > 0 else { return nil }
        let end = call.finishedAt ?? nowMs
        let secs = max(0, end - call.startedAt) / 1000
        if secs == 0 && call.status == .done { return nil }
        if secs < 60 { return "\(secs)s" }
        return String(format: "%dm %02ds", secs / 60, secs % 60)
    }
}

private extension Optional {
    var isNil: Bool { self == nil }
}

private struct AgentChatLine: Identifiable {
    let id: String
    let sender: Agents.MessageSender
    let text: String
    let attachments: [Chat.Attachment]
    let error: String?
    let scheduledRun: Agents.ScheduledRunNotice?

    var copyText: String {
        if !text.isEmpty { return text }
        if let error, !error.isEmpty { return error }
        return attachments.map(\.name).joined(separator: ", ")
    }
}

private struct AgentMessageRow: View {
    @Environment(SyncClient.self) private var client
    let line: AgentChatLine
    let agent: Agents.Agent
    let isArriving: Bool
    let onCopy: (String) -> Void
    let onReuse: (String) -> Void

    var body: some View {
        Group {
            switch line.sender {
            case .owner:
                VStack(alignment: .trailing, spacing: 6) {
                    if !line.attachments.isEmpty {
                        ChatAttachmentsView(attachments: line.attachments, alignment: .trailing)
                    }
                    if !line.text.isEmpty || line.attachments.isEmpty {
                        Bubble(text: line.text)
                    }
                    if let error = line.error { Failure(text: error) }
                }
                .frame(maxWidth: .infinity, alignment: .trailing)
            case .chief, .agent:
                VStack(alignment: .leading, spacing: 6) {
                    HStack(spacing: 7) {
                        if line.sender == .chief {
                            ChiefAvatar(
                                avatar: client.workspace.settings.chief.avatar, size: 20)
                            Text(client.workspace.settings.chief.displayName)
                                .type(13.5, .semibold)
                                .foregroundStyle(Theme.text2)
                        } else if agent.isBot {
                            ChiefAvatar(avatar: agent.botAvatar, size: 20)
                            Text(agent.name)
                                .type(13.5, .semibold)
                                .foregroundStyle(Theme.text2)
                        } else {
                            DeployedAvatar(
                                agent: agent, profiles: client.workspace.settings.agents, size: 20,
                                isAnimated: isArriving)
                            Text(agent.name)
                                .type(13.5, .semibold)
                                .foregroundStyle(Theme.text2)
                        }
                    }
                    if !line.attachments.isEmpty {
                        ChatAttachmentsView(attachments: line.attachments, alignment: .leading)
                    }
                    if !line.text.isEmpty {
                        MarkdownText(source: line.text, isArriving: isArriving)
                    }
                    if let error = line.error { Failure(text: error) }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .contentShape(.rect)
        .contextMenu {
            Button("Copy") { onCopy(line.copyText) }
            Button("Copy as quote") {
                let quoted = line.copyText.split(
                    separator: "\n", omittingEmptySubsequences: false
                ).map { "> \($0)" }.joined(separator: "\n")
                onCopy(quoted)
            }
            Button("Reuse") { onReuse(line.copyText) }
        }
    }
}

struct AgentWorkingLine: View {
    @Environment(\.frozenNow) private var frozenNow
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    let name: String
    let activity: Chat.ChiefActivity?
    @State private var startedAt = Date.now

    var body: some View {
        Group {
            if frozenNow != nil || reduceMotion {
                row(phase: 0, elapsed: nil)
            } else {
                TimelineView(.periodic(from: .now, by: 0.2)) { timeline in
                    let elapsed = max(timeline.date.timeIntervalSince(startedAt), 0)
                    let phase = Int((elapsed * 5).rounded(.down)) % 3
                    row(phase: phase, elapsed: elapsed)
                }
            }
        }
        .onAppear { startedAt = .now }
        .accessibilityElement(children: .combine)
    }

    private func row(phase: Int, elapsed: TimeInterval?) -> some View {
        HStack(spacing: 6) {
            Image(systemName: "sparkles")
                .font(.system(size: 13, weight: .medium))
                .foregroundStyle(Theme.text2.opacity(phase == 0 ? 1.0 : (phase == 1 ? 0.65 : 0.45)))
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
        .frame(minHeight: 28)
    }
}
