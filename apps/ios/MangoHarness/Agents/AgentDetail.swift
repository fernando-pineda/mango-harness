import HarnessPresentation
import HarnessProtocol
import HarnessSync
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

struct AgentDetail: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @Environment(\.frozenNow) private var frozenNow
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
                    showActivity: !agent.isBot,
                    showPills: !agent.isBot,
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
                    isAnimated: isWorking && frozenNow == nil)
                Text(agent.name).type(17, .bold).foregroundStyle(Theme.text)
                    .lineLimit(1)
                    .truncationMode(.tail)
                    .accessibilityAddTraits(.isHeader)
                FolderChip(folder: agent.folder)
                    .layoutPriority(1)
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
    let showActivity: Bool
    let showPills: Bool
    let nextTask: Agents.ScheduledTask?
    var onOpenBotLearning: ((Learning.Store) -> Void)? = nil

    private struct ActivityFetchKey: Equatable {
        let id: String
        let rev: Int
        let online: Bool
    }

    @State private var draft = ""
    @State private var activity: AgentActivityResponse?
    @State private var expandedTools: Set<String> = []
    @State private var expandedThinking: Set<String> = []
    @State private var stagedAttachments: [ChatModel.StagedAttachment] = []
    @State private var isPhotoPickerOpen = false
    @State private var isFileImporterOpen = false
    @State private var photoSelection: [PhotosPickerItem] = []
    @State private var isProviderPickerOpen = false
    @State private var isProgressOpen = false
    @State private var isSubagentsOpen = false
    @State private var isBotLearningOpen = false
    @State private var isLoadingOlder = false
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
        .task(
            id: ActivityFetchKey(
                id: agent.id, rev: agent.activityRev, online: client.link == .online)
        ) {
            guard showActivity, !agent.isBot, client.link == .online else { return }
            if let loaded = try? await client.fetchAgentActivity(agentID: agent.id) {
                activity = loaded
            }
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
        let lines = buildLines(for: agent)
        let timeline = buildTimeline(lines: lines, activity: showActivity && !agent.isBot ? activity : nil)
        let lastLine = lines.last
        let lastItemId = timeline.last?.id
        let lastAgentId = lines.last(where: { $0.sender == .agent })?.id
        let lastLineTextCount = lastLine?.text.count ?? 0

        return ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    if agent.hasMoreMessages {
                        LoadOlderMessagesButton(isLoading: isLoadingOlder) {
                            guard !isLoadingOlder else { return }
                            let anchorID = agent.messages.first?.id ?? lines.first?.id
                            isPinnedToBottom = false
                            isLoadingOlder = true
                            Task {
                                defer { isLoadingOlder = false }
                                do {
                                    try await client.loadOlderAgentMessages(agentID: agent.id)
                                    if let anchorID {
                                        await Task.yield()
                                        var tx = Transaction()
                                        tx.disablesAnimations = true
                                        withTransaction(tx) {
                                            proxy.scrollTo(anchorID, anchor: .top)
                                        }
                                    }
                                } catch {
                                    app.notify("Could not load older messages.")
                                }
                            }
                        }
                        .padding(.bottom, 12)
                    }
                    ForEach(Array(timeline.enumerated()), id: \.element.id) { index, entry in
                        let nextIsMessage = index + 1 < timeline.count
                            && timeline[index + 1].isMessage
                        Group {
                            switch entry {
                            case .message(let line):
                                if let notice = line.scheduledRun {
                                    ScheduledRunNoticePill(notice: notice, isGroup: false)
                                } else if let notice = line.agentCompletion {
                                    AgentCompletionNoticePill(notice: notice)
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
                            case .thinking(let segment):
                                AgentThinkingRow(
                                    segment: segment,
                                    isAgentActive: agent.isActive,
                                    isExpanded: expandedThinking.contains(segment.id)
                                ) {
                                    withAnimation(.easeOut(duration: 0.18)) {
                                        if expandedThinking.contains(segment.id) {
                                            expandedThinking.remove(segment.id)
                                        } else {
                                            expandedThinking.insert(segment.id)
                                        }
                                    }
                                }
                            case .toolCall(let toolCall):
                                AgentToolCallRow(
                                    toolCall: toolCall,
                                    isExpanded: expandedTools.contains(toolCall.id)
                                ) {
                                    withAnimation(.easeOut(duration: 0.18)) {
                                        if expandedTools.contains(toolCall.id) {
                                            expandedTools.remove(toolCall.id)
                                        } else {
                                            expandedTools.insert(toolCall.id)
                                        }
                                    }
                                }
                            }
                        }
                        .padding(
                            .bottom,
                            index + 1 == timeline.count
                                ? 0
                                : (entry.isMessage ? 16 : (nextIsMessage ? 12 : 2))
                        )
                        .id(entry.id)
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
                if !isLoadingOlder && (snap.isNearBottom || isUserScrolling) {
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
            .onChange(of: lines.count) { oldCount, newCount in
                guard newCount > oldCount, !isLoadingOlder else { return }
                if isPinnedToBottom {
                    scrollToBottom(proxy: proxy, lastItemId: lastItemId)
                }
            }
            .onChange(of: lastLine?.id) { _, _ in
                if isPinnedToBottom || lastLine?.sender == .owner {
                    isPinnedToBottom = true
                    scrollToBottom(proxy: proxy, lastItemId: lastItemId)
                }
            }
            .onChange(of: lastLineTextCount) { _, _ in
                if isPinnedToBottom && !isUserScrolling {
                    proxy.scrollTo(Self.bottomAnchorId, anchor: .bottom)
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
        let allowPills = showPills && !agent.isBot
        let isBotLearning =
            agent.isBot
            && client.workspace.learning.isBotLearning(
                agent.id, agents: client.workspace.agents.agents)
        let progressModel = allowPills ? AgentProgressModel.build(for: agent) : nil
        let subagentsModel =
            allowPills ? SubagentsModel.build(for: agent.id, in: client.workspace.agents) : nil
        let providerId = Providers.canonicalId(agent.provider)
        let providerInfo = client.workspace.providers.providers.first {
            Providers.canonicalId($0.id) == providerId
        }
        let modelDisplay =
            agent.model.flatMap {
                $0.isEmpty ? nil : Providers.modelDisplay(for: $0, provider: providerInfo)
            }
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

            if isBotLearning || isBotLearningOpen || isWorking || progressModel != nil
                || subagentsModel != nil
            {
                HStack(spacing: 6) {
                    if agent.isBot && (isBotLearning || isBotLearningOpen) {
                        BotLearningLine(
                            bot: agent,
                            isLearning: isBotLearning,
                            isOpen: isBotLearningOpen
                        ) {
                            isBotLearningOpen.toggle()
                            if isBotLearningOpen {
                                isProgressOpen = false
                                isSubagentsOpen = false
                                isPickerOpen = false
                            }
                        }
                        .layoutPriority(0.5)
                    }
                    if isWorking {
                        AgentWorkingLine(name: agent.name, activity: agent.activity)
                    }
                    Spacer(minLength: 4)
                    if let subagentsModel {
                        SubagentsPill(model: subagentsModel, isOpen: isSubagentsOpen) {
                            isSubagentsOpen.toggle()
                            if isSubagentsOpen {
                                isProgressOpen = false
                                isBotLearningOpen = false
                                isPickerOpen = false
                            }
                        }
                        .fixedSize(horizontal: true, vertical: false)
                        .layoutPriority(1)
                    }
                    if let progressModel {
                        AgentProgressPill(model: progressModel, isOpen: isProgressOpen) {
                            isProgressOpen.toggle()
                            if isProgressOpen {
                                isSubagentsOpen = false
                                isBotLearningOpen = false
                                isPickerOpen = false
                            }
                        }
                        .fixedSize(horizontal: true, vertical: false)
                        .layoutPriority(1)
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
                                modelName: modelDisplay?.name ?? "",
                                subProvider: modelDisplay?.subProvider,
                                fullModelName: modelDisplay?.full,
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
                } else if isBotLearningOpen && agent.isBot {
                    BotLearningPanel(
                        bot: agent,
                        onOpenAll: onOpenBotLearning.map { open in
                            { store in
                                isBotLearningOpen = false
                                open(store)
                            }
                        },
                        onClose: { isBotLearningOpen = false }
                    )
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
        .animation(.easeOut(duration: 0.16), value: isBotLearningOpen)
        .animation(.easeOut(duration: 0.16), value: isProgressOpen)
        .animation(.easeOut(duration: 0.16), value: isSubagentsOpen)
    }

    private func buildTimeline(
        lines: [AgentChatLine], activity: AgentActivityResponse?
    ) -> [AgentTimelineItem] {
        guard let activity, !activity.thinking.isEmpty || !activity.toolCalls.isEmpty else {
            return lines.map { .message($0) }
        }
        struct Pending {
            let startedAt: Int
            let kindOrder: Int
            let index: Int
            let item: AgentTimelineItem
        }
        let lineIDs = Set(lines.map(\.id))
        var head: [Pending] = []
        var byMessage: [String: [Pending]] = [:]

        for (idx, seg) in activity.thinking.enumerated() {
            let entry = Pending(
                startedAt: seg.startedAt, kindOrder: 0, index: idx, item: .thinking(seg))
            if let after = seg.afterMessage, lineIDs.contains(after) {
                byMessage[after, default: []].append(entry)
            } else {
                head.append(entry)
            }
        }
        for (idx, tc) in activity.toolCalls.enumerated() {
            let entry = Pending(
                startedAt: tc.startedAt, kindOrder: 1, index: idx, item: .toolCall(tc))
            if let after = tc.afterMessage, lineIDs.contains(after) {
                byMessage[after, default: []].append(entry)
            } else {
                head.append(entry)
            }
        }

        let sortPending: (Pending, Pending) -> Bool = { a, b in
            if a.startedAt != b.startedAt { return a.startedAt < b.startedAt }
            if a.kindOrder != b.kindOrder { return a.kindOrder < b.kindOrder }
            return a.index < b.index
        }
        head.sort(by: sortPending)

        var out: [AgentTimelineItem] = []
        out.reserveCapacity(lines.count + activity.thinking.count + activity.toolCalls.count)
        let firstIsTask = lines.first?.id == "task-0"
        if firstIsTask, let first = lines.first {
            out.append(.message(first))
        }
        out.append(contentsOf: head.map(\.item))
        for (idx, line) in lines.enumerated() {
            if idx == 0 && firstIsTask { continue }
            out.append(.message(line))
            if var attached = byMessage[line.id] {
                attached.sort(by: sortPending)
                out.append(contentsOf: attached.map(\.item))
            }
        }
        return out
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
                        error: nil, scheduledRun: nil, agentCompletion: nil))
            }
        }
        for message in agent.messages {
            lines.append(
                AgentChatLine(
                    id: message.id, sender: message.sender, text: message.text,
                    attachments: message.attachments, error: message.error,
                    scheduledRun: message.scheduledRun, agentCompletion: message.agentCompletion))
        }
        if showTaskFallback {
            let hasAgentMessage = agent.messages.contains { $0.sender == .agent }
            if !agent.answer.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
                !hasAgentMessage
            {
                lines.append(
                    AgentChatLine(
                        id: "task-1", sender: .agent, text: agent.answer, attachments: [],
                        error: nil, scheduledRun: nil, agentCompletion: nil))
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
                            scheduledRun: nil,
                            agentCompletion: nil))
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
            isBotLearningOpen = false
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
    case thinking(AgentThinkingSegment)
    case toolCall(AgentToolCall)

    var isMessage: Bool {
        if case .message = self { true } else { false }
    }

    var id: String {
        switch self {
        case .message(let line): line.id
        case .thinking(let seg): "thinking-\(seg.id)"
        case .toolCall(let tc): "tool-\(tc.id)"
        }
    }
}

private struct AgentChatLine: Identifiable {
    let id: String
    let sender: Agents.MessageSender
    let text: String
    let attachments: [Chat.Attachment]
    let error: String?
    let scheduledRun: Agents.ScheduledRunNotice?
    let agentCompletion: Agents.AgentCompletionNotice?

    var copyText: String {
        if !text.isEmpty { return text }
        if let error, !error.isEmpty { return error }
        return attachments.map(\.name).joined(separator: ", ")
    }
}

private struct AgentMessageRow: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.frozenNow) private var frozenNow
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
                            ChiefAvatar(
                                avatar: agent.botAvatar, size: 20,
                                isAnimated: isArriving && frozenNow == nil)
                            Text(agent.name)
                                .type(13.5, .semibold)
                                .foregroundStyle(Theme.text2)
                        } else {
                            DeployedAvatar(
                                agent: agent, profiles: client.workspace.settings.agents, size: 20,
                                isAnimated: isArriving && frozenNow == nil)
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
