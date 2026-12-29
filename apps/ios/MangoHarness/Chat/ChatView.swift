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
                    HStack(spacing: 4) {
                        ForEach(usageProviders.prefix(4)) { provider in
                            UsageRing(provider: provider, size: 24)
                        }
                    }
                    .padding(.horizontal, 6)
                    .frame(minHeight: 36)
                    .background(
                        app.chat.isUsageOpen ? Board.backgroundPrimaryHover : .clear,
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
    private static let bottomAnchorId = "__chief-chat-bottom__"

    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @Environment(\.locale) private var locale
    @Environment(\.scenePhase) private var scenePhase
    let frames: MessageFrames

    private struct ScrollSnapshot: Equatable {
        let isNearBottom: Bool
        let containerHeight: CGFloat
        let contentHeight: Int
    }

    @State private var isPinnedToBottom = true
    @State private var isUserScrolling = false
    @State private var isLoadingOlder = false
    @State private var lastNearBottom = true
    @State private var lastContainerHeight: CGFloat = 0
    @State private var lastContentHeight: CGFloat = 0
    @State private var scrollTask: Task<Void, Never>?

    var body: some View {
        let messages = client.workspace.chat.messages
        let outbox = client.outbox
        let lastMessage = messages.last
        let lastItemId: String? = outbox.last.map { "outbox-\($0.id)" } ?? lastMessage?.id
        let lastMessageTextCount = lastMessage?.text.count ?? 0

        if messages.isEmpty && outbox.isEmpty {
            Welcome()
        } else {
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(spacing: 20) {
                        if client.workspace.chat.hasMoreMessages {
                            LoadOlderMessagesButton(isLoading: isLoadingOlder) {
                                guard !isLoadingOlder else { return }
                                let anchorID = messages.first?.id
                                isPinnedToBottom = false
                                isLoadingOlder = true
                                Task {
                                    defer { isLoadingOlder = false }
                                    do {
                                        try await client.loadOlderChatMessages()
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
                        ForEach(outbox) { item in
                            PendingMessage(message: item)
                                .id("outbox-\(item.id)")
                        }
                        Color.clear
                            .frame(height: 1)
                            .id(Self.bottomAnchorId)
                    }
                    .scrollTargetLayout()
                    .padding(.horizontal, 16)
                    .padding(.top, 14)
                    .padding(.bottom, 18)
                }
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
                .task {
                    if isPinnedToBottom && !isUserScrolling {
                        scrollToBottom(proxy: proxy, lastItemId: lastItemId)
                    }
                }
                .onChange(of: scenePhase) { _, phase in
                    if phase == .active && isPinnedToBottom && !isUserScrolling {
                        scrollToBottom(proxy: proxy, lastItemId: lastItemId)
                    }
                }
                .onChange(of: messages.count) { oldCount, newCount in
                    guard newCount > oldCount, !isLoadingOlder else { return }
                    if isPinnedToBottom {
                        scrollToBottom(proxy: proxy, lastItemId: lastItemId)
                    }
                }
                .onChange(of: outbox.count) { oldCount, newCount in
                    guard newCount > oldCount else { return }
                    isPinnedToBottom = true
                    scrollToBottom(proxy: proxy, lastItemId: lastItemId)
                }
                .onChange(of: lastMessage?.id) { _, _ in
                    if isPinnedToBottom || lastMessage?.role == .owner {
                        isPinnedToBottom = true
                        scrollToBottom(proxy: proxy, lastItemId: lastItemId)
                    }
                }
                .onChange(of: lastMessageTextCount) { _, _ in
                    if isPinnedToBottom && !isUserScrolling {
                        proxy.scrollTo(Self.bottomAnchorId, anchor: .bottom)
                    }
                }
                .onChange(of: app.chat.scrollToMessage) { _, target in
                    guard let target else { return }
                    scrollTask?.cancel()
                    scrollTask = nil
                    isPinnedToBottom = false
                    withAnimation(.easeOut(duration: 0.25)) {
                        proxy.scrollTo(target, anchor: .center)
                    }
                    app.chat.scrollToMessage = nil
                }
                .onDisappear {
                    scrollTask?.cancel()
                    scrollTask = nil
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
                    BoardChip(text: "#\(project.id)", color: .neutral, isMono: true)
                    Text("assigns straight to a folder")
                        .boardFont(.bodyRegular)
                        .foregroundStyle(Board.textSecondary)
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
