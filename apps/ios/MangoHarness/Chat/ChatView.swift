import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

enum ChatField {
    case message, search
}

struct ChatView: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @State private var frames = MessageFrames()
    @FocusState private var focus: ChatField?

    var body: some View {
        let chat = app.chat
        let focused = client.workspace.chat.messages.first { $0.id == chat.focused }
        VStack(spacing: 0) {
            ChatHeader()
            if client.hasState {
                MessageList(frames: frames)
            } else {
                ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
                    .accessibilityLabel("Loading the conversation")
            }
            ChatDock(focus: $focus)
            if focus == nil { AgentsPeek() }
        }
        .background(Theme.canvas)
        .blur(radius: focused == nil ? 0 : 7)
        .accessibilityHidden(focused != nil)
        .overlay {
            if app.chat.isUsageOpen {
                UsagePopover()
            } else if let focused {
                MessageFocus(message: focused, frame: frames.values[focused.id] ?? .zero) {
                    focus = .message
                }
            }
        }
        .coordinateSpace(.named(MessageFrames.space))
        .animation(.easeOut(duration: 0.18), value: chat.focused)
        .animation(.easeOut(duration: 0.16), value: chat.isUsageOpen)
        .toolbarVisibility(.hidden, for: .navigationBar)
    }
}

final class MessageFrames {
    nonisolated static let space = "chat"

    var values: [String: CGRect] = [:]
}

private struct ChatHeader: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client

    private var usageProviders: [Providers.Provider] {
        client.workspace.providers.deduplicated.filter { $0.usage != nil }
    }

    var body: some View {
        HStack(spacing: 0) {
            Text(verbatim: "Mango Harness")
                .type(17, .bold)
                .foregroundStyle(Theme.text)
                .lineLimit(1)
                .minimumScaleFactor(0.7)
                .accessibilityAddTraits(.isHeader)
            Spacer(minLength: 6)
            if !usageProviders.isEmpty {
                Button {
                    app.chat.isUsageOpen.toggle()
                } label: {
                    HStack(spacing: 2) {
                        ForEach(usageProviders.prefix(4)) { provider in
                            UsageRing(provider: provider, size: 22)
                        }
                    }
                    .padding(.horizontal, 6)
                    .frame(minHeight: 36)
                    .background(
                        app.chat.isUsageOpen ? Theme.selected : .clear,
                        in: .capsule
                    )
                    .contentShape(.rect.inset(by: -4))
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Usage")
            }
            IconButton(icon: "search", label: "Search", size: 18, width: 36) {
                app.isPaletteOpen = true
            }
            IconButton(icon: "journeys", label: "Journeys", size: 21, width: 38) {
                app.pages = [.journeys]
            }
            IconButton(icon: "gear", label: "Settings", size: 20, width: 38) {
                app.settingsPath = []
                app.sheet = .settings
            }
        }
        .padding(.leading, 16)
        .padding(.trailing, 6)
        .frame(minHeight: 50)
    }
}

private struct MessageList: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @Environment(\.locale) private var locale
    let frames: MessageFrames

    var body: some View {
        let messages = client.workspace.chat.messages
        if messages.isEmpty && client.outbox.isEmpty {
            Welcome()
        } else {
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(spacing: 20) {
                        if let first = messages.first {
                            Ticking(every: 60) { now in
                                Moment.marker(
                                    first.at, now: now, calendar: .current, locale: locale
                                )
                                .type(12.5)
                                .foregroundStyle(Theme.muted)
                            }
                            .padding(.bottom, -6)
                        }
                        ForEach(messages) { message in
                            MessageRow(message: message)
                                .id(message.id)
                                .onGeometryChange(for: CGRect.self) {
                                    $0.frame(in: .named(MessageFrames.space))
                                } action: {
                                    frames.values[message.id] = $0
                                }
                        }
                        ForEach(client.outbox) { PendingMessage(message: $0) }
                    }
                    .padding(.horizontal, 16)
                    .padding(.top, 14)
                    .padding(.bottom, 18)
                }
                .defaultScrollAnchor(.bottom)
                .scrollIndicators(.hidden)
                .scrollDismissesKeyboard(.interactively)
                .onChange(of: app.chat.scrollToMessage) { _, target in
                    guard let target else { return }
                    withAnimation(.easeOut(duration: 0.25)) {
                        proxy.scrollTo(target, anchor: .center)
                    }
                    app.chat.scrollToMessage = nil
                }
            }
            .overlay(alignment: .top) {
                LinearGradient(
                    colors: [Theme.canvas, Theme.canvas.opacity(0)], startPoint: .top,
                    endPoint: .bottom
                )
                .frame(height: 26)
                .allowsHitTesting(false)
            }
            .accessibilityLabel("Conversation")
        }
    }
}

private struct Welcome: View {
    @Environment(SyncClient.self) private var client

    var body: some View {
        VStack(spacing: 0) {
            ChiefAvatar(avatar: client.workspace.settings.chief.avatar, size: 68)
            Text("What are we building today?")
                .type(25, .bold)
                .foregroundStyle(Theme.text)
                .padding(.top, 20)
                .accessibilityAddTraits(.isHeader)
            Text(
                "Talk to Mango Harness or assign a task to any of your projects. The team shows up below without interrupting the conversation."
            )
            .type(15.5)
            .lineSpacing(4)
            .foregroundStyle(Theme.text3)
            .padding(.top, 10)
            if let project = client.workspace.settings.projects.first {
                HStack(spacing: 9) {
                    Text(verbatim: "#\(project.id)")
                        .mono(12)
                        .foregroundStyle(Theme.text)
                        .padding(.horizontal, 7)
                        .padding(.vertical, 3)
                        .background(Theme.chip, in: .rect(cornerRadius: 7))
                    Text("assigns straight to a folder").type(14).foregroundStyle(Theme.text3)
                }
                .padding(.top, 20)
            }
        }
        .multilineTextAlignment(.center)
        .padding(.horizontal, 34)
        .padding(.bottom, 20)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}
