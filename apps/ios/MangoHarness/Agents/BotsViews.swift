import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

private struct BotEditorPresentation: Identifiable {
    let id = UUID()
    let bot: Agents.Agent?
}

private struct BotGroupEditorPresentation: Identifiable {
    let id = UUID()
    let group: Agents.Group?
}

private struct TaskEditorPresentation: Identifiable {
    let id = UUID()
    let target: Agents.TaskTarget
    let task: Agents.ScheduledTask?
}

private struct TaskHistoryPresentation: Identifiable {
    let id: String
}

private struct PendingLeaveBotGroup: Identifiable, Equatable {
    let id = UUID()
    let botId: String
    let groupId: String
    let targetGroupId: String?
    let targetPosition: Int?
}

private enum BotDragPayload: Codable {
    case topGroup(id: String, pinned: Bool)
    case looseBot(id: String, pinned: Bool)
    case groupBot(botId: String, groupId: String)

    private static let prefix = "mh-bot-drag:"

    var encoded: String {
        guard let data = try? JSONEncoder().encode(self),
            let json = String(data: data, encoding: .utf8)
        else { return "" }
        return Self.prefix + json
    }

    static func decode(_ raw: String) -> BotDragPayload? {
        guard raw.hasPrefix(Self.prefix) else { return nil }
        let json = String(raw.dropFirst(Self.prefix.count))
        guard let data = json.data(using: .utf8) else { return nil }
        return try? JSONDecoder().decode(BotDragPayload.self, from: data)
    }
}

// MARK: - Bots Home View

struct BotsHomeView: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @Environment(\.frozenNow) private var frozenNow

    @State private var query = ""
    @State private var isSearchOpen = false
    @State private var isRecurringTasksOpen = false
    @State private var botEditor: BotEditorPresentation?
    @State private var groupEditor: BotGroupEditorPresentation?
    @State private var collapsedGroups: Set<String> = []
    @State private var pendingLeave: PendingLeaveBotGroup?
    @State private var pendingDeleteBot: Agents.Agent?
    @State private var dropHighlightGroupId: String?
    @State private var dropHighlightLeave = false

    private var lang: String {
        let synced = client.workspace.settings.general.language
        return synced.isEmpty ? app.language : synced
    }

    private var usageProviders: [Providers.Provider] {
        client.workspace.providers.deduplicated.filter { $0.usage != nil }
    }

    var body: some View {
        let state = client.workspace.agents
        let q = query.trimmingCharacters(in: .whitespacesAndNewlines)
        let topPinnedBots = q.isEmpty ? Array(state.bots.filter(\.isBotPinned).prefix(3)) : []
        let topPinnedIds = Set(topPinnedBots.map(\.id))
        let pinnedItems = filteredItems(state.orderedBotItems(pinned: true), state: state, query: q)
            .filter { item in
                guard q.isEmpty else { return true }
                if case .bot(let id) = item, topPinnedIds.contains(id) { return false }
                return true
            }
        let unpinnedItems = filteredItems(
            state.orderedBotItems(pinned: false), state: state, query: q)
        let isEmpty = topPinnedBots.isEmpty && pinnedItems.isEmpty && unpinnedItems.isEmpty

        VStack(spacing: 0) {
            topBar

            if isSearchOpen || !query.isEmpty {
                HStack(spacing: 8) {
                    SearchField(prompt: "Search bots and groups...", text: $query, size: .small)
                    Button("Cancel") {
                        query = ""
                        withAnimation(.easeOut(duration: 0.16)) {
                            isSearchOpen = false
                        }
                    }
                    .buttonStyle(.plain)
                    .type(14.5, .medium)
                    .foregroundStyle(Theme.text2)
                }
                .padding(.horizontal, 16)
                .padding(.bottom, 10)
                .transition(.opacity.combined(with: .move(edge: .top)))
            }

            if client.isOut {
                HStack(spacing: 6) {
                    BoardStatusDot(tone: .yellow)
                    Text("Offline")
                        .boardFont(.body2Medium)
                        .foregroundStyle(Board.textPrimary)
                    Spacer()
                }
                .padding(.horizontal, 14)
                .padding(.vertical, 8)
                .background(Board.backgroundSecondaryDefault, in: .capsule)
                .padding(.horizontal, 16)
                .padding(.bottom, 8)
            }

            if !client.hasState {
                ProgressView()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if isEmpty {
                if !q.isEmpty {
                    VStack(spacing: 8) {
                        Text("No matches")
                            .type(17, .semibold)
                            .foregroundStyle(Theme.text)
                        Button("Clear filter") { query = "" }
                            .buttonStyle(OutlineButtonStyle(height: 36, ink: Theme.text))
                            .padding(.top, 4)
                    }
                    .padding(.horizontal, 36)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    VStack(spacing: 12) {
                        BotAvatar(
                            avatar: Settings.Avatar(
                                expression: "happy", shape: "cloud", color: "#f97316"),
                            size: 76,
                            isAnimated: frozenNow == nil,
                            isSleeping: false
                        )
                        Text("No bots yet")
                            .type(19, .bold)
                            .foregroundStyle(Theme.text)
                            .padding(.top, 4)
                        Text("Create a persistent bot with its own chat, memory and recurring tasks.")
                            .type(14.5)
                            .foregroundStyle(Theme.text3)
                            .multilineTextAlignment(.center)
                        Button {
                            botEditor = BotEditorPresentation(bot: nil)
                        } label: {
                            Text("Create New Bot")
                                .type(15.5, .semibold)
                                .foregroundStyle(Board.backgroundFull)
                                .padding(.horizontal, 24)
                                .frame(height: 46)
                                .background(Theme.text, in: .capsule)
                        }
                        .buttonStyle(.plain)
                        .padding(.top, 8)
                    }
                    .padding(.horizontal, 36)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            } else {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        if !topPinnedBots.isEmpty {
                            HStack(alignment: .top, spacing: 12) {
                                ForEach(topPinnedBots) { bot in
                                    Button {
                                        app.show(bot: bot.id)
                                    } label: {
                                        VStack(spacing: 8) {
                                            BotAvatarBadge(
                                                bot: bot,
                                                size: 68,
                                                ringColor: Board.backgroundFull
                                            )
                                            Text(verbatim: bot.name)
                                                .type(13, .medium)
                                                .foregroundStyle(Theme.text2)
                                                .lineLimit(1)
                                        }
                                        .frame(maxWidth: .infinity)
                                        .padding(.vertical, 6)
                                        .contentShape(.rect)
                                    }
                                    .buttonStyle(.plain)
                                    .contextMenu {
                                        pinnedBotContextMenu(for: bot, state: state)
                                    }
                                }
                            }
                            .padding(.horizontal, 14)
                            .padding(.top, 4)
                            .padding(.bottom, 14)
                        }
                        sectionRows(pinnedItems, pinned: true, state: state, query: q)
                        if !pinnedItems.isEmpty && !unpinnedItems.isEmpty {
                            Hairline().padding(.horizontal, 16).padding(.vertical, 6)
                        }
                        sectionRows(unpinnedItems, pinned: false, state: state, query: q)

                        if !state.botGroups.isEmpty {
                            leaveDropFooter
                        }
                    }
                    .padding(.bottom, 20)
                }
                .scrollIndicators(.hidden)
                .scrollDismissesKeyboard(.immediately)
            }
        }
        .background(Board.backgroundFull)
        .overlay {
            if app.chat.isUsageOpen && app.sheet == nil {
                UsagePopover(alignment: .top, edgeInset: 64) {
                    app.chat.isUsageOpen = false
                }
            }
        }
        .animation(.easeOut(duration: 0.16), value: app.chat.isUsageOpen)
        .animation(.easeOut(duration: 0.16), value: isSearchOpen)
        .toolbarVisibility(.hidden, for: .navigationBar)
        .onChange(of: app.isCreateBotOpen, initial: true) { _, shouldOpen in
            if shouldOpen && botEditor == nil {
                botEditor = BotEditorPresentation(bot: nil)
            }
        }
        .sheet(
            item: $botEditor,
            onDismiss: { app.isCreateBotOpen = false }
        ) { item in
            BotEditorSheet(bot: item.bot)
                .preferredColorScheme(client.colorScheme)
        }
        .sheet(item: $groupEditor) { item in
            BotGroupEditorSheet(group: item.group)
                .preferredColorScheme(client.colorScheme)
        }
        .sheet(isPresented: $isRecurringTasksOpen) {
            RecurringTasksOverviewSheet()
                .preferredColorScheme(client.colorScheme)
        }
        .alert(
            leaveAlertTitle,
            isPresented: Binding(
                get: { pendingLeave != nil },
                set: { if !$0 { pendingLeave = nil } }
            ),
            presenting: pendingLeave
        ) { item in
            Button("Cancel", role: .cancel) {
                pendingLeave = nil
            }
            Button(
                item.targetGroupId != nil ? "Move bot" : "Remove from group", role: .destructive
            ) {
                executeLeaveOrMove(item)
                pendingLeave = nil
            }
        } message: { item in
            Text(verbatim: leaveAlertMessage(for: item))
        }
        .alert(
            deleteBotAlertTitle,
            isPresented: Binding(
                get: { pendingDeleteBot != nil },
                set: { if !$0 { pendingDeleteBot = nil } }
            ),
            presenting: pendingDeleteBot
        ) { bot in
            Button("Cancel", role: .cancel) {
                pendingDeleteBot = nil
            }
            Button("Delete bot", role: .destructive) {
                app.perform(.agents(.removeBot(id: bot.id)))
                pendingDeleteBot = nil
            }
        } message: { _ in
            Text("This permanently removes the bot, its chat history, memories and scheduled tasks.")
        }
    }

    private var topBar: some View {
        HStack(spacing: 12) {
            Menu {
                Button {
                    app.chat.isUsageOpen = false
                    app.settingsPath = []
                    app.sheet = .settings
                } label: {
                    Label("Settings", systemImage: "gearshape")
                }
                Button {
                    app.chat.isUsageOpen = false
                    app.pages.append(.journeys)
                } label: {
                    Label("Journeys", systemImage: "map")
                }
                Button {
                    app.chat.isUsageOpen = false
                    isRecurringTasksOpen = true
                } label: {
                    Label("Recurring tasks", systemImage: "repeat")
                }
                if !usageProviders.isEmpty {
                    Divider()
                    Button {
                        app.chat.isUsageOpen.toggle()
                    } label: {
                        Label("Usage", systemImage: "chart.pie")
                    }
                }
            } label: {
                Image("app-mark")
                    .resizable()
                    .scaledToFill()
                    .frame(width: 24, height: 24)
                    .clipShape(.circle)
                    .frame(width: 40, height: 40)
                    .background(Board.backgroundPrimaryDefault, in: .circle)
                    .overlay {
                        Circle().strokeBorder(Board.borderButtonDefault, lineWidth: 1)
                    }
                    .boardShadow(.xs)
                    .contentShape(.circle)
            }
            .accessibilityLabel("Workspace menu")

            Spacer()

            HStack(spacing: 2) {
                Button {
                    withAnimation(.easeOut(duration: 0.16)) {
                        if isSearchOpen {
                            query = ""
                            isSearchOpen = false
                        } else {
                            isSearchOpen = true
                        }
                    }
                } label: {
                    Image(systemName: "magnifyingglass")
                        .font(.system(size: 16, weight: .medium))
                        .foregroundStyle(Theme.text)
                        .frame(width: 40, height: 40)
                        .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Search")

                Menu {
                    Button {
                        botEditor = BotEditorPresentation(bot: nil)
                    } label: {
                        Label("Create New Bot", systemImage: "person.badge.plus")
                    }
                    Button {
                        groupEditor = BotGroupEditorPresentation(group: nil)
                    } label: {
                        Label("Add Group", systemImage: "person.2")
                    }
                } label: {
                    Image(systemName: "plus")
                        .font(.system(size: 17, weight: .medium))
                        .foregroundStyle(Theme.text)
                        .frame(width: 40, height: 40)
                        .contentShape(.rect)
                }
                .accessibilityLabel("Add")
            }
            .padding(.horizontal, 4)
            .background(Board.backgroundPrimaryDefault, in: .capsule)
            .overlay {
                Capsule().strokeBorder(Board.borderButtonDefault, lineWidth: 1)
            }
            .boardShadow(.xs)
        }
        .padding(.horizontal, 16)
        .padding(.top, 10)
        .padding(.bottom, 12)
    }

    @ViewBuilder
    private func pinnedBotContextMenu(
        for bot: Agents.Agent, state: Agents.State
    ) -> some View {
        let pinned = bot.isBotPinned
        let currentGroups = state.botGroups.filter { state.botBelongsToGroup($0, bot) }
        let otherGroups = state.botGroups.filter { !state.botBelongsToGroup($0, bot) }

        Button {
            app.perform(.agents(.setBotPinned(id: bot.id, pinned: !pinned)))
        } label: {
            Label(pinned ? "Unpin" : "Pin", systemImage: pinned ? "pin.slash" : "pin")
        }

        if !otherGroups.isEmpty {
            Menu {
                ForEach(otherGroups) { dest in
                    Button {
                        if currentGroups.count == 1 {
                            requestLeaveOrMove(
                                botId: bot.id, groupId: currentGroups[0].id,
                                targetGroupId: dest.id, targetPosition: nil)
                        } else {
                            collapsedGroups.remove(dest.id)
                            app.perform(
                                .agents(
                                    .assignBotToGroup(
                                        bot: bot.id, group: dest.id, position: nil)))
                        }
                    } label: {
                        Text(verbatim: dest.name)
                    }
                }
            } label: {
                Label(
                    currentGroups.count == 1 ? "Move to group" : "Add to group",
                    systemImage: "person.2"
                )
            }
        }

        if currentGroups.count == 1 {
            Button {
                requestLeaveOrMove(
                    botId: bot.id, groupId: currentGroups[0].id,
                    targetGroupId: nil, targetPosition: nil)
            } label: {
                Label("Remove from group", systemImage: "person.badge.minus")
            }
        } else if currentGroups.count > 1 {
            Menu {
                ForEach(currentGroups) { group in
                    Button {
                        requestLeaveOrMove(
                            botId: bot.id, groupId: group.id,
                            targetGroupId: nil, targetPosition: nil)
                    } label: {
                        Text(verbatim: group.name)
                    }
                }
            } label: {
                Label("Remove from group", systemImage: "person.badge.minus")
            }
        }

        Button {
            app.perform(.agents(.setBotPaused(id: bot.id, paused: !bot.isBotPaused)))
        } label: {
            Label(
                bot.isBotPaused ? "Resume bot" : "Pause bot",
                systemImage: bot.isBotPaused ? "play" : "pause"
            )
        }

        Button {
            botEditor = BotEditorPresentation(bot: bot)
        } label: {
            Label("Edit bot", systemImage: "pencil")
        }

        Divider()

        Button(role: .destructive) {
            pendingDeleteBot = bot
        } label: {
            Label("Delete bot", systemImage: "trash")
        }
    }

    private var deleteBotAlertTitle: String {
        guard let bot = pendingDeleteBot else { return "" }
        return lang == "es"
            ? "¿Eliminar a \(bot.name)?"
            : "Delete \(bot.name)?"
    }

    private var leaveDropFooter: some View {
        ZStack {
            if dropHighlightLeave {
                Text("Drop here to remove from group")
                    .type(12, .medium)
                    .foregroundStyle(Board.accent500)
                    .frame(maxWidth: .infinity)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 10)
                    .background(
                        RoundedRectangle(cornerRadius: 10)
                            .fill(Board.accent500.opacity(0.10))
                            .overlay(
                                RoundedRectangle(cornerRadius: 10)
                                    .stroke(
                                        Board.accent500,
                                        style: StrokeStyle(lineWidth: 1, dash: [4, 4])
                                    )
                            )
                    )
                    .transition(.opacity)
            } else {
                Color.clear
                    .accessibilityHidden(true)
            }
        }
        .frame(maxWidth: .infinity, minHeight: 44)
        .padding(.horizontal, 16)
        .padding(.top, 8)
        .contentShape(.rect)
        .animation(.easeOut(duration: 0.14), value: dropHighlightLeave)
        .dropDestination(for: String.self) { items, _ in
            guard let raw = items.first,
                case .groupBot(let botId, let groupId) = BotDragPayload.decode(raw)
            else { return false }
            requestLeaveOrMove(
                botId: botId, groupId: groupId, targetGroupId: nil, targetPosition: nil)
            return true
        } isTargeted: { targeted in
            dropHighlightLeave = targeted
        }
    }

    @ViewBuilder
    private func sectionRows(
        _ items: [Agents.BotListItem], pinned: Bool, state: Agents.State, query q: String
    ) -> some View {
        ForEach(Array(items.enumerated()), id: \.element) { index, item in
            switch item {
            case .group(let groupId):
                if let group = state.botGroups.first(where: { $0.id == groupId }) {
                    let allMembers = state.groupMemberBots(group)
                    let isCollapsed = collapsedGroups.contains(group.id)
                    let groupMatched = q.isEmpty || groupMatchesQuery(group, query: q)
                    let matchingMembers =
                        q.isEmpty
                        ? allMembers
                        : allMembers.filter { botMatchesQuery($0, query: q) }
                    let forceSearchExpand =
                        !q.isEmpty && (!groupMatched || (isCollapsed && !matchingMembers.isEmpty))
                    let expanded = forceSearchExpand ? true : !isCollapsed
                    let members = forceSearchExpand ? matchingMembers : allMembers
                    let allowToggle = q.isEmpty || matchingMembers.isEmpty
                    BotGroupRow(
                        group: group,
                        members: members,
                        expanded: expanded,
                        showToggle: !members.isEmpty && allowToggle,
                        canMoveUp: index > 0,
                        canMoveDown: index + 1 < items.count,
                        isDropHighlighted: dropHighlightGroupId == group.id,
                        onToggleExpand: {
                            if collapsedGroups.remove(group.id) == nil {
                                collapsedGroups.insert(group.id)
                            }
                        },
                        onEdit: { groupEditor = BotGroupEditorPresentation(group: group) },
                        onMoveUp: { moveTopItem(item, pinned: pinned, delta: -1) },
                        onMoveDown: { moveTopItem(item, pinned: pinned, delta: 1) },
                        onDropPayload: { payload in
                            handleDropOnGroup(payload: payload, group: group)
                        },
                        onDropTargetChanged: { targeted in
                            if targeted {
                                dropHighlightGroupId = group.id
                            } else if dropHighlightGroupId == group.id {
                                dropHighlightGroupId = nil
                            }
                        }
                    )
                    if expanded && !members.isEmpty {
                        VStack(spacing: 0) {
                            ForEach(Array(members.enumerated()), id: \.element.id) { mIdx, bot in
                                NestedBotRow(
                                    bot: bot,
                                    group: group,
                                    canMoveUp: mIdx > 0,
                                    canMoveDown: mIdx + 1 < members.count,
                                    otherGroups: state.botGroups.filter { $0.id != group.id },
                                    onEdit: { botEditor = BotEditorPresentation(bot: bot) },
                                    onDelete: { pendingDeleteBot = bot },
                                    onMoveUp: {
                                        moveGroupMember(
                                            groupId: group.id, botId: bot.id, delta: -1)
                                    },
                                    onMoveDown: {
                                        moveGroupMember(
                                            groupId: group.id, botId: bot.id, delta: 1)
                                    },
                                    onLeaveGroup: {
                                        requestLeaveOrMove(
                                            botId: bot.id, groupId: group.id,
                                            targetGroupId: nil, targetPosition: nil)
                                    },
                                    onMoveToGroup: { destId in
                                        requestLeaveOrMove(
                                            botId: bot.id, groupId: group.id,
                                            targetGroupId: destId, targetPosition: nil)
                                    },
                                    onDropPayload: { payload in
                                        handleDropOnNestedBot(
                                            payload: payload, targetGroup: group,
                                            targetBot: bot, targetIndex: mIdx)
                                    }
                                )
                            }
                        }
                        .padding(.leading, 32)
                        .overlay(alignment: .leading) {
                            Rectangle()
                                .fill(Board.separatorBorder)
                                .frame(width: 1)
                                .padding(.leading, 26)
                                .padding(.top, 2)
                                .padding(.bottom, 6)
                        }
                        .padding(.bottom, 4)
                    }
                }
            case .bot(let botId):
                if let bot = state.bots.first(where: { $0.id == botId }) {
                    BotRow(
                        bot: bot,
                        canMoveUp: index > 0,
                        canMoveDown: index + 1 < items.count,
                        availableGroups: state.botGroups,
                        onEdit: { botEditor = BotEditorPresentation(bot: bot) },
                        onDelete: { pendingDeleteBot = bot },
                        onMoveUp: { moveTopItem(item, pinned: pinned, delta: -1) },
                        onMoveDown: { moveTopItem(item, pinned: pinned, delta: 1) },
                        onAssignToGroup: { groupId in
                            collapsedGroups.remove(groupId)
                            app.perform(
                                .agents(
                                    .assignBotToGroup(bot: bot.id, group: groupId, position: nil)))
                        },
                        onDropPayload: { payload in
                            handleDropOnLooseBot(payload: payload, targetBot: bot)
                        }
                    )
                }
            }
        }
    }

    private func botMatchesQuery(_ bot: Agents.Agent, query q: String) -> Bool {
        bot.name.localizedCaseInsensitiveContains(q)
            || (bot.bot?.role.localizedCaseInsensitiveContains(q) ?? false)
            || bot.folder.localizedCaseInsensitiveContains(q)
    }

    private func groupMatchesQuery(_ group: Agents.Group, query q: String) -> Bool {
        group.name.localizedCaseInsensitiveContains(q)
            || (group.project?.localizedCaseInsensitiveContains(q) ?? false)
    }

    private func filteredItems(
        _ items: [Agents.BotListItem], state: Agents.State, query q: String
    ) -> [Agents.BotListItem] {
        guard !q.isEmpty else { return items }
        return items.filter { item in
            switch item {
            case .group(let id):
                guard let group = state.botGroups.first(where: { $0.id == id }) else {
                    return false
                }
                if groupMatchesQuery(group, query: q) { return true }
                return state.groupMemberBots(group).contains { botMatchesQuery($0, query: q) }
            case .bot(let id):
                guard let bot = state.bots.first(where: { $0.id == id }) else { return false }
                return botMatchesQuery(bot, query: q)
            }
        }
    }

    private func moveTopItem(_ item: Agents.BotListItem, pinned: Bool, delta: Int) {
        var order = client.workspace.agents.orderedBotItems(pinned: pinned)
        guard let idx = order.firstIndex(of: item) else { return }
        let target = idx + delta
        guard target >= 0 && target < order.count else { return }
        order.swapAt(idx, target)
        app.perform(.agents(.reorderBots(pinned: pinned, items: order)))
    }

    private func reorderTopItem(
        pinned: Bool, dragged: Agents.BotListItem, onto target: Agents.BotListItem
    ) -> Bool {
        guard dragged != target else { return false }
        var order = client.workspace.agents.orderedBotItems(pinned: pinned)
        guard let fromIdx = order.firstIndex(of: dragged),
            let origToIdx = order.firstIndex(of: target)
        else { return false }
        order.remove(at: fromIdx)
        guard let toIdx = order.firstIndex(of: target) else { return false }
        let insertIdx = fromIdx < origToIdx ? toIdx + 1 : toIdx
        order.insert(dragged, at: min(insertIdx, order.count))
        app.perform(.agents(.reorderBots(pinned: pinned, items: order)))
        return true
    }

    private func moveGroupMember(groupId: String, botId: String, delta: Int) {
        let state = client.workspace.agents
        guard let group = state.botGroups.first(where: { $0.id == groupId }) else { return }
        var members = state.groupMemberBots(group).map(\.id)
        guard let idx = members.firstIndex(of: botId) else { return }
        let target = idx + delta
        guard target >= 0 && target < members.count else { return }
        members.swapAt(idx, target)
        app.perform(.agents(.reorderGroupMembers(group: groupId, members: members)))
    }

    private func handleDropOnGroup(payload: BotDragPayload, group: Agents.Group) -> Bool {
        switch payload {
        case .topGroup(let draggedId, let draggedPinned):
            guard draggedPinned == group.pinned && draggedId != group.id else { return false }
            return reorderTopItem(
                pinned: group.pinned,
                dragged: .group(id: draggedId),
                onto: .group(id: group.id))
        case .looseBot(let botId, _):
            collapsedGroups.remove(group.id)
            app.perform(.agents(.assignBotToGroup(bot: botId, group: group.id, position: nil)))
            return true
        case .groupBot(let botId, let srcGroupId):
            guard srcGroupId != group.id else { return false }
            requestLeaveOrMove(
                botId: botId, groupId: srcGroupId, targetGroupId: group.id, targetPosition: nil)
            return true
        }
    }

    private func handleDropOnLooseBot(payload: BotDragPayload, targetBot: Agents.Agent) -> Bool {
        let pinned = targetBot.isBotPinned
        switch payload {
        case .topGroup(let draggedId, let draggedPinned):
            guard draggedPinned == pinned else { return false }
            return reorderTopItem(
                pinned: pinned,
                dragged: .group(id: draggedId),
                onto: .bot(id: targetBot.id))
        case .looseBot(let draggedId, let draggedPinned):
            guard draggedPinned == pinned && draggedId != targetBot.id else { return false }
            return reorderTopItem(
                pinned: pinned,
                dragged: .bot(id: draggedId),
                onto: .bot(id: targetBot.id))
        case .groupBot(let botId, let srcGroupId):
            requestLeaveOrMove(
                botId: botId, groupId: srcGroupId, targetGroupId: nil, targetPosition: nil)
            return true
        }
    }

    private func handleDropOnNestedBot(
        payload: BotDragPayload,
        targetGroup: Agents.Group,
        targetBot: Agents.Agent,
        targetIndex: Int
    ) -> Bool {
        switch payload {
        case .groupBot(let draggedId, let srcGroupId) where srcGroupId == targetGroup.id:
            guard draggedId != targetBot.id else { return false }
            var members = client.workspace.agents.groupMemberBots(targetGroup).map(\.id)
            guard let fromIdx = members.firstIndex(of: draggedId),
                let origToIdx = members.firstIndex(of: targetBot.id)
            else { return false }
            members.remove(at: fromIdx)
            guard let toIdx = members.firstIndex(of: targetBot.id) else { return false }
            let insertIdx = fromIdx < origToIdx ? toIdx + 1 : toIdx
            members.insert(draggedId, at: min(insertIdx, members.count))
            app.perform(.agents(.reorderGroupMembers(group: targetGroup.id, members: members)))
            return true
        case .groupBot(let draggedId, let srcGroupId):
            requestLeaveOrMove(
                botId: draggedId, groupId: srcGroupId, targetGroupId: targetGroup.id,
                targetPosition: targetIndex)
            return true
        case .looseBot(let botId, _):
            collapsedGroups.remove(targetGroup.id)
            app.perform(
                .agents(
                    .assignBotToGroup(bot: botId, group: targetGroup.id, position: targetIndex)))
            return true
        case .topGroup:
            return false
        }
    }

    private func requestLeaveOrMove(
        botId: String, groupId: String, targetGroupId: String?, targetPosition: Int?
    ) {
        guard targetGroupId != groupId else { return }
        let roles = client.workspace.agents.botGroupRoles(groupId: groupId, botId: botId)
        let action = PendingLeaveBotGroup(
            botId: botId, groupId: groupId, targetGroupId: targetGroupId,
            targetPosition: targetPosition)
        if roles.hasAny {
            pendingLeave = action
        } else {
            executeLeaveOrMove(action)
        }
    }

    private func executeLeaveOrMove(_ item: PendingLeaveBotGroup) {
        app.perform(.agents(.removeBotFromGroup(bot: item.botId, group: item.groupId)))
        if let dest = item.targetGroupId {
            collapsedGroups.remove(dest)
            app.perform(
                .agents(
                    .assignBotToGroup(
                        bot: item.botId, group: dest, position: item.targetPosition)))
        }
    }

    private var leaveAlertTitle: String {
        guard let item = pendingLeave else { return "" }
        let state = client.workspace.agents
        let botName = state.bots.first(where: { $0.id == item.botId })?.name ?? item.botId
        let groupName = state.botGroups.first(where: { $0.id == item.groupId })?.name ?? item.groupId
        return lang == "es"
            ? "¿Sacar a \(botName) de \(groupName)?"
            : "Remove \(botName) from \(groupName)?"
    }

    private func leaveAlertMessage(for item: PendingLeaveBotGroup) -> String {
        let state = client.workspace.agents
        let botName = state.bots.first(where: { $0.id == item.botId })?.name ?? item.botId
        let groupName = state.botGroups.first(where: { $0.id == item.groupId })?.name ?? item.groupId
        let roles = state.botGroupRoles(groupId: item.groupId, botId: item.botId)
        let es = lang == "es"
        var lines: [String] = []
        if roles.isSupervisor {
            lines.append(
                es
                    ? "\(botName) es el Supervisor de \(groupName). Al sacarlo, el grupo quedará sin Supervisor."
                    : "\(botName) is the Supervisor of \(groupName). Removing it will leave the group without a Supervisor."
            )
        }
        if !roles.assignedTasks.isEmpty {
            let all = roles.assignedTasks.joined(separator: ", ")
            if roles.soleAssigneeTasks.isEmpty {
                lines.append(
                    es
                        ? "Tiene asignadas las tareas programadas: \(all). Se quitará como asignado."
                        : "Assigned to scheduled task(s): \(all). It will be unassigned."
                )
            } else {
                let paused = roles.soleAssigneeTasks.joined(separator: ", ")
                lines.append(
                    es
                        ? "Tiene asignadas las tareas programadas: \(all). Se quitará como asignado y las tareas sin otros asignados quedarán pausadas (\(paused))."
                        : "Assigned to scheduled task(s): \(all). It will be unassigned and tasks with no remaining assignees will be paused (\(paused))."
                )
            }
        }
        if !roles.lastMemberTasks.isEmpty {
            let list = roles.lastMemberTasks.joined(separator: ", ")
            lines.append(
                es
                    ? "\(botName) es el último miembro de \(groupName). Las tareas activas del grupo (\(list)) quedarán pausadas."
                    : "\(botName) is the last member of \(groupName). Active group tasks (\(list)) will be paused."
            )
        }
        if let destId = item.targetGroupId,
            let destName = state.botGroups.first(where: { $0.id == destId })?.name
        {
            lines.append(
                es
                    ? "Al salir, \(botName) se agregará a \(destName)."
                    : "After leaving, \(botName) will be added to \(destName)."
            )
        }
        return lines.joined(separator: "\n")
    }
}

private struct BotNextTaskLine: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @Environment(\.frozenNow) private var frozenNow
    let botId: String

    var body: some View {
        let state = client.workspace.agents
        let synced = client.workspace.settings.general.language
        let lang = synced.isEmpty ? app.language : synced
        let now = frozenNow.map { Date(timeIntervalSince1970: Double($0) / 1000) } ?? Date()
        if let task = state.nextTaskForBot(botId) {
            HStack(spacing: 4) {
                Image(systemName: "clock")
                    .font(.system(size: 10.5))
                    .foregroundStyle(Theme.text3)
                    .accessibilityHidden(true)
                Text(verbatim: BotScheduleFormatter.nextTaskCompact(task, lang: lang, now: now))
                    .type(12)
                    .foregroundStyle(Theme.text3)
                    .lineLimit(1)
            }
        }
    }
}

private extension Agents.Agent {
    var lastActivityAt: Int? {
        if let msgAt = messages.last(where: { $0.at > 0 })?.at {
            return msgAt
        }
        if let fin = finishedAt, fin > 0 { return fin }
        return startedAt > 0 ? startedAt : nil
    }
}

private extension Agents.Group {
    var lastActivityAt: Int? {
        if let msgAt = messages.last(where: { $0.at > 0 })?.at {
            return msgAt
        }
        return updatedAt > 0 ? updatedAt : nil
    }

    func lastPreview(attachmentHint: String) -> String {
        for msg in messages.reversed() {
            let formatted = MessagePreview.format(msg.text, attachmentHint: attachmentHint)
            if !formatted.isEmpty {
                return formatted
            }
            if let att = msg.attachments.first {
                let name = att.name.trimmingCharacters(in: .whitespacesAndNewlines)
                return name.isEmpty ? attachmentHint : name
            }
        }
        return ""
    }
}

private struct BotRow: View {
    @Environment(AppModel.self) private var app
    @Environment(\.locale) private var locale
    let bot: Agents.Agent
    let canMoveUp: Bool
    let canMoveDown: Bool
    let availableGroups: [Agents.Group]
    let onEdit: () -> Void
    let onDelete: () -> Void
    let onMoveUp: () -> Void
    let onMoveDown: () -> Void
    let onAssignToGroup: (String) -> Void
    let onDropPayload: (BotDragPayload) -> Bool

    var body: some View {
        let pinned = bot.isBotPinned
        let preview = MessagePreview.botPreview(
            bot, attachmentHint: app.words("Attachment"))

        HStack(spacing: 14) {
            BotAvatarBadge(bot: bot, size: 46, ringColor: Board.backgroundFull)
            VStack(alignment: .leading, spacing: 3) {
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Text(verbatim: bot.name)
                        .type(16, .semibold)
                        .foregroundStyle(Theme.text)
                        .lineLimit(1)
                    Spacer(minLength: 4)
                    if let ts = bot.lastActivityAt {
                        Ticking(every: 60) { now in
                            Moment.listTimestamp(ts, now: now, calendar: .current, locale: locale)
                        }
                        .type(12.5)
                        .foregroundStyle(Theme.text3)
                        .fixedSize()
                    }
                }
                if bot.isActive {
                    CompactBotWorkingLine(bot: bot, isSupervisor: false, extraCount: 0)
                } else if !preview.isEmpty {
                    Text(verbatim: preview)
                        .type(14)
                        .foregroundStyle(Theme.text3)
                        .lineLimit(1)
                }
                BotNextTaskLine(botId: bot.id)
            }
        }
        .opacity(bot.isBotPaused ? 0.65 : 1)
        .padding(.vertical, 11)
        .padding(.horizontal, 16)
        .contentShape(.rect)
        .onTapGesture { app.show(bot: bot.id) }
        .draggable(BotDragPayload.looseBot(id: bot.id, pinned: pinned).encoded)
        .dropDestination(for: String.self) { items, _ in
            guard let raw = items.first, let payload = BotDragPayload.decode(raw) else {
                return false
            }
            return onDropPayload(payload)
        }
        .contextMenu {
            Button {
                app.perform(.agents(.setBotPinned(id: bot.id, pinned: !pinned)))
            } label: {
                Label(pinned ? "Unpin" : "Pin", systemImage: pinned ? "pin.slash" : "pin")
            }
            if canMoveUp {
                Button(action: onMoveUp) {
                    Label("Move up", systemImage: "arrow.up")
                }
            }
            if canMoveDown {
                Button(action: onMoveDown) {
                    Label("Move down", systemImage: "arrow.down")
                }
            }
            if !availableGroups.isEmpty {
                Menu {
                    ForEach(availableGroups) { group in
                        Button {
                            onAssignToGroup(group.id)
                        } label: {
                            Text(verbatim: group.name)
                        }
                    }
                } label: {
                    Label("Add to group", systemImage: "person.2")
                }
            }
            Button {
                app.perform(.agents(.setBotPaused(id: bot.id, paused: !bot.isBotPaused)))
            } label: {
                Label(
                    bot.isBotPaused ? "Resume bot" : "Pause bot",
                    systemImage: bot.isBotPaused ? "play" : "pause"
                )
            }
            Button(action: onEdit) {
                Label("Edit bot", systemImage: "pencil")
            }
            Divider()
            Button(role: .destructive, action: onDelete) {
                Label("Delete bot", systemImage: "trash")
            }
        }
    }
}

private struct BotGroupRow: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @Environment(\.locale) private var locale
    let group: Agents.Group
    let members: [Agents.Agent]
    let expanded: Bool
    let showToggle: Bool
    let canMoveUp: Bool
    let canMoveDown: Bool
    let isDropHighlighted: Bool
    let onToggleExpand: () -> Void
    let onEdit: () -> Void
    let onMoveUp: () -> Void
    let onMoveDown: () -> Void
    let onDropPayload: (BotDragPayload) -> Bool
    let onDropTargetChanged: (Bool) -> Void

    var body: some View {
        let membersLine = members.map(\.name).joined(separator: " · ")
        let preview = group.lastPreview(attachmentHint: app.words("Attachment"))
        let workingBots = client.workspace.agents.groupWorkingBots(group)
        let pinned = group.pinned

        HStack(spacing: 14) {
            GroupStack(group: group, size: 26, overlapRatio: 0.44)
                .frame(width: 46, alignment: .leading)
            VStack(alignment: .leading, spacing: 3) {
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Text(verbatim: group.name)
                        .type(16, .semibold)
                        .foregroundStyle(Theme.text)
                        .lineLimit(1)
                    Spacer(minLength: 4)
                    if let ts = group.lastActivityAt {
                        Ticking(every: 60) { now in
                            Moment.listTimestamp(ts, now: now, calendar: .current, locale: locale)
                        }
                        .type(12.5)
                        .foregroundStyle(Theme.text3)
                        .fixedSize()
                    }
                    if showToggle {
                        Button(action: onToggleExpand) {
                            Image(systemName: "chevron.right")
                                .font(.system(size: 11, weight: .semibold))
                                .rotationEffect(.degrees(expanded ? 90 : 0))
                                .foregroundStyle(Theme.muted)
                                .frame(width: 24, height: 24)
                                .contentShape(.rect.inset(by: -6))
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(expanded ? "Hide group bots" : "Show group bots")
                    }
                }
                if let lead = workingBots.first {
                    CompactBotWorkingLine(
                        bot: lead,
                        isSupervisor: group.matchesChief(lead),
                        extraCount: max(0, workingBots.count - 1))
                } else if !preview.isEmpty {
                    Text(verbatim: preview)
                        .type(14)
                        .foregroundStyle(Theme.text3)
                        .lineLimit(1)
                } else if !expanded && !membersLine.isEmpty {
                    Text(verbatim: membersLine)
                        .type(14)
                        .foregroundStyle(Theme.text3)
                        .lineLimit(1)
                }
            }
        }
        .padding(.vertical, 11)
        .padding(.horizontal, 16)
        .background(
            RoundedRectangle(cornerRadius: 12)
                .fill(isDropHighlighted ? Board.accent500.opacity(0.10) : .clear)
                .overlay(
                    RoundedRectangle(cornerRadius: 12)
                        .stroke(isDropHighlighted ? Board.accent500 : .clear, lineWidth: 1.5)
                )
                .padding(.horizontal, 6)
        )
        .contentShape(.rect)
        .onTapGesture { app.show(botGroup: group.id) }
        .draggable(BotDragPayload.topGroup(id: group.id, pinned: pinned).encoded)
        .dropDestination(for: String.self) { items, _ in
            guard let raw = items.first, let payload = BotDragPayload.decode(raw) else {
                return false
            }
            return onDropPayload(payload)
        } isTargeted: { targeted in
            onDropTargetChanged(targeted)
        }
        .contextMenu {
            Button(pinned ? "Unpin" : "Pin") {
                app.perform(.agents(.setGroupPinned(id: group.id, pinned: !pinned)))
            }
            if canMoveUp {
                Button(action: onMoveUp) {
                    Label("Move up", systemImage: "arrow.up")
                }
            }
            if canMoveDown {
                Button(action: onMoveDown) {
                    Label("Move down", systemImage: "arrow.down")
                }
            }
            Button("Edit bot group", action: onEdit)
            Button("Delete group", role: .destructive) {
                app.perform(.agents(.removeGroup(id: group.id)))
            }
        }
    }
}

private struct NestedBotRow: View {
    @Environment(AppModel.self) private var app
    @Environment(\.locale) private var locale
    let bot: Agents.Agent
    let group: Agents.Group
    let canMoveUp: Bool
    let canMoveDown: Bool
    let otherGroups: [Agents.Group]
    let onEdit: () -> Void
    let onDelete: () -> Void
    let onMoveUp: () -> Void
    let onMoveDown: () -> Void
    let onLeaveGroup: () -> Void
    let onMoveToGroup: (String) -> Void
    let onDropPayload: (BotDragPayload) -> Bool

    var body: some View {
        let isSupervisor = group.matchesChief(bot)
        let pinned = bot.isBotPinned
        let preview = MessagePreview.botPreview(
            bot, attachmentHint: app.words("Attachment"))

        HStack(spacing: 12) {
            BotAvatarBadge(bot: bot, size: 32, ringColor: Board.backgroundFull)
            VStack(alignment: .leading, spacing: 2) {
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Text(verbatim: bot.name)
                        .type(14.5, .semibold)
                        .foregroundStyle(Theme.text)
                        .lineLimit(1)
                    if isSupervisor {
                        Text("Supervisor")
                            .type(11, .medium)
                            .foregroundStyle(Board.accent500)
                            .fixedSize()
                    }
                    Spacer(minLength: 4)
                    if let ts = bot.lastActivityAt {
                        Ticking(every: 60) { now in
                            Moment.listTimestamp(ts, now: now, calendar: .current, locale: locale)
                        }
                        .type(12)
                        .foregroundStyle(Theme.text3)
                        .fixedSize()
                    }
                }
                if bot.isActive {
                    CompactBotWorkingLine(bot: bot, isSupervisor: false, extraCount: 0)
                } else if !preview.isEmpty {
                    Text(verbatim: preview)
                        .type(13)
                        .foregroundStyle(Theme.text3)
                        .lineLimit(1)
                }
                BotNextTaskLine(botId: bot.id)
            }
        }
        .opacity(bot.isBotPaused ? 0.65 : 1)
        .padding(.vertical, 8)
        .padding(.leading, 8)
        .padding(.trailing, 16)
        .contentShape(.rect)
        .onTapGesture { app.show(bot: bot.id) }
        .draggable(BotDragPayload.groupBot(botId: bot.id, groupId: group.id).encoded)
        .dropDestination(for: String.self) { items, _ in
            guard let raw = items.first, let payload = BotDragPayload.decode(raw) else {
                return false
            }
            return onDropPayload(payload)
        }
        .contextMenu {
            Button {
                app.perform(.agents(.setBotPinned(id: bot.id, pinned: !pinned)))
            } label: {
                Label(pinned ? "Unpin" : "Pin", systemImage: pinned ? "pin.slash" : "pin")
            }
            if canMoveUp {
                Button(action: onMoveUp) {
                    Label("Move up", systemImage: "arrow.up")
                }
            }
            if canMoveDown {
                Button(action: onMoveDown) {
                    Label("Move down", systemImage: "arrow.down")
                }
            }
            if !otherGroups.isEmpty {
                Menu {
                    ForEach(otherGroups) { dest in
                        Button {
                            onMoveToGroup(dest.id)
                        } label: {
                            Text(verbatim: dest.name)
                        }
                    }
                } label: {
                    Label("Move to group", systemImage: "person.2")
                }
            }
            Button(action: onLeaveGroup) {
                Label("Remove from group", systemImage: "person.badge.minus")
            }
            Button {
                app.perform(.agents(.setBotPaused(id: bot.id, paused: !bot.isBotPaused)))
            } label: {
                Label(
                    bot.isBotPaused ? "Resume bot" : "Pause bot",
                    systemImage: bot.isBotPaused ? "play" : "pause"
                )
            }
            Button(action: onEdit) {
                Label("Edit bot", systemImage: "pencil")
            }
            Divider()
            Button(role: .destructive, action: onDelete) {
                Label("Delete bot", systemImage: "trash")
            }
        }
    }
}

private struct CompactBotWorkingLine: View {
    let bot: Agents.Agent
    let isSupervisor: Bool
    let extraCount: Int

    var body: some View {
        HStack(spacing: 5) {
            Image(systemName: "sparkles")
                .font(.system(size: 11, weight: .medium))
                .foregroundStyle(Theme.text2)
                .accessibilityHidden(true)
            Text(workingLabel(name: bot.name, activity: bot.activity))
                .type(12, .medium)
                .foregroundStyle(Theme.text2)
                .lineLimit(1)
            if isSupervisor {
                Text("Supervisor")
                    .type(10.5, .medium)
                    .foregroundStyle(Board.accent500)
                    .fixedSize()
            }
            if extraCount > 0 {
                Text(verbatim: "+\(extraCount)")
                    .type(10.5, .medium)
                    .monospacedDigit()
                    .foregroundStyle(Theme.text3)
                    .fixedSize()
            }
        }
    }
}

private struct BotAvatarBadge: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.frozenNow) private var frozenNow

    let bot: Agents.Agent
    let size: CGFloat
    var showStatusDot: Bool = true
    var ringColor: Color = Theme.panel

    var body: some View {
        let dotState = client.workspace.agents.botDotState(for: bot)
        let isWorking = dotState == .working
        let dotSize: CGFloat = size >= 48 ? 12 : (size >= 28 ? 10 : 8)
        let borderWidth: CGFloat = size >= 28 ? 2 : 1.5
        let dotOffset: CGFloat = size >= 48 ? -2 : 1
        let dotColor: Color =
            switch dotState {
            case .active: Theme.green
            case .working: Theme.orangeSpinner
            case .inactive: Theme.text3
            }
        let statusLabel: LocalizedStringKey =
            switch dotState {
            case .active: "Bot active"
            case .working: "Bot working"
            case .inactive: "Bot inactive"
            }
        ZStack(alignment: .bottomTrailing) {
            BotAvatar(
                avatar: bot.botAvatar,
                size: size,
                isAnimated: isWorking && frozenNow == nil,
                isSleeping: !isWorking
            )
            if showStatusDot {
                Circle()
                    .fill(dotColor)
                    .frame(width: dotSize, height: dotSize)
                    .overlay(Circle().strokeBorder(ringColor, lineWidth: borderWidth))
                    .offset(x: dotOffset, y: dotOffset)
                    .accessibilityLabel(statusLabel)
            }
        }
        .frame(width: size, height: size)
    }
}

// MARK: - Bot Detail View (Minimal Header + Floating Agents + Options Sheet)

struct BotDetailView: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @Environment(\.frozenNow) private var frozenNow
    let id: String

    @State private var isOptionsOpen = false
    @State private var optionsInitialSection: BotOptionsSheet.Section = .overview
    @State private var optionsInitialLearningSubTab = 0
    @State private var botEditor: BotEditorPresentation?
    @State private var taskEditor: TaskEditorPresentation?
    @State private var taskHistory: TaskHistoryPresentation?

    var body: some View {
        let state = client.workspace.agents
        if let bot = state.bots.first(where: { $0.id == id }) {
            VStack(spacing: 0) {
                botHeader(bot)

                if bot.isBotPaused && bot.messages.isEmpty {
                    VStack(spacing: 12) {
                        BotAvatar(avatar: bot.botAvatar, size: 64, isAnimated: false, isSleeping: true)
                        Text(verbatim: bot.name)
                            .type(20, .semibold)
                            .foregroundStyle(Theme.text)
                        Text("This bot is paused. Scheduled tasks and watchers wait until you resume it.")
                            .type(14)
                            .foregroundStyle(Theme.text3)
                            .multilineTextAlignment(.center)
                        HStack(spacing: 10) {
                            Button("Resume bot") {
                                app.perform(.agents(.setBotPaused(id: bot.id, paused: false)))
                            }
                            .buttonStyle(BoardButtonStyle(kind: .primary, size: .small))
                            Button("Bot options") {
                                optionsInitialSection = .overview
                                isOptionsOpen = true
                            }
                            .buttonStyle(BoardButtonStyle(kind: .secondary, size: .small))
                        }
                        .padding(.top, 4)
                    }
                    .padding(.horizontal, 32)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    if bot.isBotPaused {
                        HStack(spacing: 10) {
                            Text("This bot is paused. Scheduled tasks and watchers wait until you resume it.")
                                .type(12.5)
                                .foregroundStyle(Theme.text2)
                                .lineLimit(2)
                            Spacer(minLength: 8)
                            Button("Resume bot") {
                                app.perform(.agents(.setBotPaused(id: bot.id, paused: false)))
                            }
                            .buttonStyle(BoardButtonStyle(kind: .primary, size: .small))
                        }
                        .padding(.horizontal, 14)
                        .padding(.vertical, 8)
                        Hairline().padding(.horizontal, 14)
                    }
                    botChatTab(bot, nextTask: state.nextTaskForBot(bot.id))
                }
            }
            .background(Board.backgroundFull)
            .toolbarVisibility(.hidden, for: .navigationBar)
            .sheet(isPresented: $isOptionsOpen) {
                BotOptionsSheet(
                    botId: bot.id,
                    initialSection: optionsInitialSection,
                    initialLearningSubTab: optionsInitialLearningSubTab,
                    onEditIdentity: {
                        isOptionsOpen = false
                        botEditor = BotEditorPresentation(bot: bot)
                    },
                    onNewTask: {
                        isOptionsOpen = false
                        taskEditor = TaskEditorPresentation(
                            target: .bot(botId: bot.id), task: nil)
                    },
                    onOpenTaskHistory: { taskId in
                        isOptionsOpen = false
                        taskHistory = TaskHistoryPresentation(id: taskId)
                    }
                )
                .preferredColorScheme(client.colorScheme)
            }
            .sheet(item: $botEditor) { item in
                BotEditorSheet(bot: item.bot)
                    .preferredColorScheme(client.colorScheme)
            }
            .sheet(item: $taskEditor) { item in
                ScheduledTaskEditorSheet(target: item.target, task: item.task)
                    .preferredColorScheme(client.colorScheme)
            }
            .sheet(item: $taskHistory) { item in
                TaskHistorySheet(taskId: item.id)
                    .preferredColorScheme(client.colorScheme)
            }
        } else {
            VStack(spacing: 14) {
                Text("This bot no longer exists.")
                    .type(15)
                    .foregroundStyle(Theme.text3)
                Button("Back to Bots") { app.popToBots() }
                    .buttonStyle(OutlineButtonStyle())
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(Board.backgroundFull)
            .toolbarVisibility(.hidden, for: .navigationBar)
        }
    }

    private func botHeader(_ bot: Agents.Agent) -> some View {
        HStack(spacing: 8) {
            Button {
                app.popToBots()
            } label: {
                Image(systemName: "chevron.left")
                    .font(.system(size: 15, weight: .semibold))
                    .foregroundStyle(Theme.text)
                    .frame(width: 38, height: 38)
                    .background(Board.backgroundPrimaryDefault, in: .circle)
                    .overlay {
                        Circle().strokeBorder(Board.borderButtonDefault, lineWidth: 1)
                    }
                    .boardShadow(.xs)
                    .contentShape(.circle)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Back to Bots")

            Button {
                botEditor = BotEditorPresentation(bot: bot)
            } label: {
                HStack(spacing: 8) {
                    BotAvatarBadge(
                        bot: bot, size: 24, showStatusDot: false,
                        ringColor: Board.backgroundPrimaryDefault)
                    Text(verbatim: bot.name)
                        .type(15, .semibold)
                        .foregroundStyle(Theme.text)
                        .lineLimit(1)
                }
                .padding(.leading, 8)
                .padding(.trailing, 14)
                .frame(height: 38)
                .background(Board.backgroundPrimaryDefault, in: .capsule)
                .overlay {
                    Capsule().strokeBorder(Board.borderButtonDefault, lineWidth: 1)
                }
                .boardShadow(.xs)
            }
            .buttonStyle(.plain)

            Spacer(minLength: 4)

            Button {
                optionsInitialSection = .overview
                isOptionsOpen = true
            } label: {
                Image(systemName: "ellipsis")
                    .font(.system(size: 16, weight: .semibold))
                    .foregroundStyle(Theme.text)
                    .frame(width: 38, height: 38)
                    .background(Board.backgroundPrimaryDefault, in: .circle)
                    .overlay {
                        Circle().strokeBorder(Board.borderButtonDefault, lineWidth: 1)
                    }
                    .boardShadow(.xs)
                    .contentShape(.circle)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Bot options")
        }
        .padding(.horizontal, 14)
        .padding(.top, 10)
        .padding(.bottom, 8)
    }

    private func botChatTab(_ bot: Agents.Agent, nextTask: Agents.ScheduledTask?) -> some View {
        BotChatBody(
            agent: bot,
            nextTask: nextTask,
            onOpenBotLearning: { store in
                optionsInitialSection = .learning
                optionsInitialLearningSubTab = store == .wiki ? 1 : 0
                isOptionsOpen = true
            }
        )
        .id(bot.id)
    }
}

private struct BotOptionsSheet: View {
    enum Section: String, CaseIterable {
        case overview, tasks, watchers, learning, rules
    }

    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss

    let botId: String
    let initialSection: Section
    let initialLearningSubTab: Int
    let onEditIdentity: () -> Void
    let onNewTask: () -> Void
    let onOpenTaskHistory: (String) -> Void

    @State private var section: Section
    @State private var learningSubTab: Int

    init(
        botId: String,
        initialSection: Section = .overview,
        initialLearningSubTab: Int = 0,
        onEditIdentity: @escaping () -> Void,
        onNewTask: @escaping () -> Void,
        onOpenTaskHistory: @escaping (String) -> Void
    ) {
        self.botId = botId
        self.initialSection = initialSection
        self.initialLearningSubTab = initialLearningSubTab
        self.onEditIdentity = onEditIdentity
        self.onNewTask = onNewTask
        self.onOpenTaskHistory = onOpenTaskHistory
        _section = State(initialValue: initialSection)
        _learningSubTab = State(initialValue: initialLearningSubTab)
    }
    @State private var memoryDraft = ""
    @State private var editingMemoryId: String?
    @State private var editingMemoryText = ""
    @State private var memoryCategory: Learning.Category = .lesson
    @State private var editingWikiId: String?
    @State private var wikiTitle = ""
    @State private var wikiContent = ""
    @State private var rulesDraft: String?
    @State private var addingWatcher = false
    @State private var editingWatcherId: String?
    @State private var watcherName = ""
    @State private var watcherSource: Connectors.WatcherSource = .slack
    @State private var watcherEvaluator = "triager"
    @State private var watcherInstructions = ""
    @State private var watcherSummarize = true

    private var bot: Agents.Agent? {
        client.workspace.agents.bots.first { $0.id == botId }
    }

    private var browserSession: Browser.Session? {
        if let direct = client.workspace.browser.sessions.first(where: { $0.agent == botId }) {
            return direct
        }
        let childIds = Set(
            client.workspace.agents.agents
                .filter { $0.parent == botId }
                .map(\.id)
        )
        return client.workspace.browser.sessions.first { childIds.contains($0.agent) }
    }

    var body: some View {
        NavigationStack {
            Group {
                if let bot {
                    ScrollView {
                        VStack(alignment: .leading, spacing: 14) {
                            if section == .overview {
                                overviewContent(bot)
                            } else if section == .tasks {
                                tasksContent(bot)
                            } else if section == .watchers {
                                watchersContent(bot)
                            } else if section == .learning {
                                learningContent(bot)
                            } else if section == .rules {
                                rulesContent(bot)
                            }
                        }
                        .padding(14)
                    }
                }
            }
            .background(Board.backgroundFull)
            .navigationTitle(sectionTitle)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    if section != .overview {
                        Button("Back") { section = .overview }
                    }
                }
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Done") { dismiss() }
                }
            }
        }
    }

    private var sectionTitle: LocalizedStringKey {
        switch section {
        case .overview: "Bot options"
        case .tasks: "Scheduled tasks"
        case .watchers: "Watchers"
        case .learning: "Memories & wiki"
        case .rules: "Rules & source of truth"
        }
    }

    @ViewBuilder
    private func overviewContent(_ bot: Agents.Agent) -> some View {
        let tasksCount = client.workspace.agents.tasksForBot(bot.id).count
        let watchersCount = client.workspace.connectors.watchers.filter {
            $0.botId == bot.id
        }.count
        let learningCount = (bot.bot?.memories.count ?? 0) + (bot.bot?.wiki.count ?? 0)

        VStack(alignment: .leading, spacing: 8) {
            Text("BROWSER")
                .type(11, .semibold)
                .foregroundStyle(Theme.text3)
            if let sess = browserSession {
                Text(verbatim: sess.url.isEmpty ? "about:blank" : sess.url)
                    .type(12)
                    .foregroundStyle(Theme.text2)
                    .lineLimit(1)
                HStack(spacing: 10) {
                    Button("Open browser") {
                        dismiss()
                        app.browser = sess.agent
                    }
                    .buttonStyle(BoardButtonStyle(kind: .secondary, size: .small))
                    Button(sess.controller == .owner ? "Release control" : "Take control") {
                        app.perform(
                            sess.controller == .owner
                                ? .browser(.releaseControl(agent: sess.agent))
                                : .browser(.takeControl(agent: sess.agent))
                        )
                    }
                    .buttonStyle(BoardButtonStyle(kind: .secondary, size: .small))
                }
            } else {
                Text("Browser preview appears here when the bot navigates.")
                    .type(13)
                    .foregroundStyle(Theme.text3)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(12)
                    .background(Board.backgroundInnerDefault, in: .rect(cornerRadius: 12))
            }
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .boardCardSurface(radius: 20)

        VStack(alignment: .leading, spacing: 4) {
            Text("BOT OPTIONS")
                .type(11, .semibold)
                .foregroundStyle(Theme.text3)
                .padding(.bottom, 4)

            optionButton("Scheduled tasks", meta: "\(tasksCount)") { section = .tasks }
            Hairline()
            optionButton("Watchers", meta: "\(watchersCount)") { section = .watchers }
            Hairline()
            optionButton("Memories & wiki", meta: "\(learningCount)") { section = .learning }
            Hairline()
            optionButton(
                "Rules & source of truth",
                meta: (bot.bot?.overrideLocalSetup ?? true) ? "On" : "Off"
            ) {
                rulesDraft = bot.bot?.rules ?? ""
                section = .rules
            }
            Hairline()
            let botProviderInfo = client.workspace.providers.providers.first {
                Providers.canonicalId($0.id) == Providers.canonicalId(bot.provider)
            }
            let identityMeta: String = {
                let raw = bot.model?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                if !raw.isEmpty {
                    return Providers.modelDisplay(for: raw, provider: botProviderInfo).name
                }
                return Providers.displayLabel(for: bot.provider)
            }()
            optionButton("Identity & model", meta: identityMeta) {
                onEditIdentity()
            }
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .boardCardSurface(radius: 20)

    }

    private func optionButton(
        _ title: LocalizedStringKey, meta: String, action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            HStack {
                Text(title)
                    .type(15, .medium)
                    .foregroundStyle(Theme.text)
                Spacer()
                Text(verbatim: meta)
                    .type(12)
                    .monospacedDigit()
                    .foregroundStyle(Theme.text3)
                Image(systemName: "chevron.right")
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(Theme.text3)
            }
            .padding(.vertical, 10)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
    }

    @ViewBuilder
    private func tasksContent(_ bot: Agents.Agent) -> some View {
        let tasks = client.workspace.agents.tasksForBot(bot.id)
        HStack {
            Text("Scheduled runs delivered into this chat.")
                .type(13)
                .foregroundStyle(Theme.text3)
            Spacer()
            Button("New task", action: onNewTask)
                .buttonStyle(BoardButtonStyle(kind: .primary, size: .small))
        }
        if tasks.isEmpty {
            Text("No recurring tasks yet.")
                .type(14)
                .foregroundStyle(Theme.text3)
                .padding(.vertical, 24)
        } else {
            ForEach(Array(tasks.enumerated()), id: \.element.id) { idx, task in
                if idx > 0 { Hairline() }
                ScheduledTaskRow(task: task, onOpenHistory: { onOpenTaskHistory(task.id) })
            }
        }
    }

    @ViewBuilder
    private func watchersContent(_ bot: Agents.Agent) -> some View {
        let watchers = client.workspace.connectors.watchers.filter { $0.botId == bot.id }
        HStack {
            Text("Watchers scoped to this bot filter incoming events and deliver only actionable summaries.")
                .type(13)
                .foregroundStyle(Theme.text3)
            Spacer()
            Button(addingWatcher ? "Cancel" : "Add watcher") {
                if addingWatcher {
                    addingWatcher = false
                    editingWatcherId = nil
                } else {
                    editingWatcherId = nil
                    watcherName = ""
                    watcherSource = .slack
                    watcherEvaluator = "triager"
                    watcherInstructions = ""
                    watcherSummarize = true
                    addingWatcher = true
                }
            }
            .buttonStyle(BoardButtonStyle(kind: .primary, size: .small))
        }

        if addingWatcher {
            VStack(alignment: .leading, spacing: 10) {
                TextField("Name", text: $watcherName)
                    .padding(.horizontal, 12)
                    .frame(minHeight: 38)
                    .modifier(BoardFieldBox(radius: 10, isFocused: false))
                BoardSegmentedControl(
                    label: "Source",
                    options: [
                        Connectors.WatcherSource.slack, .github, .sentry, .webhook,
                    ],
                    selection: watcherSource,
                    title: { Text($0.label) }
                ) { watcherSource = $0 }
                TextField("Evaluator agent", text: $watcherEvaluator)
                    .padding(.horizontal, 12)
                    .frame(minHeight: 38)
                    .modifier(BoardFieldBox(radius: 10, isFocused: false))
                TextField("Evaluation criteria", text: $watcherInstructions, axis: .vertical)
                    .lineLimit(3...6)
                    .padding(10)
                    .modifier(BoardFieldBox(radius: 10, isFocused: false))
                ToggleRow(title: "Summarize digest", isOn: $watcherSummarize)
                Button("Save watcher") {
                    let trimmed = watcherName.trimmingCharacters(in: .whitespacesAndNewlines)
                    guard !trimmed.isEmpty else { return }
                    let existing = editingWatcherId.flatMap { wid in
                        client.workspace.connectors.watchers.first { $0.id == wid }
                    }
                    let cfg = Connectors.WatcherConfig(
                        id: editingWatcherId ?? "",
                        name: trimmed,
                        enabled: existing?.enabled ?? true,
                        source: watcherSource,
                        connector: existing?.connector ?? "",
                        filter: existing?.filter ?? "",
                        events: existing?.events,
                        channels: existing?.channels,
                        debounceSecs: existing?.debounceSecs ?? 30,
                        pollSecs: existing?.pollSecs,
                        provider: existing?.provider ?? bot.provider,
                        model: existing?.model ?? (bot.model ?? ""),
                        effort: existing?.effort ?? "low",
                        routing: existing?.routing ?? .notifyBot,
                        botId: bot.id,
                        evaluatorAgent: watcherEvaluator.trimmingCharacters(
                            in: .whitespacesAndNewlines
                        ),
                        summarize: watcherSummarize,
                        updateActiveAgents: existing?.updateActiveAgents ?? true,
                        targetProject: existing?.targetProject ?? bot.folder,
                        instructions: watcherInstructions
                    )
                    app.perform(.connectors(.upsertWatcher(cfg)))
                    editingWatcherId = nil
                    watcherName = ""
                    watcherInstructions = ""
                    addingWatcher = false
                }
                .buttonStyle(BoardButtonStyle(kind: .primary, size: .small))
            }
            Hairline()
        }

        if watchers.isEmpty {
            Text("No watchers assigned to this bot yet.")
                .type(14)
                .foregroundStyle(Theme.text3)
                .padding(.vertical, 20)
        } else {
            ForEach(Array(watchers.enumerated()), id: \.element.id) { idx, w in
                if idx > 0 { Hairline() }
                VStack(alignment: .leading, spacing: 6) {
                    HStack {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(verbatim: w.name)
                                .type(15, .semibold)
                                .foregroundStyle(Theme.text)
                            Text("\(Int(w.passedCount)) passed · \(Int(w.filteredCount)) filtered")
                                .type(11.5)
                                .monospacedDigit()
                                .foregroundStyle(Theme.text3)
                        }
                        Spacer()
                        Button {
                            editingWatcherId = w.id
                            watcherName = w.name
                            watcherSource = w.source
                            watcherEvaluator = w.evaluatorAgent ?? "triager"
                            watcherInstructions = w.instructions
                            watcherSummarize = w.summarize
                            addingWatcher = true
                        } label: {
                            Image(systemName: "pencil")
                                .font(.system(size: 13))
                                .foregroundStyle(Theme.text3)
                                .frame(width: 28, height: 28)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Configure")
                        Button {
                            app.perform(.connectors(.removeWatcher(id: w.id)))
                        } label: {
                            Image(systemName: "trash")
                                .font(.system(size: 13))
                                .foregroundStyle(Theme.text3)
                                .frame(width: 28, height: 28)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Delete")
                        BoardSwitch(
                            label: "Watcher",
                            isOn: Binding(
                                get: { w.enabled },
                                set: { next in
                                    app.perform(
                                        .connectors(.setWatcherEnabled(id: w.id, enabled: next)))
                                }
                            )
                        )
                    }
                    ForEach(w.recentDecisions.prefix(3)) { dec in
                        HStack(spacing: 8) {
                            Text(dec.passed ? "Passed" : "Filtered")
                                .type(11, .medium)
                                .foregroundStyle(dec.passed ? Theme.green : Theme.text3)
                            Text(verbatim: dec.summary)
                                .type(12.5)
                                .foregroundStyle(Theme.text2)
                                .lineLimit(1)
                        }
                    }
                }
                .padding(.vertical, 6)
            }
        }
    }

    @ViewBuilder
    private func learningContent(_ bot: Agents.Agent) -> some View {
        let memories = bot.bot?.memories ?? []
        let wiki = bot.bot?.wiki ?? []

        BoardSegmentedControl(
            label: "Memories & wiki",
            options: [0, 1],
            selection: learningSubTab,
            title: { idx in
                if idx == 0 {
                    Text("Memories (\(memories.count))")
                } else {
                    Text("Wiki (\(wiki.count))")
                }
            }
        ) { learningSubTab = $0 }

        if learningSubTab == 0 {
            BoardSegmentedControl(
                label: "Category",
                options: [Learning.Category.lesson, .decision, .avoidedMistake],
                selection: memoryCategory,
                title: { cat in
                    switch cat {
                    case .lesson: Text("Lesson")
                    case .decision: Text("Decision")
                    case .avoidedMistake: Text("Avoided mistake")
                    }
                }
            ) { memoryCategory = $0 }

            HStack(spacing: 8) {
                TextField("Add something to remember...", text: $memoryDraft)
                    .padding(.horizontal, 12)
                    .frame(minHeight: 38)
                    .modifier(BoardFieldBox(radius: 10, isFocused: false))
                Button("Add") {
                    let trimmed = memoryDraft.trimmingCharacters(in: .whitespacesAndNewlines)
                    guard !trimmed.isEmpty else { return }
                    memoryDraft = ""
                    app.perform(
                        .agents(
                            .upsertBotMemory(
                                bot: bot.id, id: nil, text: trimmed, source: .owner,
                                category: memoryCategory, fromAgent: nil)))
                }
                .buttonStyle(BoardButtonStyle(kind: .primary, size: .small))
            }

            ForEach(Array(memories.enumerated()), id: \.element.id) { idx, item in
                if idx > 0 { Hairline() }
                if editingMemoryId == item.id {
                    HStack(spacing: 8) {
                        TextField("Add something to remember...", text: $editingMemoryText)
                            .padding(.horizontal, 12)
                            .frame(minHeight: 38)
                            .modifier(BoardFieldBox(radius: 10, isFocused: false))
                        Button("Save") {
                            let trimmed = editingMemoryText.trimmingCharacters(
                                in: .whitespacesAndNewlines
                            )
                            guard !trimmed.isEmpty else { return }
                            editingMemoryId = nil
                            editingMemoryText = ""
                            app.perform(
                                .agents(
                                    .upsertBotMemory(
                                        bot: bot.id, id: item.id, text: trimmed,
                                        source: item.source, category: item.category,
                                        fromAgent: item.fromAgent)))
                        }
                        .buttonStyle(BoardButtonStyle(kind: .primary, size: .small))
                        Button("Cancel") {
                            editingMemoryId = nil
                            editingMemoryText = ""
                        }
                        .buttonStyle(BoardButtonStyle(kind: .ghost, size: .small))
                    }
                    .padding(.vertical, 6)
                } else {
                    HStack(alignment: .top, spacing: 10) {
                        VStack(alignment: .leading, spacing: 3) {
                            Text(verbatim: item.text)
                                .type(14)
                                .foregroundStyle(Theme.text)
                            Group {
                                if let from = item.fromAgent {
                                    Text("Learned from \(from)")
                                } else if item.source == .owner {
                                    Text("Owner")
                                } else {
                                    Text(verbatim: bot.name)
                                }
                            }
                            .type(12)
                            .foregroundStyle(Theme.text3)
                        }
                        Spacer()
                        Button {
                            editingMemoryId = item.id
                            editingMemoryText = item.text
                        } label: {
                            Image(systemName: "pencil")
                                .font(.system(size: 13))
                                .foregroundStyle(Theme.text3)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Edit")
                        Button {
                            app.perform(.agents(.removeBotMemory(bot: bot.id, id: item.id)))
                        } label: {
                            Image(systemName: "trash")
                                .font(.system(size: 13))
                                .foregroundStyle(Theme.text3)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Delete")
                    }
                    .padding(.vertical, 6)
                }
            }
        } else {
            VStack(alignment: .leading, spacing: 8) {
                TextField("Wiki page title...", text: $wikiTitle)
                    .padding(.horizontal, 12)
                    .frame(minHeight: 38)
                    .modifier(BoardFieldBox(radius: 10, isFocused: false))
                TextField("Document durable context...", text: $wikiContent, axis: .vertical)
                    .lineLimit(3...6)
                    .padding(10)
                    .modifier(BoardFieldBox(radius: 10, isFocused: false))
                HStack(spacing: 8) {
                    Button(editingWikiId != nil ? "Save wiki page" : "Add wiki page") {
                        let t = wikiTitle.trimmingCharacters(in: .whitespacesAndNewlines)
                        let c = wikiContent.trimmingCharacters(in: .whitespacesAndNewlines)
                        guard !t.isEmpty, !c.isEmpty else { return }
                        let wid = editingWikiId
                        editingWikiId = nil
                        wikiTitle = ""
                        wikiContent = ""
                        app.perform(
                            .agents(
                                .upsertBotWiki(
                                    bot: bot.id, id: wid, title: t, content: c, updatedBy: nil)))
                    }
                    .buttonStyle(BoardButtonStyle(kind: .primary, size: .small))
                    if editingWikiId != nil {
                        Button("Cancel") {
                            editingWikiId = nil
                            wikiTitle = ""
                            wikiContent = ""
                        }
                        .buttonStyle(BoardButtonStyle(kind: .ghost, size: .small))
                    }
                }
            }

            ForEach(Array(wiki.enumerated()), id: \.element.id) { idx, page in
                if idx > 0 { Hairline() }
                HStack(alignment: .top, spacing: 10) {
                    VStack(alignment: .leading, spacing: 4) {
                        Text(verbatim: page.title)
                            .type(14.5, .semibold)
                            .foregroundStyle(Theme.text)
                        Text(verbatim: page.content)
                            .type(13)
                            .foregroundStyle(Theme.text2)
                    }
                    Spacer()
                    Button {
                        editingWikiId = page.id
                        wikiTitle = page.title
                        wikiContent = page.content
                    } label: {
                        Image(systemName: "pencil")
                            .font(.system(size: 13))
                            .foregroundStyle(Theme.text3)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Edit")
                    Button {
                        app.perform(.agents(.removeBotWiki(bot: bot.id, id: page.id)))
                    } label: {
                        Image(systemName: "trash")
                            .font(.system(size: 13))
                            .foregroundStyle(Theme.text3)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Delete")
                }
                .padding(.vertical, 6)
            }
        }
    }

    @ViewBuilder
    private func rulesContent(_ bot: Agents.Agent) -> some View {
        let overrideLocal = bot.bot?.overrideLocalSetup ?? true
        let binding = Binding(
            get: { rulesDraft ?? bot.bot?.rules ?? "" },
            set: { rulesDraft = $0 }
        )

        ToggleRow(
            title: "Override local setup",
            isOn: Binding(
                get: { overrideLocal },
                set: { next in
                    app.perform(
                        .agents(
                            .setBotRules(
                                id: bot.id,
                                rules: binding.wrappedValue,
                                overrideLocalSetup: next)))
                }
            )
        )
        Text("Ignore local dotfiles and repo instruction files when launching providers.")
            .type(12.5)
            .foregroundStyle(Theme.text3)

        AreaField(label: "Bot rules", text: binding)

        Button("Save changes") {
            app.perform(
                .agents(
                    .setBotRules(id: bot.id, rules: binding.wrappedValue, overrideLocalSetup: nil)))
        }
        .buttonStyle(BoardButtonStyle(kind: .primary, size: .small))
    }
}

// MARK: - Bot Group Detail View (Minimal Header + Options Sheet)

struct BotGroupDetailView: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    let id: String

    @State private var isOptionsOpen = false
    @State private var groupEditor: BotGroupEditorPresentation?
    @State private var taskEditor: TaskEditorPresentation?
    @State private var taskHistory: TaskHistoryPresentation?

    var body: some View {
        let state = client.workspace.agents
        if let group = state.botGroups.first(where: { $0.id == id }) {
            VStack(spacing: 0) {
                groupHeader(group)
                GroupChatBody(group: group)
                    .id(group.id)
            }
            .background(Board.backgroundFull)
            .toolbarVisibility(.hidden, for: .navigationBar)
            .sheet(isPresented: $isOptionsOpen) {
                BotGroupOptionsSheet(
                    groupId: group.id,
                    onEditGroup: {
                        isOptionsOpen = false
                        groupEditor = BotGroupEditorPresentation(group: group)
                    },
                    onNewTask: {
                        isOptionsOpen = false
                        taskEditor = TaskEditorPresentation(
                            target: .group(groupId: group.id, assignees: []), task: nil)
                    },
                    onEditTask: { task in
                        isOptionsOpen = false
                        taskEditor = TaskEditorPresentation(target: task.target, task: task)
                    },
                    onOpenTaskHistory: { taskId in
                        isOptionsOpen = false
                        taskHistory = TaskHistoryPresentation(id: taskId)
                    }
                )
                .preferredColorScheme(client.colorScheme)
            }
            .sheet(item: $groupEditor) { item in
                BotGroupEditorSheet(group: item.group)
                    .preferredColorScheme(client.colorScheme)
            }
            .sheet(item: $taskEditor) { item in
                ScheduledTaskEditorSheet(target: item.target, task: item.task)
                    .preferredColorScheme(client.colorScheme)
            }
            .sheet(item: $taskHistory) { item in
                TaskHistorySheet(taskId: item.id)
                    .preferredColorScheme(client.colorScheme)
            }
        } else {
            VStack(spacing: 14) {
                Text("This group no longer exists.")
                    .type(15)
                    .foregroundStyle(Theme.text3)
                Button("Back to Bots") { app.popToBots() }
                    .buttonStyle(OutlineButtonStyle())
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(Board.backgroundFull)
            .toolbarVisibility(.hidden, for: .navigationBar)
        }
    }

    private func groupHeader(_ group: Agents.Group) -> some View {
        HStack(spacing: 8) {
            Button {
                app.popToBots()
            } label: {
                Image(systemName: "chevron.left")
                    .font(.system(size: 15, weight: .semibold))
                    .foregroundStyle(Theme.text)
                    .frame(width: 38, height: 38)
                    .background(Board.backgroundPrimaryDefault, in: .circle)
                    .overlay {
                        Circle().strokeBorder(Board.borderButtonDefault, lineWidth: 1)
                    }
                    .boardShadow(.xs)
                    .contentShape(.circle)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Back to Bots")

            Button {
                groupEditor = BotGroupEditorPresentation(group: group)
            } label: {
                HStack(spacing: 8) {
                    GroupStack(group: group, size: 22, overlapRatio: 0.44)
                    Text(verbatim: group.name)
                        .type(15, .semibold)
                        .foregroundStyle(Theme.text)
                        .lineLimit(1)
                }
                .padding(.leading, 8)
                .padding(.trailing, 14)
                .frame(height: 38)
                .background(Board.backgroundPrimaryDefault, in: .capsule)
                .overlay {
                    Capsule().strokeBorder(Board.borderButtonDefault, lineWidth: 1)
                }
                .boardShadow(.xs)
            }
            .buttonStyle(.plain)

            Spacer(minLength: 4)

            Button {
                isOptionsOpen = true
            } label: {
                Image(systemName: "ellipsis")
                    .font(.system(size: 16, weight: .semibold))
                    .foregroundStyle(Theme.text)
                    .frame(width: 38, height: 38)
                    .background(Board.backgroundPrimaryDefault, in: .circle)
                    .overlay {
                        Circle().strokeBorder(Board.borderButtonDefault, lineWidth: 1)
                    }
                    .boardShadow(.xs)
                    .contentShape(.circle)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Group options")
        }
        .padding(.horizontal, 14)
        .padding(.top, 10)
        .padding(.bottom, 8)
    }
}

private struct MemberAvatarStatusDot: View {
    let bot: Agents.Agent
    let size: CGFloat

    private var dotColor: Color {
        if bot.isBotPaused { return Board.backgroundQuaternaryHover }
        if bot.status == .failed { return Board.statusDotRed }
        if bot.isActive { return Board.statusDotYellow }
        return Board.statusDotGreen
    }

    var body: some View {
        ChiefAvatar(
            avatar: bot.botAvatar,
            size: size,
            isAnimated: !bot.isBotPaused && bot.isActive
        )
        .frame(width: size, height: size)
        .overlay(alignment: .bottomTrailing) {
            ZStack {
                Circle()
                    .fill(Theme.canvas)
                    .frame(width: 11, height: 11)
                Circle()
                    .fill(dotColor)
                    .frame(width: 8, height: 8)
            }
            .offset(x: 1, y: 1)
            .accessibilityHidden(true)
        }
    }
}

private struct BotGroupOptionsSheet: View {
    enum Section: String, CaseIterable {
        case overview, tasks
    }

    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss

    let groupId: String
    let onEditGroup: () -> Void
    let onNewTask: () -> Void
    let onEditTask: (Agents.ScheduledTask) -> Void
    let onOpenTaskHistory: (String) -> Void

    @State private var section: Section = .overview

    private var group: Agents.Group? {
        client.workspace.agents.botGroups.first { $0.id == groupId }
    }

    var body: some View {
        NavigationStack {
            Group {
                if let group {
                    ScrollView {
                        VStack(alignment: .leading, spacing: 16) {
                            if section == .overview {
                                overviewContent(group)
                            } else {
                                tasksContent(group)
                            }
                        }
                        .padding(16)
                    }
                    .scrollIndicators(.hidden)
                }
            }
            .background(Theme.canvas)
            .navigationTitle(sectionTitle)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    if section != .overview {
                        Button("Back") { section = .overview }
                    }
                }
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Done") { dismiss() }
                }
            }
        }
    }

    private var sectionTitle: LocalizedStringKey {
        switch section {
        case .overview: "Group options"
        case .tasks: "Scheduled tasks"
        }
    }

    @ViewBuilder
    private func overviewContent(_ group: Agents.Group) -> some View {
        let state = client.workspace.agents
        let tasksCount = state.tasksForGroup(group.id).count
        let bots = state.groupMemberBots(group)
        let members = bots.filter { group.matchesChief($0) } + bots.filter { !group.matchesChief($0) }
        let projectMeta = group.project
            .flatMap(BotFormatting.folderTag)
            .map { "#\($0)" } ?? ""

        VStack(alignment: .leading, spacing: 4) {
            Text("GROUP OPTIONS")
                .type(11, .semibold)
                .foregroundStyle(Theme.text3)
                .padding(.bottom, 4)

            optionButton("Scheduled tasks", meta: "\(tasksCount)") { section = .tasks }
            Hairline()
            optionButton("Group settings", meta: projectMeta, action: onEditGroup)
        }

        Hairline()

        VStack(alignment: .leading, spacing: 6) {
            HStack {
                HStack(spacing: 6) {
                    Text("MEMBERS")
                        .type(11, .semibold)
                        .foregroundStyle(Theme.text3)
                    Text(verbatim: "\(members.count)")
                        .type(11, .regular)
                        .foregroundStyle(Theme.text3)
                }
                Spacer()
                Button("Edit", action: onEditGroup)
                    .type(12.5, .medium)
                    .foregroundStyle(Theme.text2)
                    .buttonStyle(.plain)
            }
            .padding(.bottom, 2)

            if members.isEmpty {
                Text("No members yet")
                    .type(13.5)
                    .foregroundStyle(Theme.text3)
                    .padding(.vertical, 8)
            } else {
                ForEach(Array(members.enumerated()), id: \.element.id) { idx, member in
                    if idx > 0 { Hairline() }
                    Button {
                        dismiss()
                        app.show(bot: member.id)
                    } label: {
                        HStack(spacing: 10) {
                            MemberAvatarStatusDot(bot: member, size: 30)
                            VStack(alignment: .leading, spacing: 2) {
                                HStack(spacing: 6) {
                                    Text(verbatim: member.name)
                                        .type(15, .medium)
                                        .foregroundStyle(Theme.text)
                                        .lineLimit(1)
                                    if group.matchesChief(member) {
                                        Text("Supervisor")
                                            .type(10.5, .medium)
                                            .foregroundStyle(Theme.blue)
                                            .padding(.horizontal, 6)
                                            .padding(.vertical, 2)
                                            .background(Theme.chip, in: .rect(cornerRadius: 5))
                                            .fixedSize()
                                    }
                                }
                                if member.isBotPaused {
                                    Text("Paused")
                                        .type(12.5)
                                        .foregroundStyle(Theme.text3)
                                        .lineLimit(1)
                                } else {
                                    let role = member.bot?.role.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                                    let sub = role.isEmpty ? "#\(member.folder)" : role
                                    Text(verbatim: sub)
                                        .type(12.5)
                                        .foregroundStyle(Theme.text3)
                                        .lineLimit(1)
                                }
                            }
                            Spacer(minLength: 4)
                            Image(systemName: "chevron.right")
                                .font(.system(size: 12, weight: .semibold))
                                .foregroundStyle(Theme.text3)
                        }
                        .padding(.vertical, 8)
                        .contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                }
            }
        }

        Hairline()

        HStack(spacing: 10) {
            Button(group.pinned ? "Unpin" : "Pin") {
                app.perform(.agents(.setGroupPinned(id: group.id, pinned: !group.pinned)))
            }
            .buttonStyle(BoardButtonStyle(kind: .secondary, size: .small))
            Spacer(minLength: 0)
            Button("Delete group") {
                dismiss()
                app.perform(.agents(.removeGroup(id: group.id)))
                app.popToBots()
            }
            .buttonStyle(BoardButtonStyle(kind: .danger, size: .small))
        }
    }

    private func optionButton(
        _ title: LocalizedStringKey, meta: String, action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            HStack {
                Text(title)
                    .type(15, .medium)
                    .foregroundStyle(Theme.text)
                    .lineLimit(1)
                Spacer(minLength: 8)
                if !meta.isEmpty {
                    Text(verbatim: meta)
                        .type(13)
                        .foregroundStyle(Theme.text3)
                        .lineLimit(1)
                }
                Image(systemName: "chevron.right")
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(Theme.text3)
            }
            .padding(.vertical, 10)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
    }

    @ViewBuilder
    private func tasksContent(_ group: Agents.Group) -> some View {
        let tasks = client.workspace.agents.tasksForGroup(group.id)
        HStack(alignment: .top, spacing: 10) {
            Text("Each task runs in the group chat and can be assigned to one bot or everyone.")
                .type(13)
                .foregroundStyle(Theme.text3)
            Spacer()
            Button("New task", action: onNewTask)
                .buttonStyle(BoardButtonStyle(kind: .primary, size: .small))
        }
        if tasks.isEmpty {
            Text("No recurring tasks yet.")
                .type(14)
                .foregroundStyle(Theme.text3)
                .padding(.vertical, 24)
        } else {
            ForEach(Array(tasks.enumerated()), id: \.element.id) { idx, task in
                if idx > 0 { Hairline() }
                ScheduledTaskRow(
                    task: task,
                    onOpenHistory: { onOpenTaskHistory(task.id) },
                    onEdit: { onEditTask(task) }
                )
                .padding(.horizontal, -16)
            }
        }
    }
}

// MARK: - Shared Rows & Composer

struct ScheduledRunNoticePill: View {
    let notice: Agents.ScheduledRunNotice
    let isGroup: Bool

    var body: some View {
        let color: Color =
            switch notice.status {
            case .done: Theme.green
            case .failed: Theme.red
            case .running: Theme.amber
            }
        HStack {
            Spacer()
            HStack(spacing: 6) {
                Image(systemName: "clock")
                    .font(.system(size: 11))
                    .foregroundStyle(Theme.text3)
                Text(isGroup ? "Group task" : "Scheduled task")
                    .type(11.5, .medium)
                    .foregroundStyle(Theme.text2)
                Text(verbatim: "·")
                    .foregroundStyle(Theme.text3)
                Text(notice.taskName)
                    .type(11.5, .semibold)
                    .foregroundStyle(Theme.text)
                    .lineLimit(1)
                Image(
                    systemName: notice.status == .failed
                        ? "xmark"
                        : (notice.status == .running ? "clock" : "checkmark")
                )
                .font(.system(size: 10, weight: .bold))
                .foregroundStyle(color)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 5)
            .background(Theme.chip, in: .rect(cornerRadius: 9))
            Spacer()
        }
    }
}

struct AgentCompletionNoticePill: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    let notice: Agents.AgentCompletionNotice

    private var lang: String {
        let synced = client.workspace.settings.general.language
        return synced.isEmpty ? app.language : synced
    }

    private var taskLine: String {
        notice.task
            .split(whereSeparator: \.isNewline)
            .map { $0.trimmingCharacters(in: .whitespaces) }
            .first(where: { !$0.isEmpty }) ?? ""
    }

    private var folderClean: String {
        notice.folder.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private var statusText: String {
        switch notice.status {
        case .done: lang == "es" ? "Completado" : "Completed"
        case .failed: lang == "es" ? "Fallido" : "Failed"
        case .running: lang == "es" ? "En curso" : "Running"
        }
    }

    private var statusColor: Color {
        switch notice.status {
        case .done: Theme.green
        case .failed: Theme.red
        case .running: Theme.amber
        }
    }

    private var statusSymbol: String {
        switch notice.status {
        case .failed: "xmark"
        case .running: "clock"
        case .done: "checkmark"
        }
    }

    private var accessibilitySummary: String {
        var parts: [String] = [
            lang == "es" ? "Agente terminado" : "Agent finished",
            notice.agentName,
        ]
        if !folderClean.isEmpty {
            parts.append("#\(folderClean)")
        }
        if !taskLine.isEmpty {
            parts.append(taskLine)
        }
        if let pr = notice.prNumber {
            parts.append("PR #\(pr)")
        }
        if let ms = notice.durationMs {
            parts.append(Self.formatDuration(ms))
        }
        parts.append(statusText)
        return parts.joined(separator: ", ")
    }

    private static func formatDuration(_ ms: Int) -> String {
        let secs = max(0, ms) / 1000
        if secs == 0 { return "<1s" }
        let hours = secs / 3600
        let mins = (secs % 3600) / 60
        let remSecs = secs % 60
        if hours > 0 {
            return String(format: "%dh %02dm", hours, mins)
        } else if mins > 0 {
            return String(format: "%dm %02ds", mins, remSecs)
        } else {
            return "\(remSecs)s"
        }
    }

    private var dot: some View {
        Text(verbatim: "·")
            .type(11.5)
            .foregroundStyle(Theme.text3)
            .fixedSize()
            .accessibilityHidden(true)
    }

    @ViewBuilder
    private func pillContent(showFolder: Bool, showTask: Bool) -> some View {
        HStack(spacing: 5) {
            Text("Agent finished")
                .type(11.5, .medium)
                .foregroundStyle(Theme.text2)
                .fixedSize()
            dot
            Text(verbatim: notice.agentName)
                .type(11.5, .semibold)
                .foregroundStyle(Theme.text)
                .lineLimit(1)
                .layoutPriority(2)
            if showFolder && !folderClean.isEmpty {
                dot
                Text(verbatim: "#\(folderClean)")
                    .type(11)
                    .foregroundStyle(Theme.text2)
                    .lineLimit(1)
                    .layoutPriority(1)
            }
            if showTask && !taskLine.isEmpty {
                dot
                Text(verbatim: taskLine)
                    .type(11.5)
                    .foregroundStyle(Theme.text2)
                    .lineLimit(1)
            }
            if let pr = notice.prNumber {
                dot
                Text(verbatim: "PR #\(pr)")
                    .type(11, .medium)
                    .foregroundStyle(Theme.text)
                    .fixedSize()
            }
            if let ms = notice.durationMs {
                dot
                Text(verbatim: Self.formatDuration(ms))
                    .type(11)
                    .foregroundStyle(Theme.text2)
                    .fixedSize()
            }
            dot
            Image(systemName: statusSymbol)
                .font(.system(size: 10, weight: .bold))
                .foregroundStyle(statusColor)
                .fixedSize()
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 5)
        .background(Theme.chip, in: .rect(cornerRadius: 9))
    }

    var body: some View {
        HStack {
            Spacer(minLength: 0)
            ViewThatFits(in: .horizontal) {
                pillContent(showFolder: true, showTask: true)
                pillContent(showFolder: true, showTask: false)
                pillContent(showFolder: false, showTask: false)
            }
            Spacer(minLength: 0)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(accessibilitySummary)
    }
}

private struct ScheduledTaskRow: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @Environment(\.frozenNow) private var frozenNow
    let task: Agents.ScheduledTask
    let onOpenHistory: () -> Void
    var onEdit: (() -> Void)? = nil

    private var lang: String {
        let synced = client.workspace.settings.general.language
        return synced.isEmpty ? app.language : synced
    }

    var body: some View {
        HStack(alignment: .top, spacing: 11) {
            Image(systemName: "repeat")
                .font(.system(size: 14, weight: .medium))
                .foregroundStyle(Theme.text2)
                .frame(width: 30, height: 30)
                .background(Theme.chip, in: .rect(cornerRadius: 9))

            VStack(alignment: .leading, spacing: 4) {
                Text(verbatim: task.name)
                    .type(14.5, .semibold)
                    .foregroundStyle(Theme.text)
                    .lineLimit(1)
                Text(verbatim: BotScheduleFormatter.summary(task.schedule, lang: lang))
                    .type(12)
                    .foregroundStyle(Theme.text2)
                    .lineLimit(1)
                Text(verbatim: task.prompt)
                    .type(13)
                    .foregroundStyle(Theme.text3)
                    .lineLimit(2)
                Flow(spacing: 8) {
                    Button {
                        app.perform(
                            .agents(.runScheduledTaskNow(id: task.id)), done: "Task started")
                    } label: {
                        Label("Run now", systemImage: "play.fill")
                            .type(12, .medium)
                            .foregroundStyle(Theme.text2)
                            .padding(.horizontal, 8)
                            .padding(.vertical, 4)
                            .background(Theme.hover, in: .rect(cornerRadius: 7))
                    }
                    .buttonStyle(.plain)

                    if let onEdit {
                        Button(action: onEdit) {
                            Label("Edit", systemImage: "pencil")
                                .type(12, .medium)
                                .foregroundStyle(Theme.text2)
                                .padding(.horizontal, 8)
                                .padding(.vertical, 4)
                                .background(Theme.hover, in: .rect(cornerRadius: 7))
                        }
                        .buttonStyle(.plain)
                    }

                    if task.enabled {
                        let nowMs = frozenNow ?? Int(Date().timeIntervalSince1970 * 1000)
                        if let nextTs = task.nextRunAt ?? task.schedule.nextRunAt(afterMs: nowMs) {
                            HStack(spacing: 4) {
                                Text("Next:")
                                    .type(12)
                                    .foregroundStyle(Theme.text3)
                                Text(
                                    verbatim: BotScheduleFormatter.relativeNext(
                                        nextAt: nextTs,
                                        nowMs: nowMs,
                                        schedule: task.schedule,
                                        lang: lang)
                                )
                                .type(12, .medium)
                                .foregroundStyle(Theme.text2)
                                .lineLimit(1)
                            }
                        }
                    }

                    if let last = task.runs.first {
                        Text(
                            last.status == .done
                                ? LocalizedStringKey("Completed")
                                : (last.status == .failed
                                    ? LocalizedStringKey("Failed")
                                    : LocalizedStringKey("Running"))
                        )
                        .type(12)
                        .foregroundStyle(last.status == .done ? Theme.green : Theme.text3)
                    }
                }
                .padding(.top, 2)
            }
            .opacity(task.enabled ? 1 : 0.65)
            Spacer(minLength: 4)
            BoardSwitch(
                label: "Scheduled task",
                isOn: Binding(
                    get: { task.enabled },
                    set: { next in
                        app.perform(
                            .agents(.setScheduledTaskEnabled(id: task.id, enabled: next)))
                    }
                )
            )
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .contentShape(.rect)
        .onTapGesture(perform: onOpenHistory)
    }
}

// MARK: - Bot Editor Sheet (Reference Create New Bot + Advanced Options)

struct BotEditorSheet: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    @Environment(\.frozenNow) private var frozenNow

    let bot: Agents.Agent?

    @State private var name: String
    @State private var role: String
    @State private var folder: String
    @State private var provider: String
    @State private var model: String
    @State private var effort: String
    @State private var avatar: Settings.Avatar
    @State private var soul: String
    @State private var instructions: String
    @State private var notifications: Bool
    @State private var showMoreOptions: Bool
    @State private var isProviderOpen = false
    @State private var didSeedDefaults = false

    init(bot: Agents.Agent?) {
        self.bot = bot
        _name = State(initialValue: bot?.name ?? "")
        _role = State(initialValue: bot?.bot?.role ?? "")
        _folder = State(initialValue: bot?.folder ?? "")
        _provider = State(initialValue: Providers.canonicalId(bot?.provider ?? "anthropic"))
        _model = State(initialValue: bot?.model ?? "")
        _effort = State(initialValue: bot?.effort ?? "medium")
        _avatar = State(
            initialValue: bot?.botAvatar
                ?? Settings.Avatar(expression: "neutral", shape: "cloud", color: "#f97316"))
        _soul = State(initialValue: bot?.bot?.soul ?? "")
        _instructions = State(initialValue: bot?.bot?.instructions ?? "")
        _notifications = State(initialValue: bot?.bot?.notifications ?? true)
        _showMoreOptions = State(initialValue: bot != nil)
    }

    var body: some View {
        let projects = client.workspace.settings.projects.map(\.id)
        let providerInfo = client.workspace.providers.providers.first {
            Providers.canonicalId($0.id) == Providers.canonicalId(provider)
        }
        let modelDisplay =
            model.isEmpty
            ? nil
            : Providers.modelDisplay(for: model, provider: providerInfo)

        VStack(spacing: 0) {
            HStack(spacing: 12) {
                BoardCloseButton(size: .sm, label: "Close") { dismiss() }
                Text(bot == nil ? "Create New Bot" : "Edit bot")
                    .type(17, .semibold)
                    .foregroundStyle(Theme.text)
                Spacer()
            }
            .padding(.top, 18)
            .padding(.horizontal, 18)
            .padding(.bottom, 8)

            ScrollView {
                VStack(spacing: 22) {
                    BotAvatar(
                        avatar: avatar,
                        size: 118,
                        isAnimated: frozenNow == nil,
                        isSleeping: false
                    )
                    .padding(.top, 10)

                    TextField("Bot name", text: $name)
                        .multilineTextAlignment(.center)
                        .type(17, .semibold)
                        .foregroundStyle(Theme.text)
                        .padding(.horizontal, 16)
                        .frame(height: 50)
                        .background(
                            Board.backgroundTertiaryDefault,
                            in: RoundedRectangle(cornerRadius: 16, style: .continuous)
                        )

                    BotShapeGrid(avatar: $avatar)
                    BotColorSwatchGrid(avatar: $avatar)

                    VStack(alignment: .leading, spacing: 14) {
                        Button {
                            withAnimation(.easeOut(duration: 0.18)) {
                                showMoreOptions.toggle()
                            }
                        } label: {
                            HStack(spacing: 6) {
                                Text("More options")
                                    .type(14, .medium)
                                    .foregroundStyle(Theme.text2)
                                Spacer()
                                Image(systemName: "chevron.right")
                                    .font(.system(size: 12, weight: .semibold))
                                    .rotationEffect(.degrees(showMoreOptions ? 90 : 0))
                                    .foregroundStyle(Theme.text3)
                            }
                            .padding(.vertical, 8)
                            .contentShape(.rect)
                        }
                        .buttonStyle(.plain)

                        if showMoreOptions {
                            VStack(alignment: .leading, spacing: 14) {
                                VStack(alignment: .leading, spacing: 6) {
                                    FieldLabel(text: "Expression")
                                    BotExpressionStrip(avatar: $avatar)
                                }

                                LineField(label: "Role", text: $role)

                                VStack(alignment: .leading, spacing: 6) {
                                    FieldLabel(text: "Provider and model")
                                    ProviderTriggerButton(
                                        providerId: provider,
                                        modelName: modelDisplay?.name ?? "",
                                        subProvider: modelDisplay?.subProvider,
                                        fullModelName: modelDisplay?.full,
                                        effort: effort,
                                        style: .field,
                                        isOpen: isProviderOpen
                                    ) {
                                        isProviderOpen = true
                                    }
                                }

                                AreaField(label: "Soul", text: $soul)
                                AreaField(label: "Instructions", text: $instructions)

                                if !projects.isEmpty {
                                    ChoiceField(
                                        label: "Project folder",
                                        options: projects,
                                        selection: Binding(
                                            get: { folder.isEmpty ? (projects.first ?? "") : folder },
                                            set: { folder = $0 }
                                        ),
                                        displayName: { "#\($0)" },
                                        leading: { _ in EmptyView() }
                                    )
                                }

                                HStack {
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text("Notifications")
                                            .type(14, .medium)
                                            .foregroundStyle(Theme.text)
                                        Text("Notify when recurring tasks finish.")
                                            .type(12)
                                            .foregroundStyle(Theme.text3)
                                    }
                                    Spacer()
                                    BoardSwitch(label: "Notifications", isOn: $notifications)
                                }
                            }
                            .transition(.opacity)
                        }
                    }
                }
                .padding(.horizontal, 20)
                .padding(.bottom, 20)
            }
            .scrollIndicators(.hidden)
            .scrollDismissesKeyboard(.interactively)

            Button {
                save(defaultFolder: projects.first ?? "general")
            } label: {
                Text(bot == nil ? "Create" : "Save changes")
                    .type(16, .semibold)
                    .foregroundStyle(Board.backgroundFull)
                    .frame(maxWidth: .infinity)
                    .frame(height: 52)
                    .background(Theme.text, in: .capsule)
            }
            .buttonStyle(.plain)
            .padding(.horizontal, 20)
            .padding(.top, 8)
            .padding(.bottom, 16)
        }
        .background(Board.backgroundFull)
        .onAppear {
            guard bot == nil, !didSeedDefaults else { return }
            didSeedDefaults = true
            let chief = client.workspace.settings.chief
            let defaultProvider = Providers.canonicalId(
                chief.provider.isEmpty ? "anthropic" : chief.provider)
            provider = defaultProvider
            model = client.workspace.settings.providerConfig(for: defaultProvider)?.defaultModel ?? ""
            effort = chief.effort.isEmpty ? "medium" : chief.effort
        }
        .sheet(isPresented: $isProviderOpen) {
            ProviderPickerSheet(
                providers: client.workspace.providers.deduplicated,
                selectedProvider: provider,
                selectedModel: model,
                selectedEffort: effort,
                onSelectProvider: { next in
                    provider = next
                    model =
                        client.workspace.settings.providers
                        .first { Providers.canonicalId($0.id) == next }?.defaultModel ?? ""
                },
                onSelectModel: { nextProv, nextModel in
                    provider = nextProv
                    model = nextModel
                },
                onSelectEffort: { nextEffort in
                    effort = nextEffort
                }
            )
            .preferredColorScheme(client.colorScheme)
        }
        .presentationDetents([.large])
        .presentationDragIndicator(.hidden)
        .presentationCornerRadius(28)
        .presentationBackground(Board.backgroundFull)
    }

    private func save(defaultFolder: String) {
        let trimmedName = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedName.isEmpty else {
            app.notify("Give the bot a name")
            return
        }
        let targetFolder = folder.trimmingCharacters(in: .whitespacesAndNewlines)
        let input = Agents.BotInput(
            id: bot?.id,
            name: trimmedName,
            role: role.trimmingCharacters(in: .whitespacesAndNewlines),
            folder: targetFolder.isEmpty ? defaultFolder : targetFolder,
            provider: provider,
            model: model.isEmpty ? nil : model,
            effort: effort.isEmpty ? nil : effort,
            shape: avatar.shape,
            color: avatar.color,
            expression: avatar.expression,
            soul: soul.trimmingCharacters(in: .whitespacesAndNewlines),
            instructions: instructions.trimmingCharacters(in: .whitespacesAndNewlines),
            notifications: notifications,
            paused: nil
        )
        Task {
            if await app.attempt(.agents(.upsertBot(input)), done: "Bot saved") {
                dismiss()
            }
        }
    }
}

// MARK: - Bot Group Editor Sheet

struct BotGroupEditorSheet: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss

    let group: Agents.Group?

    @State private var name: String
    @State private var folder: String
    @State private var members: Set<String>
    @State private var supervisor: String
    @State private var rules: String
    @State private var notifications: Bool

    init(group: Agents.Group?) {
        self.group = group
        _name = State(initialValue: group?.name ?? "")
        _folder = State(initialValue: group?.project ?? "")
        _members = State(initialValue: Set(group?.members ?? []))
        _supervisor = State(initialValue: group?.chief ?? "")
        _rules = State(initialValue: group?.rules ?? "")
        _notifications = State(initialValue: group?.notifications ?? true)
    }

    var body: some View {
        let bots = client.workspace.agents.bots
        let projects = client.workspace.settings.projects.map(\.id)
        let memberBots = bots.filter { members.contains($0.id) }

        VStack(spacing: 0) {
            HStack {
                Text(group == nil ? "New bot group" : "Edit bot group")
                    .type(20, .bold)
                    .foregroundStyle(Theme.text)
                Spacer()
                BoardCloseButton(size: .sm, label: "Close") { dismiss() }
            }
            .padding(.top, 18)
            .padding(.horizontal, 18)
            .padding(.bottom, 8)

            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    LineField(label: "Name", text: $name)
                    if !projects.isEmpty {
                        ChoiceField(
                            label: "Project folder",
                            options: [""] + projects,
                            selection: $folder,
                            displayName: { $0.isEmpty ? "None" : "#\($0)" },
                            leading: { _ in EmptyView() }
                        )
                    }

                    Text("Bots in this group")
                        .type(14, .semibold)
                        .foregroundStyle(Theme.text2)
                    VStack(spacing: 4) {
                        ForEach(bots) { bot in
                            let on = members.contains(bot.id)
                            Button {
                                if on {
                                    members.remove(bot.id)
                                    if supervisor == bot.id { supervisor = "" }
                                } else {
                                    members.insert(bot.id)
                                }
                            } label: {
                                HStack(spacing: 10) {
                                    ChiefAvatar(avatar: bot.botAvatar, size: 26)
                                    VStack(alignment: .leading, spacing: 1) {
                                        Text(verbatim: bot.name)
                                            .type(14.5, .semibold)
                                            .foregroundStyle(Theme.text)
                                        let detail = BotFormatting.memberSubtitle(
                                            role: bot.bot?.role, folder: bot.folder)
                                        if !detail.isEmpty {
                                            Text(verbatim: detail)
                                                .type(12)
                                                .foregroundStyle(Theme.text3)
                                                .lineLimit(1)
                                        }
                                    }
                                    Spacer()
                                    if on {
                                        Icon("check", 15).foregroundStyle(Theme.blue)
                                    }
                                }
                                .padding(.horizontal, 10)
                                .frame(minHeight: 46)
                                .background(on ? Theme.selected : .clear, in: .rect(cornerRadius: 10))
                            }
                            .buttonStyle(.plain)
                        }
                    }

                    AreaField(label: "Group rules", text: $rules)

                    ChoiceField(
                        label: "Supervisor",
                        options: [""] + memberBots.map(\.id),
                        selection: $supervisor,
                        displayName: { id in
                            if id.isEmpty { return "None" }
                            return memberBots.first(where: { $0.id == id })?.name ?? id
                        },
                        leading: { _ in EmptyView() }
                    )

                    HStack {
                        Text("Notifications")
                            .type(14, .medium)
                            .foregroundStyle(Theme.text)
                        Spacer()
                        BoardSwitch(label: "Notifications", isOn: $notifications)
                    }

                    HStack(spacing: 10) {
                        Spacer()
                        Button("Cancel") { dismiss() }
                            .buttonStyle(BoardButtonStyle(kind: .secondary, size: .medium))
                        Button(group == nil ? "Create group" : "Save changes", action: save)
                            .buttonStyle(BoardButtonStyle(kind: .primary, size: .medium))
                    }
                    .padding(.top, 8)
                }
                .padding(.horizontal, 18)
                .padding(.bottom, 28)
            }
            .scrollIndicators(.hidden)
            .scrollDismissesKeyboard(.interactively)
        }
        .background(Board.backgroundFull)
        .presentationDetents([.large])
        .presentationDragIndicator(.visible)
        .presentationCornerRadius(24)
        .presentationBackground(Board.backgroundFull)
    }

    private func save() {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            app.notify("Choose a group name")
            return
        }
        guard !members.isEmpty else {
            app.notify("Select at least one bot")
            return
        }
        let sup = supervisor.isEmpty || !members.contains(supervisor) ? nil : supervisor
        let proj = folder.isEmpty ? nil : folder
        Task {
            if await app.attempt(
                .agents(
                    .upsertGroup(
                        id: group?.id, name: trimmed,
                        rules: rules.trimmingCharacters(in: .whitespacesAndNewlines),
                        project: proj, members: members.sorted(), chief: sup,
                        isBotGroup: true, notifications: notifications)),
                done: "Group saved")
            {
                dismiss()
            }
        }
    }
}

// MARK: - Scheduled Task Editor Sheet

struct ScheduledTaskEditorSheet: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    @Environment(\.frozenNow) private var frozenNow

    let target: Agents.TaskTarget
    let task: Agents.ScheduledTask?

    private var lang: String {
        let synced = client.workspace.settings.general.language
        return synced.isEmpty ? app.language : synced
    }

    @State private var name: String
    @State private var prompt: String
    @State private var preset: Agents.SchedulePreset
    @State private var days: Set<Int>
    @State private var calendarYear: Int?
    @State private var calendarMonth: Int?
    @State private var hour: Int
    @State private var minute: Int
    @State private var intervalHours: Int?
    @State private var windowStartHour: Int?
    @State private var windowEndHour: Int?
    @State private var timezone: String
    @State private var notify: Bool
    @State private var assignees: Set<String>

    init(target: Agents.TaskTarget, task: Agents.ScheduledTask?) {
        self.target = target
        self.task = task
        let initialPreset = task?.schedule.preset ?? .weekdays
        let initialDays: Set<Int> =
            if let schedule = task?.schedule {
                initialPreset == .monthly
                    ? Set(schedule.normalizedMonthlyDays)
                    : Set(schedule.days.filter { (0...6).contains($0) })
            } else {
                [0, 1, 2, 3, 4]
            }
        _name = State(initialValue: task?.name ?? "")
        _prompt = State(initialValue: task?.prompt ?? "")
        _preset = State(initialValue: initialPreset)
        _days = State(initialValue: initialDays)
        _hour = State(initialValue: task?.schedule.hour ?? 9)
        _minute = State(initialValue: task?.schedule.minute ?? 0)
        _intervalHours = State(initialValue: task?.schedule.intervalHours)
        _windowStartHour = State(initialValue: task?.schedule.windowStartHour)
        _windowEndHour = State(initialValue: task?.schedule.windowEndHour)
        _timezone = State(initialValue: task?.schedule.timezone ?? "CDMX")
        _notify = State(initialValue: task?.notify ?? true)
        if case .group(_, let list) = (task?.target ?? target) {
            _assignees = State(initialValue: Set(list))
        } else {
            _assignees = State(initialValue: [])
        }
    }

    var body: some View {
        let presets: [Agents.SchedulePreset] = [.daily, .weekdays, .weekly, .monthly, .custom]
        let nowMs = frozenNow ?? Int(Date().timeIntervalSince1970 * 1000)
        let groupMembers: [Agents.Agent] = {
            guard case .group(let groupId, _) = target,
                let grp = client.workspace.agents.botGroups.first(where: { $0.id == groupId })
            else { return [] }
            return grp.members.compactMap { mid in
                client.workspace.agents.bots.first {
                    $0.id == mid || $0.name.compare(mid, options: .caseInsensitive) == .orderedSame
                }
            }
        }()

        VStack(spacing: 0) {
            HStack {
                Text(task == nil ? "New recurring task" : "Edit recurring task")
                    .type(20, .bold)
                    .foregroundStyle(Theme.text)
                Spacer()
                BoardCloseButton(size: .sm, label: "Close") { dismiss() }
            }
            .padding(.top, 18)
            .padding(.horizontal, 18)
            .padding(.bottom, 8)

            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    LineField(label: "Name", text: $name)

                    if !groupMembers.isEmpty {
                        VStack(alignment: .leading, spacing: 6) {
                            FieldLabel(text: "Assigned to")
                            Flow(spacing: 6) {
                                let allOn = assignees.isEmpty
                                Button {
                                    assignees.removeAll()
                                } label: {
                                    Text("Everyone")
                                        .type(12.5, .medium)
                                        .foregroundStyle(allOn ? Theme.panel : Theme.text2)
                                        .padding(.horizontal, 10)
                                        .frame(height: 28)
                                        .background(
                                            allOn ? Theme.text : Theme.chip,
                                            in: .rect(cornerRadius: 8))
                                }
                                .buttonStyle(.plain)

                                ForEach(groupMembers) { bot in
                                    let on = assignees.contains(bot.id)
                                    Button {
                                        if on { assignees.remove(bot.id) } else { assignees.insert(bot.id) }
                                    } label: {
                                        HStack(spacing: 5) {
                                            ChiefAvatar(avatar: bot.botAvatar, size: 16)
                                            Text(bot.name)
                                                .type(12.5, .medium)
                                                .foregroundStyle(on ? Theme.text : Theme.text2)
                                        }
                                        .padding(.horizontal, 8)
                                        .frame(height: 28)
                                        .background(
                                            on ? Theme.selected : Theme.chip,
                                            in: .rect(cornerRadius: 8))
                                    }
                                    .buttonStyle(.plain)
                                    .accessibilityAddTraits(on ? .isSelected : [])
                                }
                            }
                        }
                    }

                    AreaField(label: "Prompt", text: $prompt)

                    VStack(alignment: .leading, spacing: 6) {
                        FieldLabel(text: "Repeat")
                        Flow(spacing: 6) {
                            ForEach(presets, id: \.self) { item in
                                let on = preset == item
                                Button {
                                    let prevPreset = preset
                                    preset = item
                                    if item != .custom {
                                        intervalHours = nil
                                        windowStartHour = nil
                                        windowEndHour = nil
                                    }
                                    switch item {
                                    case .daily: days = [0, 1, 2, 3, 4, 5, 6]
                                    case .weekdays: days = [0, 1, 2, 3, 4]
                                    case .weekly: days = [0]
                                    case .monthly:
                                        if prevPreset != .monthly || days.isEmpty {
                                            days = [1]
                                        }
                                    case .custom:
                                        if prevPreset == .monthly {
                                            days = [0, 1, 2, 3, 4]
                                        } else {
                                            days = Set(days.filter { (0...6).contains($0) })
                                        }
                                    }
                                } label: {
                                    Text(BotScheduleFormatter.presetTitle(item))
                                        .type(12.5, .medium)
                                        .foregroundStyle(on ? Theme.panel : Theme.text2)
                                        .padding(.horizontal, 10)
                                        .frame(height: 28)
                                        .background(
                                            on ? Theme.text : Theme.chip,
                                            in: .rect(cornerRadius: 8))
                                }
                                .buttonStyle(.plain)
                            }
                        }
                    }

                    if preset == .monthly {
                        let nowParts = Agents.TaskSchedule.localParts(
                            atMs: nowMs, timezone: timezone)
                        let viewYear = calendarYear ?? nowParts.year
                        let viewMonth = calendarMonth ?? nowParts.month
                        let lastDay = Agents.TaskSchedule.daysInMonth(
                            year: viewYear, month: viewMonth)
                        let selectedMonthly = days.filter { (1...31).contains($0) }.sorted()
                        let selectedInMonth = Set(days.filter { $0 >= 1 && $0 <= lastDay })
                        let clampedInMonth: Set<Int> =
                            (days.contains { $0 > lastDay } && !selectedInMonth.contains(lastDay))
                            ? [lastDay] : []

                        VStack(alignment: .leading, spacing: 8) {
                            HStack {
                                FieldLabel(text: "Days of month")
                                Spacer()
                                if !selectedMonthly.isEmpty {
                                    Text(
                                        verbatim: BotScheduleFormatter.monthlyDaysSummary(
                                            selectedMonthly, maxShown: 6)
                                    )
                                    .type(12)
                                    .foregroundStyle(Theme.text3)
                                    .lineLimit(1)
                                }
                            }
                            BoardDateCalendar(
                                year: viewYear,
                                month: viewMonth,
                                lang: lang,
                                selectedDays: selectedInMonth,
                                clampedDays: clampedInMonth,
                                today: (nowParts.year, nowParts.month, nowParts.day),
                                showToday: true,
                                fullWidth: true,
                                onPrevMonth: {
                                    let next = BoardDateCalendar.shiftMonth(
                                        year: viewYear, month: viewMonth, delta: -1)
                                    calendarYear = next.year
                                    calendarMonth = next.month
                                },
                                onNextMonth: {
                                    let next = BoardDateCalendar.shiftMonth(
                                        year: viewYear, month: viewMonth, delta: 1)
                                    calendarYear = next.year
                                    calendarMonth = next.month
                                },
                                onToggleDay: { day in
                                    if days.contains(day) {
                                        days.remove(day)
                                    } else {
                                        days.insert(day)
                                    }
                                }
                            )
                            if lastDay < 31 {
                                Flow(spacing: 6) {
                                    Text("Longer months:")
                                        .type(11.5)
                                        .foregroundStyle(Theme.text3)
                                        .frame(height: 32)
                                    ForEach((lastDay + 1)...31, id: \.self) { day in
                                        let on = days.contains(day)
                                        Button {
                                            if on { days.remove(day) } else { days.insert(day) }
                                        } label: {
                                            Text(verbatim: "\(day)")
                                                .boardFont(.bodyMedium)
                                                .monospacedDigit()
                                                .foregroundStyle(Board.textPrimary)
                                                .frame(width: 32, height: 32)
                                                .background(
                                                    on
                                                        ? Board.dateRangeEdgeBackground
                                                        : Board.backgroundSecondaryDefault,
                                                    in: RoundedRectangle(
                                                        cornerRadius: 8, style: .continuous))
                                        }
                                        .buttonStyle(.plain)
                                        .accessibilityAddTraits(on ? .isSelected : [])
                                    }
                                }
                            }
                            Text("Days 29–31 run on the last day of shorter months.")
                                .type(11.5)
                                .foregroundStyle(Theme.text3)
                        }
                    } else {
                        VStack(alignment: .leading, spacing: 6) {
                            FieldLabel(text: "Days")
                            HStack(spacing: 6) {
                                ForEach(0..<7, id: \.self) { idx in
                                    let on = days.contains(idx)
                                    Button {
                                        if on { days.remove(idx) } else { days.insert(idx) }
                                    } label: {
                                        Text(BotScheduleFormatter.dayLetter(idx, lang: lang))
                                            .type(12.5, .medium)
                                            .foregroundStyle(on ? Theme.text : Theme.text3)
                                            .frame(width: 32, height: 30)
                                            .background(
                                                on ? Theme.selected : Theme.chip,
                                                in: .rect(cornerRadius: 8))
                                    }
                                    .buttonStyle(.plain)
                                    .accessibilityAddTraits(on ? .isSelected : [])
                                }
                            }
                        }
                    }

                    HStack(spacing: 10) {
                        ChoiceField(
                            label: "Time",
                            options: (0..<24).map(String.init),
                            selection: Binding(
                                get: { String(hour) },
                                set: { hour = Int($0) ?? 9 }
                            ),
                            displayName: { String(format: "%@:%02d", $0, minute) },
                            leading: { _ in EmptyView() }
                        )
                        let baseTimezones = [
                            "CDMX", "America/Mexico_City", "America/New_York",
                            "America/Los_Angeles", "Europe/Madrid", "UTC",
                        ]
                        let tzOptions =
                            (!timezone.isEmpty && !baseTimezones.contains(timezone))
                            ? [timezone] + baseTimezones
                            : baseTimezones
                        ChoiceField(
                            label: "Timezone",
                            options: tzOptions,
                            selection: $timezone,
                            leading: { _ in EmptyView() }
                        )
                    }

                    let previewSchedule = Agents.TaskSchedule(
                        preset: preset,
                        days: preset == .monthly
                            ? days.filter { (1...31).contains($0) }.sorted()
                            : days.filter { (0...6).contains($0) }.sorted(),
                        hour: hour,
                        minute: minute,
                        intervalHours: preset == .custom ? intervalHours : nil,
                        windowStartHour: preset == .custom ? windowStartHour : nil,
                        windowEndHour: preset == .custom ? windowEndHour : nil,
                        timezone: timezone
                    )
                    HStack(spacing: 8) {
                        Image(systemName: "clock")
                            .font(.system(size: 13))
                            .foregroundStyle(Theme.text3)
                        if preset == .monthly && previewSchedule.days.isEmpty {
                            Text("Pick at least one day")
                                .type(12.5, .medium)
                                .foregroundStyle(Theme.text3)
                        } else if let nextTs = previewSchedule.nextRunAt(afterMs: nowMs) {
                            HStack(spacing: 4) {
                                Text("Next:")
                                    .type(12.5, .medium)
                                    .foregroundStyle(Theme.text3)
                                Text(
                                    verbatim:
                                        "\(BotScheduleFormatter.relativeNext(nextAt: nextTs, nowMs: nowMs, schedule: previewSchedule, lang: lang)) (\(timezone))"
                                )
                                .type(12.5, .medium)
                                .foregroundStyle(Theme.text)
                                .lineLimit(1)
                            }
                        } else {
                            Text(
                                verbatim:
                                    "\(BotScheduleFormatter.summary(previewSchedule, lang: lang)) (\(timezone))"
                            )
                            .type(12.5, .medium)
                            .foregroundStyle(Theme.text)
                            .lineLimit(1)
                        }
                        Spacer()
                    }
                    .padding(.horizontal, 12)
                    .padding(.vertical, 10)
                    .background(Theme.chip, in: .rect(cornerRadius: 11))

                    HStack {
                        Text("Notify on finish")
                            .type(14, .medium)
                            .foregroundStyle(Theme.text)
                        Spacer()
                        BoardSwitch(label: "Notify on finish", isOn: $notify)
                    }

                    HStack(spacing: 10) {
                        if let id = task?.id {
                            Button("Test now") {
                                app.perform(.agents(.runScheduledTaskNow(id: id)), done: "Task started")
                            }
                            .buttonStyle(BoardButtonStyle(kind: .secondary, size: .medium))
                        }
                        Spacer()
                        Button("Cancel") { dismiss() }
                            .buttonStyle(BoardButtonStyle(kind: .secondary, size: .medium))
                        Button(task == nil ? "Create task" : "Save changes", action: save)
                            .buttonStyle(BoardButtonStyle(kind: .primary, size: .medium))
                    }
                    .padding(.top, 8)
                }
                .padding(.horizontal, 18)
                .padding(.bottom, 28)
            }
            .scrollIndicators(.hidden)
            .scrollDismissesKeyboard(.interactively)
        }
        .background(Board.backgroundFull)
        .presentationDetents([.large])
        .presentationDragIndicator(.visible)
        .presentationCornerRadius(24)
        .presentationBackground(Board.backgroundFull)
    }

    private func save() {
        let trimmedName = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedName.isEmpty else {
            app.notify("Give the task a name")
            return
        }
        let trimmedPrompt = prompt.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedPrompt.isEmpty else {
            app.notify("Write the prompt the bot will run")
            return
        }
        let resolvedDays: [Int] =
            if preset == .monthly {
                days.filter { (1...31).contains($0) }.sorted()
            } else {
                days.filter { (0...6).contains($0) }.sorted()
            }
        if preset == .monthly && resolvedDays.isEmpty {
            app.notify("Pick at least one day of the month")
            return
        }
        let resolvedTarget: Agents.TaskTarget =
            switch target {
            case .bot(let botId): .bot(botId: botId)
            case .group(let groupId, _): .group(groupId: groupId, assignees: assignees.sorted())
            }
        let input = Agents.ScheduledTaskInput(
            id: task?.id,
            name: trimmedName,
            prompt: trimmedPrompt,
            target: resolvedTarget,
            schedule: Agents.TaskSchedule(
                preset: preset,
                days: resolvedDays,
                hour: hour,
                minute: minute,
                intervalHours: preset == .custom ? intervalHours : nil,
                windowStartHour: preset == .custom ? windowStartHour : nil,
                windowEndHour: preset == .custom ? windowEndHour : nil,
                timezone: timezone
            ),
            enabled: task?.enabled ?? true,
            notify: notify
        )
        Task {
            if await app.attempt(.agents(.upsertScheduledTask(input)), done: "Task saved") {
                dismiss()
            }
        }
    }
}

// MARK: - Task History Sheet

struct TaskHistorySheet: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    let taskId: String

    @State private var editing: TaskEditorPresentation?

    private var lang: String {
        let synced = client.workspace.settings.general.language
        return synced.isEmpty ? app.language : synced
    }

    var body: some View {
        if let task = client.workspace.agents.scheduledTasks.first(where: { $0.id == taskId }) {
            VStack(spacing: 0) {
                HStack(spacing: 10) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(verbatim: task.name)
                            .type(18, .bold)
                            .foregroundStyle(Theme.text)
                        Text(
                            verbatim:
                                "\(BotScheduleFormatter.summary(task.schedule, lang: lang)) (\(task.schedule.timezone))"
                        )
                        .type(12.5)
                        .foregroundStyle(Theme.text3)
                    }
                    Spacer()
                    BoardCloseButton(size: .sm, label: "Close") { dismiss() }
                }
                .padding(.top, 18)
                .padding(.horizontal, 18)
                .padding(.bottom, 10)

                HStack {
                    Text("Recent runs")
                        .type(13, .semibold)
                        .foregroundStyle(Theme.text2)
                    Spacer()
                    Button("Run now") {
                        app.perform(.agents(.runScheduledTaskNow(id: task.id)), done: "Task started")
                    }
                    .buttonStyle(BoardButtonStyle(kind: .secondary, size: .small))
                    BoardSwitch(
                        label: "Scheduled task",
                        isOn: Binding(
                            get: { task.enabled },
                            set: { next in
                                app.perform(
                                    .agents(.setScheduledTaskEnabled(id: task.id, enabled: next)))
                            }
                        )
                    )
                }
                .padding(.horizontal, 18)
                .padding(.bottom, 8)

                ScrollView {
                    if task.runs.isEmpty {
                        Text("No runs yet.")
                            .type(14)
                            .foregroundStyle(Theme.text3)
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 36)
                    } else {
                        VStack(spacing: 0) {
                            ForEach(Array(task.runs.enumerated()), id: \.element.id) { idx, run in
                                if idx > 0 { Hairline().padding(.horizontal, 18) }
                                HStack(alignment: .top, spacing: 10) {
                                    Image(
                                        systemName: run.status == .failed
                                            ? "exclamationmark.circle.fill"
                                            : (run.status == .running
                                                ? "clock.fill"
                                                : "checkmark.circle.fill")
                                    )
                                    .foregroundStyle(
                                        run.status == .failed
                                            ? Theme.red
                                            : (run.status == .running ? Theme.amber : Theme.green))
                                    .padding(.top, 2)
                                    VStack(alignment: .leading, spacing: 4) {
                                        Text(run.excerpt)
                                            .type(13.5)
                                            .foregroundStyle(Theme.text)
                                            .lineLimit(3)
                                        Button("Open in chat") {
                                            dismiss()
                                            switch task.target {
                                            case .bot(let botId): app.show(bot: botId)
                                            case .group(let groupId, _): app.show(botGroup: groupId)
                                            }
                                        }
                                        .type(12.5, .medium)
                                        .foregroundStyle(Theme.blue)
                                        .buttonStyle(.plain)
                                    }
                                    Spacer()
                                    if let ms = run.durationMs {
                                        Text(BotScheduleFormatter.duration(ms))
                                            .type(11.5)
                                            .monospacedDigit()
                                            .foregroundStyle(Theme.text3)
                                    }
                                }
                                .padding(.horizontal, 18)
                                .padding(.vertical, 12)
                            }
                        }
                    }
                }

                Hairline()
                HStack {
                    Button("Delete") {
                        app.perform(.agents(.removeScheduledTask(id: task.id)))
                        dismiss()
                    }
                    .buttonStyle(BoardButtonStyle(kind: .danger, size: .medium))
                    Spacer()
                    Button("Edit task") {
                        editing = TaskEditorPresentation(target: task.target, task: task)
                    }
                    .buttonStyle(BoardButtonStyle(kind: .primary, size: .medium))
                }
                .padding(16)
            }
            .background(Board.backgroundFull)
            .sheet(item: $editing) { item in
                ScheduledTaskEditorSheet(target: item.target, task: item.task)
                    .preferredColorScheme(client.colorScheme)
            }
            .presentationDetents([.large])
            .presentationDragIndicator(.visible)
            .presentationCornerRadius(24)
            .presentationBackground(Board.backgroundFull)
        }
    }
}

// MARK: - Recurring Tasks Overview Sheet

struct RecurringTasksOverviewSheet: View {
    enum Filter: Hashable { case all, bots, groups }

    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss

    @State private var filter: Filter = .all
    @State private var query = ""
    @State private var history: TaskHistoryPresentation?
    @State private var newTask: TaskEditorPresentation?

    var body: some View {
        let state = client.workspace.agents
        let tasks = state.scheduledTasks
        let q = query.trimmingCharacters(in: .whitespacesAndNewlines)
        let filtered = tasks.filter { task in
            let matchesKind: Bool =
                switch filter {
                case .all: true
                case .bots:
                    if case .bot = task.target { true } else { false }
                case .groups:
                    if case .group = task.target { true } else { false }
                }
            let targetMatches: Bool =
                switch task.target {
                case .bot(let botId):
                    state.bots.first(where: { $0.id == botId })?.name
                        .localizedCaseInsensitiveContains(q) ?? false
                case .group(let groupId, _):
                    state.botGroups.first(where: { $0.id == groupId })?.name
                        .localizedCaseInsensitiveContains(q) ?? false
                }
            let matchesQuery =
                q.isEmpty
                || task.name.localizedCaseInsensitiveContains(q)
                || task.prompt.localizedCaseInsensitiveContains(q)
                || targetMatches
            return matchesKind && matchesQuery
        }

        VStack(spacing: 0) {
            HStack {
                Text("Recurring tasks")
                    .type(20, .bold)
                    .foregroundStyle(Theme.text)
                Spacer()
                if let firstBot = state.bots.first {
                    Button("New task") {
                        newTask = TaskEditorPresentation(
                            target: .bot(botId: firstBot.id), task: nil)
                    }
                    .buttonStyle(BoardButtonStyle(kind: .primary, size: .small))
                }
                BoardCloseButton(size: .sm, label: "Close") { dismiss() }
            }
            .padding(.top, 18)
            .padding(.horizontal, 18)
            .padding(.bottom, 10)

            BoardSegmentedControl(
                label: "Filter tasks",
                options: [Filter.all, Filter.bots, Filter.groups],
                selection: filter,
                fullWidth: true,
                title: { item in
                    switch item {
                    case .all: Text("All")
                    case .bots: Text("Bots")
                    case .groups: Text("Groups")
                    }
                },
                onSelect: { filter = $0 }
            )
            .padding(.horizontal, 16)

            SearchField(prompt: "Search tasks...", text: $query, size: .small)
                .padding(.horizontal, 16)
                .padding(.top, 10)
                .padding(.bottom, 8)

            ScrollView {
                if filtered.isEmpty {
                    Text("No recurring tasks yet.")
                        .type(14)
                        .foregroundStyle(Theme.text3)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 36)
                } else {
                    LazyVStack(spacing: 0) {
                        ForEach(Array(filtered.enumerated()), id: \.element.id) { idx, task in
                            if idx > 0 { Hairline().padding(.horizontal, 16) }
                            ScheduledTaskRow(task: task, onOpenHistory: {
                                history = TaskHistoryPresentation(id: task.id)
                            })
                        }
                    }
                }
            }
            .scrollIndicators(.hidden)
        }
        .background(Board.backgroundFull)
        .sheet(item: $history) { item in
            TaskHistorySheet(taskId: item.id)
                .preferredColorScheme(client.colorScheme)
        }
        .sheet(item: $newTask) { item in
            ScheduledTaskEditorSheet(target: item.target, task: item.task)
                .preferredColorScheme(client.colorScheme)
        }
        .presentationDetents([.large])
        .presentationDragIndicator(.visible)
        .presentationCornerRadius(24)
        .presentationBackground(Board.backgroundFull)
    }
}

// MARK: - Formatting Helpers

enum BotScheduleFormatter {
    static func shortTime(_ schedule: Agents.TaskSchedule) -> String {
        String(format: "%d:%02d", schedule.hour, schedule.minute)
    }

    static func summary(_ schedule: Agents.TaskSchedule, lang: String) -> String {
        let time = shortTime(schedule)
        let es = lang == "es"
        if let interval = schedule.intervalHours, interval > 0 {
            return es ? "Cada \(interval) h" : "Every \(interval) h"
        }
        switch schedule.preset {
        case .daily: return es ? "Diaria · \(time)" : "Daily · \(time)"
        case .weekdays: return es ? "Lun–Vie · \(time)" : "Mon–Fri · \(time)"
        case .weekly: return es ? "Semanal · \(time)" : "Weekly · \(time)"
        case .monthly:
            let days = schedule.normalizedMonthlyDays
            if days.isEmpty {
                return es ? "Mensual · \(time)" : "Monthly · \(time)"
            } else if days.count == 1 {
                return es ? "Mensual · Día \(days[0]) · \(time)" : "Monthly · Day \(days[0]) · \(time)"
            } else {
                let list = monthlyDaysSummary(days, maxShown: 4)
                return es ? "Mensual · Días \(list) · \(time)" : "Monthly · Days \(list) · \(time)"
            }
        case .custom: return es ? "Personalizada · \(time)" : "Custom · \(time)"
        }
    }

    static func monthlyDaysSummary(_ days: [Int], maxShown: Int) -> String {
        if days.count <= maxShown {
            return days.map(String.init).joined(separator: ", ")
        }
        let shown = days.prefix(maxShown).map(String.init).joined(separator: ", ")
        return "\(shown) +\(days.count - maxShown)"
    }

    static func relativeNext(
        nextAt: Int, nowMs: Int, schedule: Agents.TaskSchedule, lang: String
    ) -> String {
        let es = lang == "es"
        let diffMs = nextAt - nowMs
        if diffMs > 0 && diffMs < 2 * 3_600_000 {
            let totalMins = max(1, diffMs / 60_000)
            let h = totalMins / 60
            let m = totalMins % 60
            if h == 0 {
                return es ? "En \(m) min" : "In \(m) min"
            }
            return es ? "En \(h) h \(m) min" : "In \(h) h \(m) min"
        }
        let target = Agents.TaskSchedule.localParts(atMs: nextAt, timezone: schedule.timezone)
        let nowParts = Agents.TaskSchedule.localParts(atMs: nowMs, timezone: schedule.timezone)
        let days =
            Agents.TaskSchedule.localDayNumber(atMs: nextAt, timezone: schedule.timezone)
            - Agents.TaskSchedule.localDayNumber(atMs: nowMs, timezone: schedule.timezone)
        let time = String(format: "%d:%02d", target.hour, target.minute)
        if days <= 0 { return es ? "Hoy \(time)" : "Today \(time)" }
        if days == 1 { return es ? "Mañana \(time)" : "Tomorrow \(time)" }
        if days <= 6 && schedule.preset != .monthly {
            let weekdays =
                es
                ? ["Lun", "Mar", "Mié", "Jue", "Vie", "Sáb", "Dom"]
                : ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
            return "\(weekdays[target.weekday % 7]) \(time)"
        }
        let months =
            es
            ? ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic"]
            : ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]
        let mon = months[max(0, min(11, target.month - 1))]
        if es {
            if target.year != nowParts.year {
                return "\(target.day) \(mon) \(target.year) · \(time)"
            }
            return "\(target.day) \(mon) · \(time)"
        }
        if target.year != nowParts.year {
            return "\(mon) \(target.day), \(target.year) · \(time)"
        }
        return "\(mon) \(target.day) · \(time)"
    }

    static func presetTitle(_ preset: Agents.SchedulePreset) -> LocalizedStringKey {
        switch preset {
        case .daily: "Daily"
        case .weekdays: "Weekdays"
        case .weekly: "Weekly"
        case .monthly: "Monthly"
        case .custom: "Custom"
        }
    }

    static func dayLetter(_ idx: Int, lang: String) -> String {
        let letters =
            lang == "es"
            ? ["L", "M", "X", "J", "V", "S", "D"]
            : ["M", "T", "W", "T", "F", "S", "S"]
        return letters[idx % letters.count]
    }

    static func duration(_ ms: UInt64) -> String {
        let secs = ms / 1000
        if secs < 60 { return "\(secs)s" }
        return "\(secs / 60)m \(secs % 60)s"
    }

    static func nextTaskCompact(
        _ task: Agents.ScheduledTask, lang: String, now: Date = Date()
    ) -> String {
        let nowMs = Int(now.timeIntervalSince1970 * 1000)
        let when: String
        if let nextMs = task.nextRunAt ?? task.schedule.nextRunAt(afterMs: nowMs) {
            when = relativeNext(
                nextAt: nextMs,
                nowMs: nowMs,
                schedule: task.schedule,
                lang: lang)
        } else {
            when = summary(task.schedule, lang: lang)
        }
        return "\(task.name) · \(when)"
    }
}
