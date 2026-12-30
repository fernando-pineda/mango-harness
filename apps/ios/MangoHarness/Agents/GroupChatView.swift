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
    @Environment(\.locale) private var locale
    @Environment(\.scenePhase) private var scenePhase

    let group: Agents.Group

    @State private var draft = ""
    @State private var replyingTo: String?
    @State private var stagedAttachments: [ChatModel.StagedAttachment] = []
    @State private var isPhotoPickerOpen = false
    @State private var isFileImporterOpen = false
    @State private var photoSelection: [PhotosPickerItem] = []
    @State private var isPickerOpen = false
    @State private var pickerKind: ComposerPicker.Kind = .mention
    @State private var pickerSearch = ""
    @State private var isSending = false
    @State private var scrollToBottomTrigger = 0
    @State private var recorder = Recorder()
    @State private var pendingAudio: (mime: String, dataB64: String, durationMs: Int)?
    @FocusState private var focus: ChatField?

    private var activeReplyMessage: Agents.GroupMessage? {
        guard let id = replyingTo else { return nil }
        return group.messages.first { $0.id == id }
    }

    var body: some View {
        let state = client.workspace.agents
        let members = groupMembers(in: state)
        let activeProvider = groupProviderId(group)
        let workingMembers = members.filter(\.isActive)

        VStack(spacing: 0) {
            GroupConversationPane(
                group: group,
                workingMemberCount: workingMembers.count,
                scrollToBottomTrigger: scrollToBottomTrigger,
                onReply: { messageId in
                    replyingTo = messageId
                    focus = .message
                },
                onReuse: { text in
                    appendDraft(text)
                    focus = .message
                }
            )
            .equatable()

            VStack(alignment: .leading, spacing: 6) {
                ForEach(workingMembers) { member in
                    HStack(spacing: 6) {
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
                        Spacer(minLength: 4)
                    }
                    .padding(.horizontal, 4)
                }
                composer
            }
            .overlay(alignment: .top) {
                if isPickerOpen {
                    ComposerPickerOverlay(
                        kind: pickerKind,
                        draft: draft,
                        providerId: activeProvider,
                        botGroupMembers: members,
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
                    .alignmentGuide(.top, computeValue: DockLayout.aboveTop)
                }
            }
            .padding(.horizontal, 14)
            .padding(.top, 4)
            .padding(.bottom, 10)
            .onChange(of: focus) { _, next in
                if next == nil { isPickerOpen = false }
            }
            .animation(.easeOut(duration: 0.16), value: isPickerOpen)
        }
        .onDisappear {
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
        let bots = state.groupMemberBots(group)
        let chiefs = bots.filter { group.matchesChief($0) }
        let others = bots.filter { !group.matchesChief($0) }
        return chiefs + others
    }

    private func groupProviderId(_ group: Agents.Group) -> String {
        let state = client.workspace.agents
        if let firstBot = groupMembers(in: state).first, !firstBot.provider.isEmpty {
            return firstBot.provider
        }
        return client.workspace.settings.chief.provider
    }

    @ViewBuilder
    private var composer: some View {
        let hasDraft =
            !draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            || !stagedAttachments.isEmpty
            || pendingAudio != nil

        VStack(alignment: .leading, spacing: 8) {
            if let replyTarget = activeReplyMessage {
                groupReplyStrip(for: replyTarget)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 6)
                    .background(
                        Board.backgroundSecondaryDefault,
                        in: RoundedRectangle(cornerRadius: 14, style: .continuous)
                    )
                    .overlay {
                        RoundedRectangle(cornerRadius: 14, style: .continuous)
                            .strokeBorder(Board.borderButtonDefault, lineWidth: 1)
                    }
            }

        if recorder.isRecording {
            BoardComposerCard(isActive: true) {
                RecordingBar(recorder: recorder) {
                    sendRecording()
                }
            }
            .disabled(client.isReadOnly)
        } else if let pending = pendingAudio {
            BoardComposerCard(isActive: false) {
                HStack {
                    VoiceLength(seconds: pending.durationMs / 1000)
                    Spacer(minLength: 0)
                    if !isSending {
                        IconButton(icon: "close", label: "Discard recording", size: 14) {
                            pendingAudio = nil
                        }
                    }
                    BoardComposerSendButton(
                        size: 34, disabled: isSending || client.isReadOnly,
                        action: retryPendingAudio)
                }
                .frame(minHeight: 34)
            }
            .disabled(client.isReadOnly)
        } else {
            VStack(alignment: .leading, spacing: 8) {
                if !stagedAttachments.isEmpty {
                    StagedAttachmentStrip(items: stagedAttachments) { rid in
                        stagedAttachments.removeAll { $0.id == rid }
                    }
                    .padding(.leading, 50)
                }

                HStack(alignment: .bottom, spacing: 10) {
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
                        Image(systemName: "plus")
                            .font(.system(size: 18, weight: .medium))
                            .foregroundStyle(Theme.text)
                            .frame(width: 42, height: 42)
                            .background(Board.backgroundPrimaryDefault, in: .circle)
                            .overlay {
                                Circle().strokeBorder(Board.borderButtonDefault, lineWidth: 1)
                            }
                            .boardShadow(.xs)
                            .contentShape(.circle)
                    }
                    .accessibilityLabel("Attach files")

                    HStack(alignment: .bottom, spacing: 6) {
                        let prompt: LocalizedStringKey = "Ask \(group.name)"
                        TextField(
                            prompt, text: $draft,
                            prompt: Text(prompt).foregroundStyle(Board.textTertiary),
                            axis: .vertical
                        )
                        .type(16)
                        .foregroundStyle(Board.textPrimary)
                        .lineLimit(1...6)
                        .focused($focus, equals: .message)
                        .padding(.vertical, 9)
                        .padding(.leading, 14)
                        .onChange(of: draft) { old, new in draftChanged(from: old, to: new) }

                        Group {
                            if hasDraft {
                                BoardComposerSendButton(
                                    size: 32, disabled: isSending || client.isReadOnly,
                                    action: send)
                            } else {
                                MicButton(recorder: recorder, size: 32, filled: true) {
                                    focus = nil
                                    isPickerOpen = false
                                }
                            }
                        }
                        .padding(.trailing, 5)
                        .padding(.bottom, 5)
                    }
                    .frame(minHeight: 42)
                    .background(
                        Board.backgroundSecondaryDefault,
                        in: RoundedRectangle(cornerRadius: 21, style: .continuous)
                    )
                    .overlay {
                        RoundedRectangle(cornerRadius: 21, style: .continuous)
                            .strokeBorder(
                                focus == .message
                                    ? Board.borderButtonHover : Board.borderButtonDefault,
                                lineWidth: 1
                            )
                    }
                }
            }
            .disabled(client.isReadOnly)
        }
        }
        .onKeyPress(.escape) {
            guard activeReplyMessage != nil else { return .ignored }
            replyingTo = nil
            return .handled
        }
        .animation(.easeOut(duration: 0.16), value: activeReplyMessage?.id)
    }

    private func groupReplyStrip(for message: Agents.GroupMessage) -> some View {
        let isSelf: Bool
        let senderName: String
        switch message.sender {
        case .owner:
            isSelf = true
            senderName = ""
        case .chief:
            isSelf = false
            senderName = client.workspace.settings.chief.displayName
        case .agent(_, let name, _, _):
            isSelf = false
            senderName = name
        }
        let snippet = chatReplySnippet(
            text: message.text,
            error: message.error,
            attachments: message.attachments,
            stripMarkdown: !isSelf)
        return ChatReplyComposerStrip(
            isSelf: isSelf,
            senderName: senderName,
            snippet: snippet,
            onCancel: { replyingTo = nil }
        ) {
            switch message.sender {
            case .owner:
                OwnerReplyAvatar()
            case .chief:
                ChiefAvatar(avatar: client.workspace.settings.chief.avatar, size: 16)
            case .agent(let id, _, _, let avatar):
                GroupAgentAvatarView(id: id, avatar: avatar, size: 16)
            }
        }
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
        let sentReplyTo = activeReplyMessage?.id
        isSending = true
        Task {
            if await app.attempt(
                .agents(
                    .sendGroupMessage(
                        group: group.id, text: text, attachments: ready, replyTo: sentReplyTo)))
            {
                if draft == sentDraft {
                    draft = ""
                    isPickerOpen = false
                }
                if replyingTo == sentReplyTo || activeReplyMessage == nil {
                    replyingTo = nil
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
        let sentReplyTo = activeReplyMessage?.id
        isSending = true
        Task {
            if await app.attempt(
                .agents(
                    .sendGroupAudio(
                        group: group.id, mime: pending.mime, dataB64: pending.dataB64,
                        replyTo: sentReplyTo)))
            {
                pendingAudio = nil
                if replyingTo == sentReplyTo || activeReplyMessage == nil {
                    replyingTo = nil
                }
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

private struct GroupAgentAvatarView: View {
    @Environment(SyncClient.self) private var client
    let id: String
    let avatar: Agents.Avatar
    let size: CGFloat

    var body: some View {
        let profiles = client.workspace.settings.agents
        let live = client.workspace.agents.agents.first(where: { $0.id == id })
        if let live, live.isBot {
            ChiefAvatar(avatar: live.botAvatar, size: size)
        } else if let live {
            DeployedAvatar(agent: live, profiles: profiles, size: size)
        } else if let fold = avatar.foldAvatar {
            ChiefAvatar(avatar: fold, size: size)
        } else {
            ChiefAvatar(
                avatar: Settings.Avatar(
                    expression: "neutral", shape: avatar.shape, color: avatar.color),
                size: size)
        }
    }
}

private struct GroupMessageRow: View {
    @Environment(SyncClient.self) private var client
    let message: Agents.GroupMessage
    let group: Agents.Group
    let quotedMessage: Agents.GroupMessage?
    let onReply: () -> Void
    let onCopy: (String) -> Void
    let onReuse: (String) -> Void

    private var copyAsQuote: String {
        copyText.split(
            separator: "\n", omittingEmptySubsequences: false
        ).map { "> \($0)" }.joined(separator: "\n")
    }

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
                    if let quoted = quotedMessage {
                        replyQuote(for: quoted, alignment: .trailing)
                    }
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
                    isSupervisor: false,
                    avatar: AnyView(
                        ChiefAvatar(avatar: client.workspace.settings.chief.avatar, size: 22)),
                    text: message.text)
            case .agent(let id, let name, _, let avatar):
                let profiles = client.workspace.settings.agents
                let live = client.workspace.agents.agents.first(where: { $0.id == id })
                let isSupervisor =
                    group.chief.map {
                        $0 == id
                            || $0.compare(name, options: .caseInsensitive) == .orderedSame
                    } ?? false
                let avatarView: AnyView =
                    if let live, live.isBot {
                        AnyView(ChiefAvatar(avatar: live.botAvatar, size: 22))
                    } else if let live {
                        AnyView(DeployedAvatar(agent: live, profiles: profiles, size: 22))
                    } else if let fold = avatar.foldAvatar {
                        AnyView(ChiefAvatar(avatar: fold, size: 22))
                    } else {
                        AnyView(
                            ChiefAvatar(
                                avatar: Settings.Avatar(
                                    expression: "neutral", shape: avatar.shape, color: avatar.color),
                                size: 22))
                    }
                senderRow(
                    name: name,
                    isSupervisor: isSupervisor,
                    avatar: avatarView,
                    text: message.text)
            }
        }
        .contentShape(.rect)
        .contextMenu {
            Button("Reply", action: onReply)
            Button("Copy") { onCopy(copyText) }
            Button("Copy as quote") { onCopy(copyAsQuote) }
            Button("Reuse") { onReuse(copyText) }
        }
        .accessibilityElement(children: .contain)
        .accessibilityActions {
            Button("Reply", action: onReply)
            Button("Copy") { onCopy(copyText) }
            Button("Copy as quote") { onCopy(copyAsQuote) }
            Button("Reuse") { onReuse(copyText) }
        }
    }

    private func senderRow(
        name: String, isSupervisor: Bool, avatar: AnyView, text: String
    ) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            if let quoted = quotedMessage {
                replyQuote(for: quoted, alignment: .leading)
            }
            HStack(spacing: 7) {
                avatar
                Text(verbatim: name).type(13.5, .semibold).foregroundStyle(Theme.text2)
                if isSupervisor {
                    Text("Supervises")
                        .type(10.5, .medium)
                        .foregroundStyle(Theme.blue)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(Theme.chip, in: .rect(cornerRadius: 5))
                }
            }
            if !message.attachments.isEmpty {
                ChatAttachmentsView(attachments: message.attachments, alignment: .leading)
            }
            if !text.isEmpty {
                BotReplyBubble {
                    MarkdownText(source: text, isArriving: false)
                }
            }
            if let error = message.error { Failure(text: error) }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func replyQuote(
        for quoted: Agents.GroupMessage, alignment: HorizontalAlignment
    ) -> some View {
        let isSelf: Bool
        let senderName: String
        switch quoted.sender {
        case .owner:
            isSelf = true
            senderName = ""
        case .chief:
            isSelf = false
            senderName = client.workspace.settings.chief.displayName
        case .agent(_, let name, _, _):
            isSelf = false
            senderName = name
        }
        let snippet = chatReplySnippet(
            text: quoted.text,
            error: quoted.error,
            attachments: quoted.attachments,
            stripMarkdown: !isSelf)
        return ChatReplyQuote(
            isSelf: isSelf,
            senderName: senderName,
            snippet: snippet,
            alignment: alignment)
    }
}

private struct GroupConversationPane: View, Equatable {
    private static let bottomAnchorId = "__group-chat-bottom__"

    private struct ScrollSnapshot: Equatable {
        let isNearBottom: Bool
        let containerHeight: CGFloat
        let contentHeight: Int
    }

    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @Environment(\.locale) private var locale
    @Environment(\.scenePhase) private var scenePhase

    let group: Agents.Group
    let workingMemberCount: Int
    let scrollToBottomTrigger: Int
    let onReply: (String) -> Void
    let onReuse: (String) -> Void

    @State private var isLoadingOlder = false
    @State private var isPinnedToBottom = true
    @State private var isUserScrolling = false
    @State private var lastNearBottom = true
    @State private var lastContainerHeight: CGFloat = 0
    @State private var lastContentHeight: CGFloat = 0
    @State private var scrollTask: Task<Void, Never>?
    @State private var deltaScrollTask: Task<Void, Never>?

    nonisolated static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.group == rhs.group
            && lhs.workingMemberCount == rhs.workingMemberCount
            && lhs.scrollToBottomTrigger == rhs.scrollToBottomTrigger
    }

    var body: some View {
        let messagesByID = Dictionary(
            group.messages.map { ($0.id, $0) },
            uniquingKeysWith: { _, latest in latest })
        let lastMessage = group.messages.last
        let lastMessageIsOwner: Bool =
            if case .owner = lastMessage?.sender { true } else { false }
        let lastMessageTextCount = lastMessage?.text.count ?? 0

        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 14) {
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
                    ForEach(Array(group.messages.enumerated()), id: \.element.id) {
                        index, message in
                        let previousAt = index > 0 ? group.messages[index - 1].at : nil
                        let showDayMarker =
                            message.at > 0
                            && (previousAt == nil
                                || !Calendar.current.isDate(
                                    Date(milliseconds: message.at),
                                    inSameDayAs: Date(milliseconds: previousAt ?? 0)))
                        VStack(spacing: 12) {
                            if showDayMarker {
                                Ticking(every: 60) { now in
                                    Moment.marker(
                                        message.at, now: now, calendar: .current,
                                        locale: locale
                                    )
                                    .type(12.5)
                                    .foregroundStyle(Theme.muted)
                                }
                                .frame(maxWidth: .infinity)
                                .padding(.top, index == 0 ? 2 : 6)
                                .padding(.bottom, 2)
                            }
                            if let notice = message.scheduledRun {
                                ScheduledRunNoticePill(notice: notice, isGroup: true)
                            } else {
                                GroupMessageRow(
                                    message: message,
                                    group: group,
                                    quotedMessage: message.replyTo.flatMap {
                                        messagesByID[$0]
                                    },
                                    onReply: { onReply(message.id) },
                                    onCopy: { text in
                                        UIPasteboard.general.string = text
                                        app.notify("Copied")
                                    },
                                    onReuse: onReuse)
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
                .padding(.top, 10)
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
                    deltaScrollTask?.cancel()
                    deltaScrollTask = nil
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
            .onDisappear {
                scrollTask?.cancel()
                scrollTask = nil
                deltaScrollTask?.cancel()
                deltaScrollTask = nil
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
                guard isPinnedToBottom && !isUserScrolling, deltaScrollTask == nil else { return }
                deltaScrollTask = Task { @MainActor in
                    defer { deltaScrollTask = nil }
                    try? await Task.sleep(for: .milliseconds(80))
                    guard !Task.isCancelled, isPinnedToBottom, !isUserScrolling else { return }
                    proxy.scrollTo(Self.bottomAnchorId, anchor: .bottom)
                }
            }
            .onChange(of: workingMemberCount) { _, _ in
                if isPinnedToBottom && !isUserScrolling {
                    scrollToBottom(proxy: proxy, lastItemId: lastMessage?.id)
                }
            }
        }
        .accessibilityLabel("Group conversation")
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
}
