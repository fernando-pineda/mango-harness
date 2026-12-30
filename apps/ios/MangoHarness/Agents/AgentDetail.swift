import HarnessPresentation
import HarnessProtocol
import HarnessSync
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

struct BotChatBody: View {
    private static let bottomAnchorId = "__bot-chat-bottom__"

    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @Environment(\.frozenNow) private var frozenNow
    @Environment(\.locale) private var locale
    @Environment(\.scenePhase) private var scenePhase

    let agent: Agents.Agent
    let nextTask: Agents.ScheduledTask?
    var onOpenBotLearning: ((Learning.Store) -> Void)? = nil

    @State private var draft = ""
    @State private var replyingTo: String?
    @State private var stagedAttachments: [ChatModel.StagedAttachment] = []
    @State private var isPhotoPickerOpen = false
    @State private var isFileImporterOpen = false
    @State private var photoSelection: [PhotosPickerItem] = []
    @State private var isProviderPickerOpen = false
    @State private var isBotLearningOpen = false
    @State private var isPickerOpen = false
    @State private var pickerKind: ComposerPicker.Kind = .project
    @State private var pickerSearch = ""
    @State private var isSending = false
    @State private var scrollToBottomTrigger = 0
    @State private var recorder = Recorder()
    @State private var pendingAudio: (mime: String, dataB64: String, durationMs: Int)?
    @FocusState private var focus: ChatField?

    var body: some View {
        VStack(spacing: 0) {
            BotConversationPane(
                agent: agent,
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
            botComposerDock(agent)
        }
        .onChange(of: focus) { _, next in
            if next == nil { isPickerOpen = false }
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

    private var activeReplyMessage: Agents.Message? {
        guard let id = replyingTo else { return nil }
        return agent.messages.first { $0.id == id }
    }

    private func botComposerDock(_ agent: Agents.Agent) -> some View {
        let isWorking = agent.isActive
        let isBotLearning = client.workspace.learning.isBotLearning(
            agent.id, agents: client.workspace.agents.agents)
        let hasDraft =
            !draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            || !stagedAttachments.isEmpty
            || pendingAudio != nil

        return VStack(alignment: .leading, spacing: 6) {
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
            }

            if isBotLearning || isBotLearningOpen || isWorking {
                HStack(spacing: 6) {
                    if isBotLearning || isBotLearningOpen {
                        BotLearningLine(
                            bot: agent,
                            isLearning: isBotLearning,
                            isOpen: isBotLearningOpen
                        ) {
                            isBotLearningOpen.toggle()
                            if isBotLearningOpen { isPickerOpen = false }
                        }
                    }
                    if isWorking {
                        AgentWorkingLine(name: agent.name, activity: agent.activity)
                    }
                    Spacer(minLength: 4)
                }
                .padding(.horizontal, 4)
            }

            if let replyTarget = activeReplyMessage {
                agentReplyStrip(for: replyTarget, agent: agent)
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
                        sendRecording(to: agent)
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
                            size: 34, disabled: isSending || client.isReadOnly
                        ) {
                            retryPendingAudio(to: agent)
                        }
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
                            Divider()
                            Button {
                                isProviderPickerOpen = true
                            } label: {
                                Label("Effort", systemImage: "slider.horizontal.3")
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
                            let prompt: LocalizedStringKey = "Ask \(agent.name)"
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

                            HStack(spacing: 4) {
                                if isWorking {
                                    BoardComposerStopButton(size: 32) {
                                        app.perform(.agents(.stop(agent: agent.id)))
                                    }
                                }
                                if hasDraft {
                                    BoardComposerSendButton(
                                        size: 32, disabled: isSending || client.isReadOnly
                                    ) {
                                        send(to: agent)
                                    }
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
                } else if isBotLearningOpen {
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
                }
            }
            .alignmentGuide(.top, computeValue: DockLayout.aboveTop)
        }
        .padding(.horizontal, 14)
        .padding(.top, 4)
        .padding(.bottom, 10)
        .onKeyPress(.escape) {
            guard activeReplyMessage != nil else { return .ignored }
            replyingTo = nil
            return .handled
        }
        .animation(.easeOut(duration: 0.16), value: isPickerOpen)
        .animation(.easeOut(duration: 0.16), value: isBotLearningOpen)
        .animation(.easeOut(duration: 0.16), value: activeReplyMessage?.id)
    }

    private func agentReplyStrip(
        for message: Agents.Message, agent: Agents.Agent
    ) -> some View {
        let isSelf = message.sender == .owner
        let senderName: String =
            switch message.sender {
            case .owner: ""
            case .chief: client.workspace.settings.chief.displayName
            case .agent: agent.name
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
            case .agent:
                ChiefAvatar(avatar: agent.botAvatar, size: 16)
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
        let sentReplyTo = activeReplyMessage?.id
        isSending = true
        Task {
            if await app.attempt(
                .agents(
                    .sendMessage(
                        agent: agent.id, text: text, attachments: ready, replyTo: sentReplyTo)))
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
        let sentReplyTo = activeReplyMessage?.id
        isSending = true
        Task {
            if await app.attempt(
                .agents(
                    .requestChangesAudio(
                        agent: agent.id, gate: nil, mime: pending.mime, dataB64: pending.dataB64,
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

func chatReplySnippet(
    text: String,
    error: String?,
    attachments: [Chat.Attachment],
    stripMarkdown: Bool
) -> String {
    let raw: String
    if !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
        raw = stripMarkdown ? Markdown.plain(text) : text
    } else if let error, !error.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
        raw = error
    } else {
        raw = attachments.map(\.name).joined(separator: ", ")
    }
    return raw
        .split(whereSeparator: { $0.isWhitespace || $0.isNewline })
        .joined(separator: " ")
}

struct OwnerReplyAvatar: View {
    var body: some View {
        Image(systemName: "person.fill")
            .font(.system(size: 9, weight: .semibold))
            .foregroundStyle(Board.foregroundIconSecondary)
            .frame(width: 16, height: 16)
            .background(Board.backgroundTertiaryDefault, in: .circle)
    }
}

struct ChatReplyQuote: View {
    let isSelf: Bool
    let senderName: String
    let snippet: String
    var alignment: HorizontalAlignment = .leading

    var body: some View {
        HStack(spacing: 5) {
            Icon("reply", 12)
            if isSelf {
                Text("You")
                    .type(12.5, .medium)
                    .lineLimit(1)
            } else if !senderName.isEmpty {
                Text(verbatim: senderName)
                    .type(12.5, .medium)
                    .lineLimit(1)
            }
            if !snippet.isEmpty {
                Text(verbatim: snippet)
                    .type(12.5)
                    .lineLimit(1)
                    .truncationMode(.tail)
            }
        }
        .foregroundStyle(Theme.muted)
        .frame(maxWidth: 280, alignment: alignment == .trailing ? .trailing : .leading)
        .accessibilityElement(children: .combine)
    }
}

struct ChatReplyComposerStrip<Avatar: View>: View {
    let isSelf: Bool
    let senderName: String
    let snippet: String
    let onCancel: () -> Void
    @ViewBuilder let avatar: Avatar

    var body: some View {
        HStack(spacing: 8) {
            RoundedRectangle(cornerRadius: 1)
                .fill(Board.borderButtonHover)
                .frame(width: 2, height: 28)
                .accessibilityHidden(true)
            avatar
                .frame(width: 16, height: 16)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 1) {
                if isSelf {
                    Text("Replying to yourself")
                        .boardFont(.caption1Medium)
                        .foregroundStyle(Board.textPrimary)
                        .lineLimit(1)
                } else {
                    Text("Replying to \(senderName)")
                        .boardFont(.caption1Medium)
                        .foregroundStyle(Board.textPrimary)
                        .lineLimit(1)
                }
                if !snippet.isEmpty {
                    Text(verbatim: snippet)
                        .boardFont(.caption1Regular)
                        .foregroundStyle(Board.textSecondary)
                        .lineLimit(1)
                        .truncationMode(.tail)
                }
            }
            Spacer(minLength: 0)
            BoardCloseButton(size: .xs, label: "Cancel reply", action: onCancel)
        }
        .padding(.vertical, 2)
    }
}

private struct BotMessageRow: View {
    @Environment(SyncClient.self) private var client
    let message: Agents.Message
    let agent: Agents.Agent
    let quotedMessage: Agents.Message?
    let isArriving: Bool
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
            case .chief, .agent:
                VStack(alignment: .leading, spacing: 6) {
                    if let quoted = quotedMessage {
                        replyQuote(for: quoted, alignment: .leading)
                    }
                    if !message.attachments.isEmpty {
                        ChatAttachmentsView(
                            attachments: message.attachments, alignment: .leading)
                    }
                    if !message.text.isEmpty {
                        BotReplyBubble {
                            MarkdownText(source: message.text, isArriving: isArriving)
                        }
                    }
                    if let error = message.error { Failure(text: error) }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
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

    private func replyQuote(
        for quoted: Agents.Message, alignment: HorizontalAlignment
    ) -> some View {
        let isSelf = quoted.sender == .owner
        let senderName: String =
            switch quoted.sender {
            case .owner: ""
            case .chief: client.workspace.settings.chief.displayName
            case .agent: agent.name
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

private struct BotConversationPane: View, Equatable {
    private static let bottomAnchorId = "__bot-chat-bottom__"

    private struct ScrollSnapshot: Equatable {
        let isNearBottom: Bool
        let containerHeight: CGFloat
        let contentHeight: Int
    }

    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @Environment(\.locale) private var locale
    @Environment(\.scenePhase) private var scenePhase

    let agent: Agents.Agent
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
        lhs.agent == rhs.agent && lhs.scrollToBottomTrigger == rhs.scrollToBottomTrigger
    }

    var body: some View {
        let messages = agent.messages
        let messagesByID = Dictionary(
            messages.map { ($0.id, $0) },
            uniquingKeysWith: { _, latest in latest })
        let lastMessage = messages.last
        let lastItemId = lastMessage?.id
        let lastAgentId = messages.last(where: { $0.sender == .agent })?.id
        let lastTextCount = lastMessage?.text.count ?? 0

        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    if agent.hasMoreMessages {
                        LoadOlderMessagesButton(isLoading: isLoadingOlder) {
                            guard !isLoadingOlder else { return }
                            let anchorID = messages.first?.id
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
                    ForEach(Array(messages.enumerated()), id: \.element.id) { index, message in
                        let previousAt = index > 0 ? messages[index - 1].at : nil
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
                                        message.at, now: now, calendar: .current, locale: locale
                                    )
                                    .type(12.5)
                                    .foregroundStyle(Theme.muted)
                                }
                                .frame(maxWidth: .infinity)
                                .padding(.top, index == 0 ? 2 : 6)
                                .padding(.bottom, 2)
                            }
                            if let notice = message.scheduledRun {
                                ScheduledRunNoticePill(notice: notice, isGroup: false)
                            } else if let notice = message.agentCompletion {
                                AgentCompletionNoticePill(notice: notice)
                            } else {
                                BotMessageRow(
                                    message: message,
                                    agent: agent,
                                    quotedMessage: message.replyTo.flatMap { messagesByID[$0] },
                                    isArriving: agent.isActive && message.id == lastAgentId,
                                    onReply: { onReply(message.id) },
                                    onCopy: { text in
                                        UIPasteboard.general.string = text
                                        app.notify("Copied")
                                    },
                                    onReuse: onReuse)
                            }
                        }
                        .padding(.bottom, index + 1 == messages.count ? 0 : 14)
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
                    scrollToBottom(proxy: proxy, lastItemId: lastItemId)
                }
            }
            .onAppear {
                if isPinnedToBottom && !isUserScrolling {
                    scrollToBottom(proxy: proxy, lastItemId: lastItemId)
                }
            }
            .onDisappear {
                scrollTask?.cancel()
                scrollTask = nil
                deltaScrollTask?.cancel()
                deltaScrollTask = nil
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
            .onChange(of: messages.count) { oldCount, newCount in
                guard newCount > oldCount, !isLoadingOlder else { return }
                if isPinnedToBottom {
                    scrollToBottom(proxy: proxy, lastItemId: lastItemId)
                }
            }
            .onChange(of: lastMessage?.id) { _, _ in
                if isPinnedToBottom || lastMessage?.sender == .owner {
                    isPinnedToBottom = true
                    scrollToBottom(proxy: proxy, lastItemId: lastItemId)
                }
            }
            .onChange(of: lastTextCount) { _, _ in
                guard isPinnedToBottom && !isUserScrolling, deltaScrollTask == nil else { return }
                deltaScrollTask = Task { @MainActor in
                    defer { deltaScrollTask = nil }
                    try? await Task.sleep(for: .milliseconds(80))
                    guard !Task.isCancelled, isPinnedToBottom, !isUserScrolling else { return }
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
}
