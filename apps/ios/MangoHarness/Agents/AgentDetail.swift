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

    @State private var draft = ""
    @State private var stagedAttachments: [ChatModel.StagedAttachment] = []
    @State private var isPhotoPickerOpen = false
    @State private var isFileImporterOpen = false
    @State private var photoSelection: [PhotosPickerItem] = []
    @State private var isProviderPickerOpen = false
    @State private var isProgressOpen = false
    @State private var isPickerOpen = false
    @State private var pickerKind: ComposerPicker.Kind = .project
    @State private var pickerSearch = ""
    @State private var isConfirmingRemove = false
    @State private var isSending = false
    @FocusState private var focus: ChatField?

    var body: some View {
        let agent = client.workspace.agents.agents.first { $0.id == id }
        VStack(spacing: 0) {
            detailHead(agent)
            if let agent {
                agentConversation(agent)
                agentComposerDock(agent)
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
        .onChange(of: focus) { _, next in
            if next == nil { isPickerOpen = false }
        }
        .confirmationDialog(
            "Remove \(agent?.name ?? "")?", isPresented: $isConfirmingRemove,
            titleVisibility: .visible
        ) {
            if let agent {
                Button("Remove", role: .destructive) { dismissAgent(agent) }
            }
        } message: {
            let subagentCount =
                agent.map { client.workspace.agents.subagents(of: $0.id).count } ?? 0
            if subagentCount > 0 {
                Text("Removes the agent and its \(subagentCount) subagents from the panel.")
            } else {
                Text("Removes this agent from the panel.")
            }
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
            if let agent {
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
    }

    private func detailHead(_ agent: Agents.Agent?) -> some View {
        let isWorking = agent?.isActive ?? false
        let isFinished = agent.map { $0.status == .done || $0.status == .failed } ?? false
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
                Button {
                    app.browser = agent.id
                } label: {
                    HStack(spacing: 5) {
                        Image(systemName: "globe").font(.system(size: 12, weight: .medium))
                        Text("Using browser").type(12, .medium)
                    }
                    .foregroundStyle(Theme.browserInk)
                    .padding(.horizontal, 10)
                    .frame(height: 28)
                    .background(Theme.browserBg, in: Capsule())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Open the live browser of \(agent.name)")
            }
            if let agent, isFinished {
                Button {
                    dismissAgent(agent)
                } label: {
                    Text("Close")
                        .type(12.5, .medium)
                        .foregroundStyle(Theme.text2)
                        .padding(.horizontal, 10)
                        .frame(minHeight: 28)
                        .background(Theme.hover, in: .rect(cornerRadius: 8))
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Close \(agent.name)")
            }
            if let agent, agent.parent == nil {
                Menu {
                    if isWorking {
                        Button("Stop", role: .destructive) {
                            app.perform(.agents(.stop(agent: agent.id)))
                        }
                    } else {
                        Button("Remove", role: .destructive) {
                            isConfirmingRemove = true
                        }
                    }
                } label: {
                    Icon("more", 18)
                        .foregroundStyle(Theme.text3)
                        .frame(width: 34, height: 38)
                        .contentShape(.rect)
                }
                .accessibilityLabel("Options for \(agent.name)")
            }
            IconButton(icon: "close", label: "Close", size: 18, width: 34) { app.sheet = nil }
        }
        .padding(.top, 14)
        .padding(.leading, 4)
        .padding(.trailing, 8)
        .frame(minHeight: 62)
    }

    private func agentConversation(_ agent: Agents.Agent) -> some View {
        let lines = buildLines(for: agent)
        let lastAgentId = lines.last { $0.sender == .agent }?.id
        return ScrollView {
            LazyVStack(alignment: .leading, spacing: 18) {
                ForEach(lines) { line in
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
            }
            .padding(.horizontal, 16)
            .padding(.top, 12)
            .padding(.bottom, 18)
        }
        .defaultScrollAnchor(.bottom)
        .scrollIndicators(.hidden)
        .scrollDismissesKeyboard(.interactively)
        .accessibilityLabel("Conversation")
    }

    private func agentComposerDock(_ agent: Agents.Agent) -> some View {
        let isWorking = agent.isActive
        let progressModel = AgentProgressModel.build(for: agent)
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

        return VStack(alignment: .leading, spacing: 4) {
            if isWorking || progressModel != nil {
                HStack(spacing: 8) {
                    if isWorking {
                        AgentWorkingLine(name: agent.name, activity: agent.activity)
                    }
                    Spacer(minLength: 4)
                    if let progressModel {
                        AgentProgressPill(model: progressModel, isOpen: isProgressOpen) {
                            isProgressOpen.toggle()
                            if isProgressOpen { isPickerOpen = false }
                        }
                    }
                }
                .padding(.horizontal, 4)
            }

            VStack(alignment: .leading, spacing: 8) {
                if !stagedAttachments.isEmpty {
                    StagedAttachmentStrip(items: stagedAttachments) { rid in
                        stagedAttachments.removeAll { $0.id == rid }
                    }
                }
                let prompt: LocalizedStringKey = "Message \(agent.name)..."
                TextField(
                    prompt, text: $draft, prompt: Text(prompt).foregroundStyle(Theme.muted),
                    axis: .vertical
                )
                .type(16)
                .foregroundStyle(Theme.text)
                .lineLimit(1...7)
                .focused($focus, equals: .message)
                .disabled(isSending)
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
                            .foregroundStyle(Theme.text2)
                            .frame(width: 40, height: 40)
                            .contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Attach files")
                    .padding(.leading, -11)

                    ProviderTriggerButton(
                        providerId: providerId, modelName: modelLabel, effort: effort
                    ) {
                        isProviderPickerOpen = true
                    }

                    Spacer(minLength: 0)

                    if isWorking {
                        Button {
                            app.perform(.agents(.stop(agent: agent.id)))
                        } label: {
                            Image(systemName: "stop.fill")
                                .font(.system(size: 13, weight: .bold))
                                .foregroundStyle(Theme.canvas)
                                .frame(width: 40, height: 40)
                                .background(Theme.text, in: .circle)
                                .contentShape(.circle.inset(by: -4))
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Stop")
                    }
                    if !isWorking || hasDraft {
                        Button {
                            send(to: agent)
                        } label: {
                            Icon("send", 18)
                                .foregroundStyle(.white)
                                .frame(width: 40, height: 40)
                                .background(Theme.blueButton, in: .circle)
                                .contentShape(.circle.inset(by: -4))
                        }
                        .buttonStyle(.plain)
                        .disabled(isSending || client.isReadOnly)
                        .accessibilityLabel("Send message")
                    }
                }
                .frame(height: 40)
            }
            .padding(.top, 13)
            .padding(.leading, 16)
            .padding([.trailing, .bottom], 8)
            .background(Theme.composer, in: .rect(cornerRadius: 24))
            .overlay {
                RoundedRectangle(cornerRadius: 24)
                    .strokeBorder(focus == .message ? Theme.lineStrong : Theme.composerBorder)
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
                } else if isProgressOpen, let progressModel {
                    AgentProgressPopover(model: progressModel) { isProgressOpen = false }
                }
            }
            .alignmentGuide(.top) { $0[.bottom] + 4 }
        }
        .padding(.horizontal, 10)
        .padding(.bottom, 10)
        .animation(.easeOut(duration: 0.16), value: isPickerOpen)
        .animation(.easeOut(duration: 0.16), value: isProgressOpen)
    }

    private func buildLines(for agent: Agents.Agent) -> [AgentChatLine] {
        var lines: [AgentChatLine] = []
        let taskInMessages: Bool = {
            guard let first = agent.messages.first else { return false }
            let isLeader = first.sender == .chief || first.sender == .owner
            let nearStart = abs(first.at - agent.startedAt) <= 1000
            return isLeader && (nearStart || noteRepeats(agent.task, in: first.text))
        }()
        if !agent.task.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty, !taskInMessages {
            lines.append(
                AgentChatLine(
                    id: "task-0", sender: .chief, text: agent.task, attachments: [], error: nil))
        }
        for message in agent.messages {
            lines.append(
                AgentChatLine(
                    id: message.id, sender: message.sender, text: message.text,
                    attachments: message.attachments, error: message.error))
        }
        let hasAgentMessage = agent.messages.contains { $0.sender == .agent }
        if !agent.answer.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty, !hasAgentMessage {
            lines.append(
                AgentChatLine(
                    id: "task-1", sender: .agent, text: agent.answer, attachments: [], error: nil))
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
                        error: agent.status == .failed ? trimmed : nil))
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

    private func dismissAgent(_ agent: Agents.Agent) {
        Task {
            if await app.attempt(.agents(.dismiss(agent: agent.id))) {
                app.leave(agent: agent.id)
            }
        }
    }

    private func send(to agent: Agents.Agent) {
        if stagedAttachments.contains(where: {
            if case .uploading = $0.state { true } else { false }
        }) {
            app.notify("Wait for attachments to finish uploading.")
            return
        }
        let text = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        let ready = stagedAttachments.compactMap { item -> Chat.Attachment? in
            if case .ready(let attachment) = item.state { attachment } else { nil }
        }
        guard !text.isEmpty || !ready.isEmpty else {
            focus = .message
            return
        }
        isSending = true
        Task {
            if await app.attempt(
                .agents(.sendMessage(agent: agent.id, text: text, attachments: ready)))
            {
                draft = ""
                stagedAttachments = []
                isPickerOpen = false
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

private struct AgentChatLine: Identifiable {
    let id: String
    let sender: Agents.MessageSender
    let text: String
    let attachments: [Chat.Attachment]
    let error: String?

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
        .frame(minHeight: 28)
    }
}
