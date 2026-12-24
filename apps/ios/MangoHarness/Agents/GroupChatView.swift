import HarnessPresentation
import HarnessProtocol
import HarnessSync
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

struct GroupChatView: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    let id: String
    @State private var draft = ""
    @State private var stagedAttachments: [ChatModel.StagedAttachment] = []
    @State private var isPhotoPickerOpen = false
    @State private var isFileImporterOpen = false
    @State private var photoSelection: [PhotosPickerItem] = []
    @State private var isPickerOpen = false
    @State private var pickerKind: ComposerPicker.Kind = .project
    @State private var pickerSearch = ""
    @State private var editor: GroupEditor?
    @FocusState private var focus: ChatField?

    var body: some View {
        let state = client.workspace.agents
        let profiles = client.workspace.settings.agents
        if let group = state.groups.first(where: { $0.id == id }) {
            let chief = GroupRoster.chiefName(for: group, state: state, profiles: profiles)
            let agents = GroupRoster.agents(in: group, of: state)
            let working = agents.filter(\.isActive)
            let activeProvider = groupProviderId(group)
            VStack(spacing: 0) {
                header(group, chief: chief)
                if group.chief == nil {
                    Text("Choose a Group Chief in Edit group so messages reach the team.")
                        .type(13.5)
                        .foregroundStyle(Theme.amber)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, 16)
                        .padding(.bottom, 6)
                }
                ScrollView {
                    if group.messages.isEmpty {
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
                            ForEach(group.messages) { message in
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
                        .padding(.horizontal, 16)
                        .padding(.top, 12)
                        .padding(.bottom, 18)
                    }
                }
                .defaultScrollAnchor(.bottom)
                .scrollIndicators(.hidden)
                .scrollDismissesKeyboard(.interactively)
                .accessibilityLabel("Group conversation")
                VStack(spacing: 4) {
                    ForEach(working) { agent in
                        AgentWorkingLine(name: agent.name, activity: agent.activity)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.leading, 6)
                    }
                    composer
                }
                .overlay(alignment: .top) {
                    if isPickerOpen {
                        ComposerPickerOverlay(
                            kind: pickerKind,
                            draft: draft,
                            providerId: activeProvider,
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
                        .alignmentGuide(.top) { $0[.bottom] + 4 }
                    }
                }
                .padding(.horizontal, 10)
                .padding(.bottom, 10)
                .onChange(of: focus) { _, next in
                    if next == nil { isPickerOpen = false }
                }
                .animation(.easeOut(duration: 0.16), value: isPickerOpen)
            }
            .background(Theme.canvas)
            .toolbarVisibility(.hidden, for: .navigationBar)
            .sheet(item: $editor) { editor in
                GroupModalSheet(draft: editor.draft)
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
        } else {
            VStack(spacing: 16) {
                Text("This group no longer exists.")
                    .type(15)
                    .foregroundStyle(Theme.text3)
                Button("Back to Deployed agents") { app.agentPath = [] }
                    .buttonStyle(OutlineButtonStyle())
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(Theme.canvas)
            .toolbarVisibility(.hidden, for: .navigationBar)
        }
    }

    private func groupProviderId(_ group: Agents.Group) -> String {
        let state = client.workspace.agents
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

    private func header(_ group: Agents.Group, chief: String?) -> some View {
        HStack(spacing: 8) {
            IconButton(icon: "back", label: "Back to Deployed agents", size: 19, width: 38) {
                app.agentPath = []
            }
            GroupStack(group: group, size: 26)
            VStack(alignment: .leading, spacing: 1) {
                HStack(spacing: 6) {
                    Text(group.name).type(17, .bold).foregroundStyle(Theme.text)
                        .lineLimit(1)
                        .accessibilityAddTraits(.isHeader)
                    Text(verbatim: "·").type(13.5).foregroundStyle(Theme.text2)
                    Text("\(group.members.count) agents")
                        .type(13.5)
                        .foregroundStyle(Theme.text2)
                        .lineLimit(1)
                }
                let chiefText =
                    if let chief {
                        Text("Group Chief · \(chief)")
                    } else {
                        Text("No Group Chief")
                    }
                chiefText
                    .type(13, .semibold)
                    .foregroundStyle(chief == nil ? Theme.muted : Theme.blue)
                    .lineLimit(1)
            }
            Spacer(minLength: 0)
            IconButton(icon: "edit", label: "Edit group", size: 18, width: 36) {
                editor = GroupEditor(draft: GroupDraft(group: group))
            }
            IconButton(icon: "close", label: "Close", size: 18, width: 34) {
                app.sheet = nil
            }
        }
        .padding(.top, 12)
        .padding(.leading, 4)
        .padding(.trailing, 8)
        .frame(minHeight: 62)
    }

    private var composer: some View {
        VStack(alignment: .leading, spacing: 8) {
            if !stagedAttachments.isEmpty {
                StagedAttachmentStrip(items: stagedAttachments) { rid in
                    stagedAttachments.removeAll { $0.id == rid }
                }
            }
            TextField(
                "Message the group", text: $draft,
                prompt: Text("Message the group").foregroundStyle(Theme.muted), axis: .vertical
            )
            .type(16)
            .foregroundStyle(Theme.text)
            .lineLimit(1...6)
            .focused($focus, equals: .message)
            .padding(.trailing, 8)
            .onChange(of: draft) { old, new in draftChanged(from: old, to: new) }

            HStack(spacing: 0) {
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
                Spacer(minLength: 0)
                Button(action: send) {
                    Icon("send", 18)
                        .foregroundStyle(.white)
                        .frame(width: 40, height: 40)
                        .background(Theme.blueButton, in: .circle)
                        .contentShape(.circle.inset(by: -4))
                }
                .buttonStyle(.plain)
                .disabled(client.isReadOnly)
                .accessibilityLabel("Send message")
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
        guard !text.isEmpty || !ready.isEmpty else { return }
        Task {
            if await app.attempt(
                .agents(.sendGroupMessage(group: id, text: text, attachments: ready)))
            {
                draft = ""
                stagedAttachments = []
                isPickerOpen = false
            }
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
                    avatar: AnyView(
                        ChiefAvatar(avatar: client.workspace.settings.chief.avatar, size: 22)),
                    text: message.text)
            case .agent(let id, let name, let folder, let avatar):
                let profiles = client.workspace.settings.agents
                let live = client.workspace.agents.agents.first(where: { $0.id == id })
                let avatarView: AnyView =
                    if let live {
                        AnyView(DeployedAvatar(agent: live, profiles: profiles, size: 22))
                    } else if let profile = profiles.first(where: {
                        $0.id == id
                            || $0.name.compare(name, options: .caseInsensitive) == .orderedSame
                    }) {
                        AnyView(ChiefAvatar(avatar: profile.avatar, size: 22))
                    } else {
                        AnyView(AgentAvatar(shape: avatar.shape, size: 22))
                    }
                senderRow(name: name, folder: folder, avatar: avatarView, text: message.text)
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
        name: String, folder: String?, avatar: AnyView, text: String
    ) -> some View {
        HStack(alignment: .top, spacing: 10) {
            avatar
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 8) {
                    Text(name).type(14, .semibold).foregroundStyle(Theme.text)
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
