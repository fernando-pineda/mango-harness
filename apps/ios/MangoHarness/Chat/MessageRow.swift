import AVKit
import HarnessPresentation
import HarnessProtocol
import HarnessSync
import QuickLook
import SwiftUI

struct MessageRow: View {
    @Environment(AppModel.self) private var app
    let message: Chat.Message

    var body: some View {
        MessageContent(message: message)
            .contentShape(.rect)
            .onLongPressGesture(minimumDuration: 0.35) { app.chat.focused = message.id }
            .sensoryFeedback(.impact, trigger: app.chat.focused) { $1 == message.id }
            .accessibilityElement(children: .contain)
            .accessibilityActions {
                ForEach(MessageAction.available(for: message), id: \.self) { action in
                    Button(action.label) { action.run(on: message, in: app) }
                }
            }
    }
}

enum MessageAction: CaseIterable {
    case copy, edit, reply, regenerate

    var label: LocalizedStringKey {
        switch self {
        case .copy: "Copy"
        case .edit: "Edit"
        case .reply: "Reply"
        case .regenerate: "Regenerate"
        }
    }

    var icon: String {
        switch self {
        case .copy: "copy"
        case .edit: "edit"
        case .reply: "reply"
        case .regenerate: "regenerate"
        }
    }

    var isTyped: Bool { self == .edit || self == .reply }

    static func available(for message: Chat.Message) -> [Self] {
        message.role == .owner ? [.copy, .edit, .reply] : [.copy, .reply, .regenerate]
    }

    func run(on message: Chat.Message, in app: AppModel) {
        let text = message.spokenText
        switch self {
        case .copy:
            UIPasteboard.general.string = text
            app.notify("Copied")
        case .edit:
            app.chat.startEditing(.init(id: message.id, text: text))
        case .reply:
            app.chat.stopEditing()
            app.chat.editing = .reply(.init(id: message.id, text: message.plainText))
        case .regenerate:
            app.perform(.chat(.regenerate(id: message.id)))
        }
    }
}

extension Chat.Message {
    var spokenText: String { text.isEmpty ? audio?.transcript ?? "" : text }
    var plainText: String { role == .chief ? Markdown.plain(text) : spokenText }
}

struct MessageContent: View {
    @Environment(SyncClient.self) private var client
    let message: Chat.Message

    var body: some View {
        switch message.role {
        case .owner:
            VStack(alignment: .trailing, spacing: 6) {
                if let quoted { Quoted(message: quoted) }
                if !message.attachments.isEmpty {
                    ChatAttachmentsView(attachments: message.attachments, alignment: .trailing)
                }
                if message.audio != nil || !message.spokenText.isEmpty || message.attachments.isEmpty {
                    Bubble(text: message.spokenText, audioMs: message.audio?.durationMs)
                }
                if let error = message.error { Failure(text: error) }
            }
            .frame(maxWidth: .infinity, alignment: .trailing)
        case .chief:
            VStack(alignment: .leading, spacing: 6) {
                HStack(spacing: 7) {
                    ChiefAvatar(
                        avatar: client.workspace.settings.chief.avatar, size: 22,
                        isAnimated: isArriving)
                    Text(client.workspace.settings.chief.displayName)
                        .type(14, .semibold)
                        .foregroundStyle(Theme.text2)
                }
                if !message.attachments.isEmpty {
                    ChatAttachmentsView(attachments: message.attachments, alignment: .leading)
                }
                if !message.text.isEmpty {
                    MarkdownText(source: message.text, isArriving: isArriving)
                }
                if let error = message.error { Failure(text: error) }
                if !message.routed.isEmpty { Route(agents: message.routed).padding(.top, 5) }
            }
        }
    }

    private var isArriving: Bool {
        let chat = client.workspace.chat
        return chat.chiefBusy && chat.messages.last { $0.role == .chief }?.id == message.id
    }

    private var quoted: Chat.Message? {
        message.replyTo.flatMap { id in client.workspace.chat.messages.first { $0.id == id } }
    }
}

extension Settings.Chief {
    var displayName: String { name.isEmpty ? "Chief" : name }
}

struct Failure: View {
    let text: String

    var body: some View {
        Text(text).type(13).foregroundStyle(Theme.red)
    }
}

private struct Quoted: View {
    let message: Chat.Message

    var body: some View {
        HStack(spacing: 6) {
            Icon("reply", 12)
            Text(message.plainText).type(13).lineLimit(1)
        }
        .foregroundStyle(Theme.muted)
        .frame(maxWidth: 260, alignment: .trailing)
    }
}

struct Bubble: View {
    let text: String
    var audioMs: Int?

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            if let audioMs { VoiceLength(seconds: audioMs / 1000) }
            if !text.isEmpty {
                Text(text).type(16).lineSpacing(3).foregroundStyle(Theme.text)
            }
        }
        .padding(.horizontal, 15)
        .padding(.top, 10)
        .padding(.bottom, 11)
        .background(
            Theme.bubble,
            in: .rect(
                topLeadingRadius: 20, bottomLeadingRadius: 20, bottomTrailingRadius: 6,
                topTrailingRadius: 20)
        )
        .containerRelativeFrame(.horizontal, alignment: .trailing) { width, _ in
            (width - 32) * 0.85
        }
    }
}

struct ChatAttachmentsView: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    let attachments: [Chat.Attachment]
    let alignment: HorizontalAlignment
    @State private var fullImage: Chat.Attachment?
    @State private var playingVideo: URL?
    @State private var previewFile: URL?

    var body: some View {
        VStack(alignment: alignment, spacing: 8) {
            ForEach(attachments) { attachment in
                switch attachment.kind {
                case .image:
                    Button {
                        fullImage = attachment
                    } label: {
                        RemoteImage(path: attachment.path, detail: 720)
                            .frame(maxWidth: 260, minHeight: 140, maxHeight: 240)
                            .clipShape(.rect(cornerRadius: 14))
                            .overlay {
                                RoundedRectangle(cornerRadius: 14)
                                    .strokeBorder(Theme.composerBorder)
                            }
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(attachment.name)
                case .video:
                    Button {
                        Task { await openVideo(attachment) }
                    } label: {
                        ZStack {
                            RemoteImage(path: "\(attachment.path)/thumb", detail: 480)
                                .background(Theme.bubble)
                            Color.black.opacity(0.28)
                            Image(systemName: "play.fill")
                                .font(.system(size: 18))
                                .foregroundStyle(.white)
                                .frame(width: 42, height: 42)
                                .background(.black.opacity(0.6), in: .circle)
                            VStack {
                                Spacer()
                                HStack(spacing: 6) {
                                    Text(attachment.name)
                                        .type(12, .medium)
                                        .foregroundStyle(.white)
                                        .lineLimit(1)
                                    Spacer(minLength: 0)
                                    Text(ByteCountFormatter.string(fromByteCount: Int64(attachment.size), countStyle: .file))
                                        .type(11)
                                        .foregroundStyle(.white.opacity(0.8))
                                }
                                .padding(.horizontal, 10)
                                .padding(.vertical, 6)
                                .background(.black.opacity(0.55))
                            }
                        }
                        .frame(width: 240, height: 144)
                        .clipShape(.rect(cornerRadius: 14))
                        .overlay {
                            RoundedRectangle(cornerRadius: 14)
                                .strokeBorder(Theme.composerBorder)
                        }
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(attachment.name)
                case .file:
                    Button {
                        Task { await openFile(attachment) }
                    } label: {
                        HStack(spacing: 7) {
                            Image(systemName: "doc.text")
                                .font(.system(size: 14))
                                .foregroundStyle(Theme.text2)
                            Text(attachment.name)
                                .type(13, .medium)
                                .foregroundStyle(Theme.text)
                                .lineLimit(1)
                            if attachment.size > 0 {
                                Text(ByteCountFormatter.string(fromByteCount: Int64(attachment.size), countStyle: .file))
                                    .type(12)
                                    .foregroundStyle(Theme.muted)
                            }
                        }
                        .padding(.horizontal, 10)
                        .padding(.vertical, 7)
                        .background(Theme.composer, in: .rect(cornerRadius: 10))
                        .overlay {
                            RoundedRectangle(cornerRadius: 10)
                                .strokeBorder(Theme.composerBorder)
                        }
                    }
                    .buttonStyle(.plain)
                }
            }
        }
        .sheet(item: $fullImage) { attachment in
            NavigationStack {
                RemoteImage(path: attachment.path, detail: 2048)
                    .scaledToFit()
                    .background(Color.black)
                    .ignoresSafeArea(edges: .bottom)
                    .navigationTitle(attachment.name)
                    .navigationBarTitleDisplayMode(.inline)
                    .toolbar {
                        ToolbarItem(placement: .topBarTrailing) {
                            Button("Close") { fullImage = nil }
                        }
                    }
            }
        }
        .sheet(isPresented: Binding(get: { playingVideo != nil }, set: { if !$0 { playingVideo = nil } })) {
            if let url = playingVideo {
                VideoPlayer(player: AVPlayer(url: url))
                    .ignoresSafeArea()
            }
        }
        .quickLookPreview($previewFile)
    }

    private func openVideo(_ attachment: Chat.Attachment) async {
        do {
            playingVideo = try await client.downloadAttachment(attachment)
        } catch {
            app.notify("Could not load \(attachment.name).")
        }
    }

    private func openFile(_ attachment: Chat.Attachment) async {
        do {
            previewFile = try await client.downloadAttachment(attachment)
        } catch {
            app.notify("Could not load \(attachment.name).")
        }
    }
}

private struct Route: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    let agents: [String]

    var body: some View {
        Flow {
            HStack(spacing: 5) {
                Icon("route", 13)
                Text("Routed").type(13.5)
            }
            .foregroundStyle(Theme.muted)
            .padding(.trailing, 3)
            ForEach(agents, id: \.self) { id in
                if let agent = client.workspace.agents.agents.first(where: { $0.id == id }) {
                    Button {
                        app.show(agent: id)
                    } label: {
                        HStack(spacing: 5) {
                            DeployedAvatar(
                                agent: agent, profiles: client.workspace.settings.agents, size: 19,
                                isAnimated: agent.isActive)
                            Text(agent.name).type(13.5, .semibold).foregroundStyle(Theme.text)
                        }
                        .padding(.leading, 6)
                        .padding(.trailing, 10)
                        .frame(minHeight: 32)
                        .overlay {
                            RoundedRectangle(cornerRadius: 10).strokeBorder(Theme.lineStrong)
                        }
                        .contentShape(.rect.inset(by: -6))
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Open \(agent.name), \(agent.folder)")
                }
            }
        }
    }
}

struct PendingMessage: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    let message: QueuedMessage

    var body: some View {
        VStack(alignment: .trailing, spacing: 6) {
            switch message.content {
            case .text(let text): Bubble(text: text)
            case .audio(_, _, let durationMs): Bubble(text: "", audioMs: durationMs)
            }
            if let error = message.error {
                Failure(text: error)
                HStack(spacing: 8) {
                    Button("Discard") { app.save { try client.discard(message) } }
                    Button("Try again") { app.save { try client.retry(message) } }
                }
                .buttonStyle(OutlineButtonStyle(height: 34, size: 13.5))
            }
        }
        .frame(maxWidth: .infinity, alignment: .trailing)
    }
}

struct MessageFocus: View {
    @Environment(AppModel.self) private var app
    let message: Chat.Message
    let frame: CGRect
    let onTyping: () -> Void

    var body: some View {
        GeometryReader { screen in
            let actions = MessageAction.available(for: message)
            let menuHeight = CGFloat(actions.count) * 44 + 12
            let highest = screen.size.height - 26 - menuHeight - 10 - frame.height
            Color.black.opacity(0.01)
                .background(Theme.scrim)
                .ignoresSafeArea()
                .onTapGesture { close() }
                .accessibilityLabel("Close")
                .accessibilityAddTraits(.isButton)
            VStack(alignment: message.role == .owner ? .trailing : .leading, spacing: 10) {
                MessageContent(message: message).allowsHitTesting(false)
                VStack(spacing: 0) {
                    ForEach(actions, id: \.self) { action in
                        Button {
                            close()
                            action.run(on: message, in: app)
                            if action.isTyped { onTyping() }
                        } label: {
                            HStack(spacing: 10) {
                                Icon(action.icon, 18).foregroundStyle(Theme.text3)
                                Text(action.label).type(16).foregroundStyle(Theme.text)
                                Spacer(minLength: 0)
                            }
                            .padding(.horizontal, 12)
                            .frame(minHeight: 44)
                            .contentShape(.rect)
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(6)
                .frame(width: 226)
                .floating(radius: 16)
            }
            .padding(.horizontal, 16)
            .frame(maxWidth: .infinity)
            .offset(y: min(frame.minY, highest))
        }
        .accessibilityAddTraits(.isModal)
        .transition(.opacity)
    }

    private func close() { app.chat.focused = nil }
}
