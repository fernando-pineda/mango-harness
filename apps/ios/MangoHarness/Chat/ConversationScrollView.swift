import HarnessPresentation
import SwiftUI

/// Shared virtualized conversation scroll container for Bot DM and Bot Group chats.
///
/// Key iOS 26+ invariants:
/// - Keeps `LazyVStack` as the direct child of `ScrollView` with no sentinel `Color.clear` row and
///   no unpaired `.scrollTargetLayout()`.
/// - Uses `.defaultScrollAnchor(.bottom, for: .initialOffset)` (not bare `.defaultScrollAnchor(.bottom)`,
///   which enables `.sizeChanges` culling on keyboard dismissal) paired with native `ScrollPosition`.
/// - Coalesces all bottom-pinning into a deferred, non-animated `scrollPosition.scrollTo(edge: .bottom)`
///   pass after SwiftUI commits layout, settling cleanly across multi-frame keyboard animations and
///   lazy height realization without feedback loops.
/// - Distinguishes programmatic scrolls from non-touch user scrolls (e.g. status-bar tap-to-top) so
///   neither `deltaScrollTask` nor `loadOlder` can corrupt `isUserScrolling`.
struct ConversationScrollView<Content: View>: View {
    private struct ScrollSnapshot: Equatable {
        let isNearBottom: Bool
        let distanceFromBottom: Int
        let containerHeight: Int
        let contentHeight: Int
    }

    private static var maxSettlePasses: Int { 4 }

    @Environment(\.scenePhase) private var scenePhase

    let conversationID: String
    let messageCount: Int
    let lastMessageID: String?
    let lastMessageIsOwner: Bool
    let lastMessageTextCount: Int
    let activityTrigger: Int
    let scrollToBottomTrigger: Int
    let hasMoreMessages: Bool
    let firstMessageID: String?
    let accessibilityLabel: LocalizedStringKey
    let onLoadOlder: () async -> Bool
    @ViewBuilder let content: () -> Content

    @State private var scrollPosition = ScrollPosition(edge: .bottom)
    @State private var isLoadingOlder = false
    @State private var isPinnedToBottom = true
    @State private var isUserScrolling = false
    @State private var isProgrammaticScroll = false
    @State private var lastNearBottom = true
    @State private var lastDistanceFromBottom = 0
    @State private var lastContainerHeight = 0
    @State private var lastContentHeight = 0
    @State private var pendingScrollTask: Task<Void, Never>?
    @State private var deltaScrollTask: Task<Void, Never>?
    @State private var loadOlderTask: Task<Void, Never>?
    @State private var needsFollowUpSettle = false
    @State private var consecutiveSettlePasses = 0

    var body: some View {
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 14) {
                    if hasMoreMessages {
                        LoadOlderMessagesButton(isLoading: isLoadingOlder) {
                            loadOlder(proxy: proxy)
                        }
                    }
                    content()
                }
                .padding(.horizontal, 16)
                .padding(.top, 10)
                .padding(.bottom, 18)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .scrollPosition($scrollPosition)
            .defaultScrollAnchor(.bottom, for: .initialOffset)
            .scrollIndicators(.hidden)
            .scrollDismissesKeyboard(.interactively)
            .onScrollPhaseChange { _, newPhase in
                switch newPhase {
                case .tracking, .interacting, .decelerating:
                    isUserScrolling = true
                    isProgrammaticScroll = false
                    consecutiveSettlePasses = 0
                    needsFollowUpSettle = false
                    cancelBottomScrolls()
                case .animating where !isProgrammaticScroll:
                    isUserScrolling = true
                    consecutiveSettlePasses = 0
                    needsFollowUpSettle = false
                    cancelBottomScrolls()
                case .idle:
                    isProgrammaticScroll = false
                    if isUserScrolling {
                        isPinnedToBottom = lastNearBottom
                        isUserScrolling = false
                    }
                case .animating:
                    break
                }
            }
            .onScrollGeometryChange(for: ScrollSnapshot.self) { geo in
                let distance = ChatScrollStickiness.distanceFromBottom(
                    contentHeight: geo.contentSize.height,
                    contentInsetBottom: geo.contentInsets.bottom,
                    offsetY: geo.contentOffset.y,
                    containerHeight: geo.containerSize.height)
                return ScrollSnapshot(
                    isNearBottom: ChatScrollStickiness.isNearBottom(
                        contentHeight: geo.contentSize.height,
                        contentInsetBottom: geo.contentInsets.bottom,
                        offsetY: geo.contentOffset.y,
                        containerHeight: geo.containerSize.height),
                    distanceFromBottom: Self.clampedInt(distance, fallback: Int.max),
                    containerHeight: Self.clampedInt(Double(geo.containerSize.height), fallback: 0),
                    contentHeight: Self.clampedInt(Double(geo.contentSize.height), fallback: 0))
            } action: { _, snap in
                let prevContainer = lastContainerHeight
                let prevContent = lastContentHeight
                lastContainerHeight = snap.containerHeight
                lastContentHeight = snap.contentHeight
                lastNearBottom = snap.isNearBottom
                lastDistanceFromBottom = snap.distanceFromBottom

                if !isLoadingOlder && (snap.isNearBottom || isUserScrolling) {
                    isPinnedToBottom = snap.isNearBottom
                }
                if snap.distanceFromBottom <= 2 {
                    consecutiveSettlePasses = 0
                    needsFollowUpSettle = false
                    return
                }
                // Container height changes (keyboard / composer resize) span multiple frames:
                // keep the settle budget fresh so the final frame always lands at the bottom.
                if prevContainer > 0 && abs(snap.containerHeight - prevContainer) > 1 {
                    consecutiveSettlePasses = 0
                }
                let shouldReanchor = ChatScrollStickiness.shouldReanchor(
                    previousContainerHeight: Double(prevContainer),
                    containerHeight: Double(snap.containerHeight),
                    previousContentHeight: Double(prevContent),
                    contentHeight: Double(snap.contentHeight),
                    distanceFromBottom: Double(snap.distanceFromBottom),
                    isPinnedToBottom: isPinnedToBottom,
                    isUserScrolling: isUserScrolling,
                    isLoadingOlder: isLoadingOlder)
                if shouldReanchor {
                    requestGeometrySettle()
                }
            }
            .onDisappear {
                cancelAllTasks()
            }
            .onChange(of: conversationID) { _, _ in
                cancelAllTasks()
                isLoadingOlder = false
                isPinnedToBottom = true
                isUserScrolling = false
                isProgrammaticScroll = false
                lastNearBottom = true
                lastDistanceFromBottom = 0
                lastContainerHeight = 0
                lastContentHeight = 0
                consecutiveSettlePasses = 0
                needsFollowUpSettle = false
                scheduleScrollToBottom(force: true)
            }
            .onChange(of: scenePhase) { _, phase in
                if phase == .active && isPinnedToBottom && !isUserScrolling && !isLoadingOlder {
                    consecutiveSettlePasses = 0
                    scheduleScrollToBottom(force: false)
                }
            }
            .onChange(of: scrollToBottomTrigger) { _, _ in
                loadOlderTask?.cancel()
                loadOlderTask = nil
                isLoadingOlder = false
                isPinnedToBottom = true
                isUserScrolling = false
                consecutiveSettlePasses = 0
                scheduleScrollToBottom(force: true)
            }
            .onChange(of: messageCount) { oldCount, newCount in
                guard newCount > oldCount, !isLoadingOlder, !isUserScrolling else { return }
                if isPinnedToBottom {
                    consecutiveSettlePasses = 0
                    scheduleScrollToBottom(force: false)
                }
            }
            .onChange(of: lastMessageID) { _, _ in
                guard !isLoadingOlder, !isUserScrolling else { return }
                if isPinnedToBottom || lastMessageIsOwner {
                    isPinnedToBottom = true
                    consecutiveSettlePasses = 0
                    scheduleScrollToBottom(force: lastMessageIsOwner)
                }
            }
            .onChange(of: lastMessageTextCount) { _, _ in
                guard isPinnedToBottom && !isUserScrolling && !isLoadingOlder,
                    deltaScrollTask == nil
                else { return }
                deltaScrollTask = Task { @MainActor in
                    defer { deltaScrollTask = nil }
                    try? await Task.sleep(for: .milliseconds(80))
                    guard !Task.isCancelled, isPinnedToBottom, !isUserScrolling, !isLoadingOlder
                    else { return }
                    guard lastDistanceFromBottom > 2 else { return }
                    consecutiveSettlePasses = 0
                    scrollEdgeToBottom()
                }
            }
            .onChange(of: activityTrigger) { _, _ in
                guard isPinnedToBottom && !isUserScrolling && !isLoadingOlder else { return }
                consecutiveSettlePasses = 0
                scheduleScrollToBottom(force: false)
            }
        }
        .accessibilityLabel(accessibilityLabel)
    }

    private func loadOlder(proxy: ScrollViewProxy) {
        guard !isLoadingOlder else { return }
        let anchorID = firstMessageID
        cancelBottomScrolls()
        loadOlderTask?.cancel()
        isPinnedToBottom = false
        isLoadingOlder = true
        loadOlderTask = Task { @MainActor in
            defer {
                isLoadingOlder = false
                loadOlderTask = nil
            }
            let didPrepend = await onLoadOlder()
            guard didPrepend, !Task.isCancelled, !isPinnedToBottom, let anchorID else { return }
            await Task.yield()
            guard !Task.isCancelled, !isPinnedToBottom else { return }
            isProgrammaticScroll = true
            var tx = Transaction()
            tx.disablesAnimations = true
            withTransaction(tx) {
                proxy.scrollTo(anchorID, anchor: .top)
            }
            await Task.yield()
            isProgrammaticScroll = false
        }
    }

    private func cancelBottomScrolls() {
        pendingScrollTask?.cancel()
        pendingScrollTask = nil
        deltaScrollTask?.cancel()
        deltaScrollTask = nil
    }

    private func cancelAllTasks() {
        cancelBottomScrolls()
        loadOlderTask?.cancel()
        loadOlderTask = nil
    }

    private func requestGeometrySettle() {
        guard isPinnedToBottom, !isUserScrolling, !isLoadingOlder else { return }
        if pendingScrollTask != nil {
            needsFollowUpSettle = true
            return
        }
        guard consecutiveSettlePasses < Self.maxSettlePasses else { return }
        consecutiveSettlePasses += 1
        scheduleScrollToBottom(force: false)
    }

    private func scheduleScrollToBottom(force: Bool) {
        pendingScrollTask?.cancel()
        needsFollowUpSettle = false
        guard force || (isPinnedToBottom && !isUserScrolling && !isLoadingOlder) else { return }
        pendingScrollTask = Task { @MainActor in
            defer {
                pendingScrollTask = nil
                isProgrammaticScroll = false
            }
            // Let LazyVStack commit newly inserted or resized rows before repositioning.
            await Task.yield()
            guard !Task.isCancelled, force || (isPinnedToBottom && !isUserScrolling) else {
                return
            }
            if force || lastDistanceFromBottom > 2 {
                scrollEdgeToBottom()
            }
            // Settle once more if lazy height estimates expanded or a keyboard animation ticked.
            for _ in 0..<Self.maxSettlePasses {
                try? await Task.sleep(for: .milliseconds(60))
                guard !Task.isCancelled, force || (isPinnedToBottom && !isUserScrolling) else {
                    return
                }
                let shouldSettle = needsFollowUpSettle || lastDistanceFromBottom > 2
                needsFollowUpSettle = false
                guard shouldSettle else { return }
                scrollEdgeToBottom()
            }
        }
    }

    private func scrollEdgeToBottom() {
        isProgrammaticScroll = true
        var tx = Transaction()
        tx.disablesAnimations = true
        withTransaction(tx) {
            scrollPosition.scrollTo(edge: .bottom)
        }
    }

    private static func clampedInt(_ value: Double, fallback: Int) -> Int {
        guard value.isFinite else { return fallback }
        let rounded = value.rounded()
        if rounded >= Double(Int.max) { return Int.max }
        if rounded <= Double(Int.min) { return Int.min }
        return Int(rounded)
    }
}
