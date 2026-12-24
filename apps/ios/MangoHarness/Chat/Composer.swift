import HarnessPresentation
import HarnessProtocol
import HarnessSync
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

struct Composer: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @FocusState.Binding var focus: ChatField?
    @State private var isSending = false
    @State private var isPhotoPickerOpen = false
    @State private var isFileImporterOpen = false
    @State private var isProviderPickerOpen = false
    @State private var photoSelection: [PhotosPickerItem] = []

    var body: some View {
        let chat = app.chat
        VStack(alignment: .leading, spacing: 8) {
            if chat.recorder.isRecording {
                RecordingBar(recorder: chat.recorder, onSend: sendRecording)
            } else {
                if let editing = chat.editing {
                    EditingLine(editing: editing) { chat.stopEditing() }
                }
                if !chat.stagedAttachments.isEmpty {
                    StagedAttachmentStrip(items: chat.stagedAttachments) { id in
                        chat.removeStaged(id)
                    }
                }
                field
                toolbar
            }
        }
        .padding(.top, 13)
        .padding(.leading, 16)
        .padding([.trailing, .bottom], 8)
        .background(Theme.composer, in: .rect(cornerRadius: 24))
        .overlay {
            RoundedRectangle(cornerRadius: 24)
                .strokeBorder(isActive ? Theme.lineStrong : Theme.composerBorder)
        }
        .background {
            if isActive {
                RoundedRectangle(cornerRadius: 28).fill(Theme.focusRing).padding(-4)
            }
        }
        .disabled(client.isReadOnly)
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
            case .success(let urls):
                Task { await importFiles(urls) }
            case .failure:
                app.notify("Could not open the selected file.")
            }
        }
        .sheet(isPresented: $isProviderPickerOpen) {
            chiefProviderSheet
                .preferredColorScheme(client.colorScheme)
        }
    }

    private var chiefProviderSheet: some View {
        let chief = client.workspace.settings.chief
        let providerId = Providers.canonicalId(chief.provider)
        let config = client.workspace.settings.providerConfig(for: providerId)
        let selectedModel = config?.defaultModel ?? ""
        let selectedEffort = chief.effort.isEmpty ? "high" : chief.effort
        return ProviderPickerSheet(
            providers: client.workspace.providers.deduplicated,
            selectedProvider: providerId,
            selectedModel: selectedModel,
            selectedEffort: selectedEffort,
            onSelectProvider: { id in
                var next = chief
                next.provider = id
                app.perform(.settings(.setChief(next)))
            },
            onSelectModel: { chosenProvider, model in
                let targetId = Providers.canonicalId(chosenProvider)
                let existing = client.workspace.settings.providerConfig(for: targetId)
                var nextConfig =
                    existing
                    ?? Settings.ProviderConfig(
                        id: targetId, enabled: true, command: "", defaultModel: model,
                        defaultEffort: selectedEffort)
                nextConfig.defaultModel = model
                app.perform(.settings(.setProvider(nextConfig)))
            },
            onSelectEffort: { effort in
                var next = chief
                next.effort = effort
                app.perform(.settings(.setChief(next)))
            })
    }

    private var isActive: Bool { focus == .message || app.chat.recorder.isRecording }

    private var field: some View {
        @Bindable var chat = app.chat
        let prompt: LocalizedStringKey = "Talk to Mango Harness or type #"
        return TextField(
            prompt, text: $chat.draft, prompt: Text(prompt).foregroundStyle(Theme.muted),
            axis: .vertical
        )
        .type(16)
        .foregroundStyle(Theme.text)
        .lineLimit(1...7)
        .focused($focus, equals: .message)
        .disabled(isSending)
        .frame(minHeight: 24)
        .padding(.trailing, 8)
        .onChange(of: chat.draft) { old, _ in chat.draftChanged(from: old) }
    }

    private var toolbar: some View {
        let chief = client.workspace.settings.chief
        let providerId = Providers.canonicalId(chief.provider)
        let providerInfo = client.workspace.providers.providers.first {
            Providers.canonicalId($0.id) == providerId
        }
        let modelId = client.workspace.settings.providerConfig(for: providerId)?.defaultModel ?? ""
        let modelLabel =
            modelId.isEmpty ? "" : (providerInfo?.displayName(for: modelId) ?? modelId)
        return HStack(spacing: 4) {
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
                providerId: providerId, modelName: modelLabel, effort: chief.effort
            ) {
                isProviderPickerOpen = true
            }
            Spacer(minLength: 0)
            MicButton(recorder: app.chat.recorder) { focus = nil }
            if showsStop {
                Button(action: stop) {
                    Image(systemName: "stop.fill")
                        .font(.system(size: 13, weight: .bold))
                        .foregroundStyle(Theme.canvas)
                        .frame(width: 40, height: 40)
                        .background(Theme.text, in: .circle)
                        .contentShape(.circle.inset(by: -4))
                }
                .buttonStyle(.plain)
                .disabled(isSending)
                .accessibilityLabel("Stop")
            }
            if !showsStop || hasSteerDraft {
                Button(action: send) {
                    Icon("send", 18)
                        .foregroundStyle(.white)
                        .frame(width: 40, height: 40)
                        .background(Theme.blueButton, in: .circle)
                        .contentShape(.circle.inset(by: -4))
                }
                .buttonStyle(.plain)
                .disabled(isSending)
                .accessibilityLabel("Send message")
            }
        }
        .frame(height: 40)
    }

    private var showsStop: Bool {
        client.workspace.chat.chiefBusy && app.chat.editing == nil
    }

    private var hasSteerDraft: Bool {
        !app.chat.draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            || !app.chat.stagedAttachments.isEmpty
    }

    private func stop() {
        app.perform(.chat(.stop))
    }

    private func send() {
        let chat = app.chat
        if chat.hasUploadingAttachments {
            app.notify("Wait for attachments to finish uploading.")
            return
        }
        let text = chat.draft.trimmingCharacters(in: .whitespacesAndNewlines)
        let attachments = chat.readyAttachments
        guard !text.isEmpty || !attachments.isEmpty else {
            focus = .message
            return
        }
        var replyTo: String?
        switch chat.editing {
        case .edit(let quote): return edit(quote, text)
        case .reply(let quote): replyTo = quote.id
        case nil: break
        }
        app.say(.text(text), attachments: attachments, replyTo: replyTo)
        chat.clear()
    }

    private func edit(_ quote: ChatModel.Quote, _ text: String) {
        isSending = true
        Task {
            let isDone = await app.attempt(.chat(.edit(id: quote.id, text: text)))
            if isDone, app.chat.editing == .edit(quote) { app.chat.stopEditing() }
            isSending = false
        }
    }

    private func sendRecording() {
        var replyTo: String?
        if case .reply(let quote) = app.chat.editing { replyTo = quote.id }
        do {
            guard let audio = try app.chat.recorder.finish() else { return }
            app.say(audio, replyTo: replyTo)
            app.chat.stopEditing()
        } catch {
            app.notify("Could not read the recording.")
        }
    }

    private func importPhotos(_ items: [PhotosPickerItem]) async {
        for (index, item) in items.enumerated() {
            guard let data = try? await item.loadTransferable(type: Data.self), !data.isEmpty else {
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
                if mime.hasPrefix("image/") { .image } else if mime.hasPrefix("video/") { .video } else { .file }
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
        app.chat.stagedAttachments.append(staged)
        do {
            let uploaded = try await client.uploadAttachment(name: name, mime: mime, data: data)
            if let index = app.chat.stagedAttachments.firstIndex(where: { $0.id == staged.id }) {
                app.chat.stagedAttachments[index].state = .ready(uploaded)
            }
        } catch {
            app.chat.removeStaged(staged.id)
            app.notify("Could not upload \(name).")
        }
    }
}

struct StagedAttachmentStrip: View {
    let items: [ChatModel.StagedAttachment]
    let onRemove: (UUID) -> Void

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(items) { item in
                    ZStack(alignment: .topTrailing) {
                        tileContent(item)
                            .frame(width: 56, height: 56)
                            .clipShape(.rect(cornerRadius: 12))
                            .overlay {
                                RoundedRectangle(cornerRadius: 12)
                                    .strokeBorder(Theme.composerBorder)
                            }
                        if case .uploading = item.state {
                            ProgressView()
                                .controlSize(.small)
                                .frame(width: 56, height: 56)
                                .background(.ultraThinMaterial, in: .rect(cornerRadius: 12))
                        } else {
                            Button {
                                onRemove(item.id)
                            } label: {
                                Image(systemName: "xmark")
                                    .font(.system(size: 9, weight: .bold))
                                    .foregroundStyle(.white)
                                    .frame(width: 18, height: 18)
                                    .background(.black.opacity(0.6), in: .circle)
                            }
                            .buttonStyle(.plain)
                            .padding(3)
                            .accessibilityLabel("Remove \(item.name)")
                        }
                    }
                }
            }
            .padding(.trailing, 8)
        }
    }

    @ViewBuilder
    private func tileContent(_ item: ChatModel.StagedAttachment) -> some View {
        if let image = item.thumbnail {
            Image(uiImage: image).resizable().scaledToFill()
        } else {
            VStack(spacing: 4) {
                Image(systemName: item.kind == .video ? "play.rectangle.fill" : "doc.fill")
                    .font(.system(size: 18))
                    .foregroundStyle(Theme.text2)
                Text(item.name)
                    .font(.system(size: 9, weight: .medium))
                    .foregroundStyle(Theme.muted)
                    .lineLimit(1)
                    .padding(.horizontal, 4)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(Theme.bubble)
        }
    }
}

private struct EditingLine: View {
    let editing: ChatModel.Editing
    let onCancel: () -> Void

    private var parts: (icon: String, title: LocalizedStringKey, text: String) {
        switch editing {
        case .reply(let quote): ("reply", "Reply", quote.text)
        case .edit(let quote): ("edit", "Edit", quote.text)
        }
    }

    var body: some View {
        HStack(spacing: 7) {
            Icon(parts.icon, 14).foregroundStyle(Theme.muted)
            Text(parts.title).type(13, .semibold).foregroundStyle(Theme.text2)
            Text(parts.text).type(13).foregroundStyle(Theme.muted).lineLimit(1)
            Spacer(minLength: 0)
            IconButton(icon: "close", label: "Cancel", size: 14, action: onCancel)
        }
        .frame(height: 26)
    }
}
