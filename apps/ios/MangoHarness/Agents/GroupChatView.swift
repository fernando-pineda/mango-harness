import HarnessPresentation
import HarnessProtocol
import HarnessSync
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

struct GroupChatBody: View {
    private static let bottomAnchorId = "__group-chat-bottom__"

    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @Environment(\.scenePhase) private var scenePhase

    let group: Agents.Group
    let showEmptyWelcome: Bool
    var showStatusPills: Bool = true

    @State private var draft = ""
    @State private var stagedAttachments: [ChatModel.StagedAttachment] = []
    @State private var isPhotoPickerOpen = false
    @State private var isFileImporterOpen = false
    @State private var photoSelection: [PhotosPickerItem] = []
    @State private var isPickerOpen = false
    @State private var pickerKind: ComposerPicker.Kind = .mention
    @State private var pickerSearch = ""
    @State private var openProgressAgentId: String?
    @State private var openSubagentsAgentId: String?
    private struct ScrollSnapshot: Equatable {
        let isNearBottom: Bool
        let containerHeight: CGFloat
        let contentHeight: Int
    }

    @State private var isSending = false
    @State private var isLoadingOlder = false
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
        let state = client.workspace.agents
        let members = groupMembers(in: state)
        let activeProvider = groupProviderId(group)
        let showPills = showStatusPills && !group.isBotGroup
        let statusMembers = members.compactMap {
            member -> (Agents.Agent, AgentProgressModel?, SubagentsModel?)? in
            let memberPills = showPills && !member.isBot
            let model = memberPills ? AgentProgressModel.build(for: member) : nil
            let subagents = memberPills ? SubagentsModel.build(for: member.id, in: state) : nil
            if member.isActive || model != nil || subagents != nil {
                return (member, model, subagents)
            }
            return nil
        }
        let openProgressModel: AgentProgressModel? = openProgressAgentId.flatMap { aid in
            statusMembers.first(where: { $0.0.id == aid })?.1
        }
        let openSubagentsModel: SubagentsModel? = openSubagentsAgentId.flatMap { aid in
            statusMembers.first(where: { $0.0.id == aid })?.2
        }

        let lastMessage = group.messages.last
        let lastMessageIsOwner: Bool =
            if case .owner = lastMessage?.sender { true } else { false }
        let lastMessageTextCount = lastMessage?.text.count ?? 0

        VStack(spacing: 0) {
            ScrollViewReader { proxy in
                ScrollView {
                    if group.messages.isEmpty, showEmptyWelcome {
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
                            if group.hasMoreMessages {
                                LoadOlderMessagesButton(isLoading: isLoadingOlder) {
                                    guard !isLoadingOlder else { return }
                                    let anchorID = group.messages.first?.id
                                    isPinnedToBottom = false
                                    isLoadingOlder = true
                                    Task {
                                        defer { isLoadingOlder = false }
                                        do {
                                            try await client.loadOlderGroupMessages(groupID: group.id)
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
                            }
                            ForEach(group.messages) { message in
                                Group {
                                    if let notice = message.scheduledRun {
                                        ScheduledRunNoticePill(notice: notice, isGroup: true)
                                    } else {
                                        GroupMessageRow(
                                            message: message,
                                            group: group,
                                            onCopy: { text in
                                                UIPasteboard.general.string = text
                                                app.notify("Copied")
                                            },
                                            onReuse: { text in
                                                appendDraft(text)
                                                focus = .message
                                            })
                                    }
                                }
                                .id(message.id)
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
                        scrollToBottom(proxy: proxy, lastItemId: lastMessage?.id)
                    }
                }
                .onAppear {
                    if isPinnedToBottom && !isUserScrolling {
                        scrollToBottom(proxy: proxy, lastItemId: lastMessage?.id)
                    }
                }
                .task(id: group.id) {
                    if isPinnedToBottom && !isUserScrolling {
                        scrollToBottom(proxy: proxy, lastItemId: lastMessage?.id)
                    }
                }
                .onChange(of: scenePhase) { _, phase in
                    if phase == .active && isPinnedToBottom && !isUserScrolling {
                        scrollToBottom(proxy: proxy, lastItemId: lastMessage?.id)
                    }
                }
                .onChange(of: scrollToBottomTrigger) { _, _ in
                    isPinnedToBottom = true
                    scrollToBottom(proxy: proxy, lastItemId: lastMessage?.id)
                }
                .onChange(of: group.messages.count) { oldCount, newCount in
                    guard newCount > oldCount, !isLoadingOlder else { return }
                    if isPinnedToBottom {
                        scrollToBottom(proxy: proxy, lastItemId: lastMessage?.id)
                    }
                }
                .onChange(of: lastMessage?.id) { _, _ in
                    if isPinnedToBottom || lastMessageIsOwner {
                        isPinnedToBottom = true
                        scrollToBottom(proxy: proxy, lastItemId: lastMessage?.id)
                    }
                }
                .onChange(of: lastMessageTextCount) { _, _ in
                    if isPinnedToBottom && !isUserScrolling {
                        proxy.scrollTo(Self.bottomAnchorId, anchor: .bottom)
                    }
                }
                .onChange(of: statusMembers.count) { _, _ in
                    if isPinnedToBottom && !isUserScrolling {
                        scrollToBottom(proxy: proxy, lastItemId: lastMessage?.id)
                    }
                }
            }
            .accessibilityLabel("Group conversation")

            VStack(alignment: .leading, spacing: 4) {
                ForEach(statusMembers, id: \.0.id) { member, progressModel, subagentsModel in
                    HStack(spacing: 6) {
                        if member.isActive {
                            AgentWorkingLine(name: member.name, activity: member.activity)
                            if group.matchesChief(member) {
                                Text("Supervisor")
                                    .type(10.5, .medium)
                                    .foregroundStyle(Board.accent500)
                                    .padding(.horizontal, 5)
                                    .padding(.vertical, 1.5)
                                    .background(Theme.hover, in: .rect(cornerRadius: 5))
                                    .fixedSize()
                            }
                        }
                        Spacer(minLength: 4)
                        if let subagentsModel {
                            SubagentsPill(
                                model: subagentsModel,
                                isOpen: openSubagentsAgentId == member.id
                            ) {
                                if openSubagentsAgentId == member.id {
                                    openSubagentsAgentId = nil
                                } else {
                                    openSubagentsAgentId = member.id
                                    openProgressAgentId = nil
                                    isPickerOpen = false
                                }
                            }
                        }
                        if let progressModel {
                            AgentProgressPill(
                                model: progressModel,
                                isOpen: openProgressAgentId == member.id
                            ) {
                                if openProgressAgentId == member.id {
                                    openProgressAgentId = nil
                                } else {
                                    openProgressAgentId = member.id
                                    openSubagentsAgentId = nil
                                    isPickerOpen = false
                                }
                            }
                        }
                    }
                    .padding(.horizontal, 4)
                }
                composer
            }
            .overlay(alignment: .top) {
                Group {
                    if isPickerOpen {
                        ComposerPickerOverlay(
                            kind: pickerKind,
                            draft: draft,
                            providerId: activeProvider,
                            botGroupMembers: group.isBotGroup ? members : nil,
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
                            }
                        )
                    } else if let openSubagentsModel {
                        SubagentsPopover(model: openSubagentsModel) {
                            openSubagentsAgentId = nil
                        }
                    } else if let openProgressModel {
                        AgentProgressPopover(model: openProgressModel) {
                            openProgressAgentId = nil
                        }
                    }
                }
                .alignmentGuide(.top, computeValue: DockLayout.aboveTop)
            }
            .padding(.horizontal, 10)
            .padding(.bottom, 10)
            .onChange(of: focus) { _, next in
                if next == nil { isPickerOpen = false }
            }
            .animation(.easeOut(duration: 0.16), value: isPickerOpen)
            .animation(.easeOut(duration: 0.16), value: openProgressAgentId != nil)
            .animation(.easeOut(duration: 0.16), value: openSubagentsAgentId != nil)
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
    }

    private func groupMembers(in state: Agents.State) -> [Agents.Agent] {
        if group.isBotGroup {
            let bots = state.groupMemberBots(group)
            let chiefs = bots.filter { group.matchesChief($0) }
            let others = bots.filter { !group.matchesChief($0) }
            return chiefs + others
        }
        return GroupRoster.agents(in: group, of: state)
    }

    private func groupProviderId(_ group: Agents.Group) -> String {
        let state = client.workspace.agents
        if group.isBotGroup, let firstBot = groupMembers(in: state).first, !firstBot.provider.isEmpty
        {
            return firstBot.provider
        }
        if let agent = state.groupChief(for: group), !agent.provider.isEmpty {
            return agent.provider
        }
        if let chief = group.chief,
            let profile = client.workspace.settings.agents.first(where: {
                $0.id == chief || $0.name.compare(chief, options: .caseInsensitive) == .orderedSame
            }), !profile.provider.isEmpty
        {
            return profile.provider
        }
        return client.workspace.settings.chief.provider
    }

    private var composer: some View {
        let prompt: LocalizedStringKey =
            group.isBotGroup
            ? "Message \(group.name)... Use @ to mention a bot"
            : "Message the group"
        return BoardComposerCard(isActive: focus == .message || recorder.isRecording) {
            if recorder.isRecording {
                RecordingBar(recorder: recorder) {
                    sendRecording()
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
                        size: 36, disabled: isSending || client.isReadOnly,
                        action: retryPendingAudio)
                }
                .frame(minHeight: 36)
            } else {
                if !stagedAttachments.isEmpty {
                    StagedAttachmentStrip(items: stagedAttachments) { rid in
                        stagedAttachments.removeAll { $0.id == rid }
                    }
                }
                TextField(
                    prompt, text: $draft,
                    prompt: Text(prompt).foregroundStyle(Board.textTertiary),
                    axis: .vertical
                )
                .type(16)
                .foregroundStyle(Board.textPrimary)
                .lineLimit(1...6)
                .focused($focus, equals: .message)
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

                    Spacer(minLength: 0)

                    MicButton(recorder: recorder) {
                        focus = nil
                        isPickerOpen = false
                    }
                    BoardComposerSendButton(
                        size: 36, disabled: isSending || client.isReadOnly, action: send)
                }
                .frame(height: 36)
            }
        }
        .disabled(client.isReadOnly)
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
            openProgressAgentId = nil
            openSubagentsAgentId = nil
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

    private func send() {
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
                .agents(.sendGroupMessage(group: group.id, text: text, attachments: ready)))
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

    private func sendRecording() {
        do {
            guard case .audio(let mime, let data, let durationMs) = try recorder.finish() else {
                return
            }
            let encoded = data.base64EncodedString()
            pendingAudio = (mime: mime, dataB64: encoded, durationMs: durationMs)
            retryPendingAudio()
        } catch {
            app.notify("Could not read the recording.")
        }
    }

    private func retryPendingAudio() {
        guard let pending = pendingAudio, !isSending else { return }
        isSending = true
        Task {
            if await app.attempt(
                .agents(
                    .sendGroupAudio(
                        group: group.id, mime: pending.mime, dataB64: pending.dataB64)))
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

private struct GroupMessageRow: View {
    @Environment(SyncClient.self) private var client
    let message: Agents.GroupMessage
    let group: Agents.Group
    let onCopy: (String) -> Void
    let onReuse: (String) -> Void

    private var copyText: String {
        if !message.text.isEmpty { return message.text }
        if let error = message.error, !error.isEmpty { return error }
        return message.attachments.map(\.name).joined(separator: ", ")
    }

    var body: some View {
        Group {
            switch message.sender {
            case .owner:
                VStack(alignment: .trailing, spacing: 6) {
                    if !message.attachments.isEmpty {
                        ChatAttachmentsView(
                            attachments: message.attachments, alignment: .trailing)
                    }
                    if !message.text.isEmpty || message.attachments.isEmpty {
                        Bubble(text: message.text)
                    }
                    if let error = message.error { Failure(text: error) }
                }
                .frame(maxWidth: .infinity, alignment: .trailing)
            case .chief:
                senderRow(
                    name: client.workspace.settings.chief.displayName,
                    folder: nil,
                    isSupervisor: false,
                    avatar: AnyView(
                        ChiefAvatar(avatar: client.workspace.settings.chief.avatar, size: 22)),
                    text: message.text)
            case .agent(let id, let name, let folder, let avatar):
                let profiles = client.workspace.settings.agents
                let live = client.workspace.agents.agents.first(where: { $0.id == id })
                let isSupervisor =
                    group.isBotGroup
                    && (group.chief.map {
                        $0 == id
                            || $0.compare(name, options: .caseInsensitive) == .orderedSame
                    } ?? false)
                let avatarView: AnyView =
                    if let live, live.isBot {
                        AnyView(ChiefAvatar(avatar: live.botAvatar, size: 22))
                    } else if let live {
                        AnyView(DeployedAvatar(agent: live, profiles: profiles, size: 22))
                    } else if let fold = avatar.foldAvatar {
                        AnyView(ChiefAvatar(avatar: fold, size: 22))
                    } else if group.isBotGroup {
                        AnyView(
                            ChiefAvatar(
                                avatar: Settings.Avatar(
                                    expression: "neutral", shape: avatar.shape, color: avatar.color),
                                size: 22))
                    } else if let profile = profiles.first(where: {
                        $0.id == id
                            || $0.name.compare(name, options: .caseInsensitive) == .orderedSame
                    }) {
                        AnyView(ChiefAvatar(avatar: profile.avatar, size: 22))
                    } else {
                        AnyView(AgentAvatar(shape: avatar.shape, size: 22))
                    }
                senderRow(
                    name: name,
                    folder: group.isBotGroup ? nil : folder,
                    isSupervisor: isSupervisor,
                    avatar: avatarView,
                    text: message.text)
            }
        }
        .contentShape(.rect)
        .contextMenu {
            Button("Copy") { onCopy(copyText) }
            Button("Copy as quote") {
                let quoted = copyText.split(
                    separator: "\n", omittingEmptySubsequences: false
                ).map { "> \($0)" }.joined(separator: "\n")
                onCopy(quoted)
            }
            Button("Reuse") { onReuse(copyText) }
        }
    }

    private func senderRow(
        name: String, folder: String?, isSupervisor: Bool, avatar: AnyView, text: String
    ) -> some View {
        HStack(alignment: .top, spacing: 10) {
            avatar
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 8) {
                    Text(name).type(14, .semibold).foregroundStyle(Theme.text)
                    if isSupervisor {
                        Text("Supervises")
                            .type(10.5, .medium)
                            .foregroundStyle(Theme.blue)
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background(Theme.chip, in: .rect(cornerRadius: 5))
                    }
                    if let folder, !folder.isEmpty {
                        FolderChip(folder: folder)
                    }
                }
                if !message.attachments.isEmpty {
                    ChatAttachmentsView(attachments: message.attachments, alignment: .leading)
                }
                if !text.isEmpty {
                    MarkdownText(source: text, isArriving: false)
                }
                if let error = message.error { Failure(text: error) }
            }
            Spacer(minLength: 0)
        }
        .accessibilityElement(children: .contain)
    }
}
