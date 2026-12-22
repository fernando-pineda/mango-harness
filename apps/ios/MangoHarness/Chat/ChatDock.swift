import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

struct ChatDock: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @FocusState.Binding var focus: ChatField?

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            if client.isOut {
                OfflineLine(
                    waiting: client.isReadOnly ? 0 : client.outbox.count { $0.error == nil })
            } else if !client.workspace.learning.activeTasks.isEmpty {
                LearningLine()
            }
            Composer(focus: $focus)
        }
        .overlay(alignment: .top) {
            Group {
                if app.chat.isPickerOpen {
                    ProjectPicker(focus: $focus)
                } else if app.chat.isLearningOpen {
                    LearningPanel()
                }
            }
            .alignmentGuide(.top) { $0[.bottom] + 4 }
        }
        .padding(.horizontal, 10)
        .padding(.bottom, 10)
        .onChange(of: focus) { _, focus in if focus == nil { app.chat.isPickerOpen = false } }
        .animation(.easeOut(duration: 0.16), value: app.chat.isPickerOpen)
        .animation(.easeOut(duration: 0.16), value: app.chat.isLearningOpen)
    }
}

extension SyncClient {
    var isOut: Bool { link == .offline || link == .incompatible }
}

private struct OfflineLine: View {
    let waiting: Int

    var body: some View {
        HStack(spacing: 6) {
            Dot(color: Theme.amber, size: 6)
            Text("Offline").type(13.5, .semibold).foregroundStyle(Theme.text2)
            if waiting > 0 {
                Text("\(waiting) messages queued, sent when you reconnect")
                    .type(13.5)
                    .foregroundStyle(Theme.muted)
            }
        }
        .lineLimit(1)
        .minimumScaleFactor(0.8)
        .padding(.horizontal, 6)
        .frame(minHeight: 34)
        .padding(.leading, 4)
        .accessibilityElement(children: .combine)
    }
}

private struct LearningLine: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client

    var body: some View {
        let learning = client.workspace.learning
        let tasks = learning.activeTasks.count
        Button {
            app.chat.isLearningOpen.toggle()
        } label: {
            HStack(spacing: 6) {
                ChiefAvatar(avatar: client.workspace.settings.chief.avatar, size: 19)
                Pulse(color: Theme.blue)
                Text("Learning · \(tasks) tasks").type(13.5, .semibold).foregroundStyle(Theme.text2)
                Text(learning.model).mono(11.5).foregroundStyle(Theme.muted)
            }
            .lineLimit(1)
            .padding(.leading, 6)
            .padding(.trailing, 9)
            .frame(minHeight: 34)
            .background(app.chat.isLearningOpen ? Theme.hover : .clear, in: .rect(cornerRadius: 10))
            .contentShape(.rect.inset(by: -5))
        }
        .buttonStyle(.plain)
        .padding(.leading, 4)
        .accessibilityLabel(
            "Learning in the background, \(Text("\(tasks) tasks")), \(learning.model). Open memories and wiki"
        )
    }
}

private struct LearningPanel: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client

    var body: some View {
        let entries = client.workspace.learning.entries
            .filter { $0.store == app.chat.learningStore }
        VStack(spacing: 0) {
            HStack(spacing: 0) {
                Text("Learning").type(16, .bold).foregroundStyle(Theme.text)
                    .padding(.trailing, 10)
                ForEach(Learning.Store.allCases, id: \.self) { store in
                    Tab(
                        title: store == .memorias ? "Memories" : "Wiki",
                        isOn: store == app.chat.learningStore
                    ) { app.chat.learningStore = store }
                }
                Spacer(minLength: 0)
                IconButton(icon: "close", label: "Close learning", size: 18) {
                    app.chat.isLearningOpen = false
                }
            }
            .padding(.trailing, -10)
            ScrollView {
                VStack(spacing: 0) {
                    if entries.isEmpty {
                        Text("Nothing saved yet.")
                            .type(15)
                            .foregroundStyle(Theme.text3)
                            .padding(.vertical, 18)
                    }
                    ForEach(entries) { entry in
                        if entry.id != entries.first?.id { Hairline() }
                        LessonRow(entry: entry)
                    }
                }
            }
            .scrollBounceBehavior(.basedOnSize)
            .frame(maxHeight: 340)
            .fixedSize(horizontal: false, vertical: true)
        }
        .padding(.horizontal, 14)
        .padding(.top, 4)
        .padding(.bottom, 6)
        .floating(radius: 18)
        .transition(.opacity)
    }
}

private struct LessonRow: View {
    @Environment(SyncClient.self) private var client
    let entry: Learning.Entry

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 6) {
                Text(entry.folder).mono(11.5).foregroundStyle(Theme.text3)
                Text(verbatim: "·")
                Text(entry.category.label).type(12.5, .semibold)
                    .foregroundStyle(entry.category == .lesson ? Theme.amber : Theme.green)
                Spacer(minLength: 6)
                Ticking(every: 60) { source(now: $0) }
            }
            .type(12.5)
            .foregroundStyle(Theme.muted)
            .lineLimit(1)
            Text(entry.text)
                .type(15)
                .foregroundStyle(Theme.text)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.top, 9)
        .padding(.bottom, 10)
        .accessibilityElement(children: .combine)
    }

    private func source(now: Int) -> Text {
        let when =
            entry.status == .reviewing
            ? Text("in review") : Moment.ago(entry.at, now: now, isShort: true)
        let agent = client.workspace.agents.agents.first { $0.id == entry.agent }
        return agent.map { Text("\($0.name) · \(when)") } ?? when
    }
}

private struct ProjectPicker: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @FocusState.Binding var focus: ChatField?

    var body: some View {
        @Bindable var chat = app.chat
        let query = ProjectTag.query(in: chat.draft) ?? ""
        let folders = ProjectTag.suggestions(
            for: query, search: chat.pickerSearch, in: client.workspace.state)
        VStack(spacing: 4) {
            SearchField(prompt: "Search projects...", text: $chat.pickerSearch)
                .focused($focus, equals: .search)
            if folders.isEmpty {
                Text("No matches")
                    .type(14.5)
                    .foregroundStyle(Theme.muted)
                    .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                    .padding(.horizontal, 12)
            }
            ScrollView {
                VStack(spacing: 0) {
                    ForEach(folders, id: \.self) { folder in
                        let isOn = folder == folders.first
                        Button {
                            chat.choose(folder)
                            focus = .message
                        } label: {
                            HStack(spacing: 11) {
                                Icon("folder", 17).foregroundStyle(Theme.muted)
                                Text(folder).mono(14.5)
                                    .foregroundStyle(isOn ? Theme.text : Theme.text2)
                                Spacer(minLength: 0)
                            }
                            .padding(.horizontal, 12)
                            .frame(minHeight: 44)
                            .background(isOn ? Theme.hover : .clear, in: .rect(cornerRadius: 11))
                            .contentShape(.rect)
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
            .scrollBounceBehavior(.basedOnSize)
            .frame(maxHeight: 200)
            .fixedSize(horizontal: false, vertical: true)
        }
        .padding(6)
        .floating(radius: 18)
        .transition(.opacity)
        .accessibilityLabel("Assign a project")
    }
}
