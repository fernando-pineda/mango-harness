import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

struct AgentDetail: View {
    @Environment(SyncClient.self) private var client
    let id: String

    var body: some View {
        let agent = client.workspace.agents.agents.first { $0.id == id }
        VStack(spacing: 0) {
            DetailHead(agent: agent)
            if let agent {
                ScrollView {
                    InspectorBody(agent: agent)
                        .padding(.horizontal, 16)
                        .padding(.top, 8)
                        .padding(.bottom, 24)
                }
                .scrollIndicators(.hidden)
                .safeAreaInset(edge: .bottom, spacing: 0) {
                    if let request = client.requests[agent.id], request.isOpen {
                        ChangeRequestBox(agent: agent, request: request)
                    } else {
                        InspectorFoot(agent: agent)
                    }
                }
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
    }
}

private struct DetailHead: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    let agent: Agents.Agent?

    var body: some View {
        HStack(spacing: 8) {
            IconButton(icon: "back", label: "Back to Deployed agents", size: 19, width: 38) {
                app.agentPath = []
            }
            if let agent {
                DeployedAvatar(
                    agent: agent, profiles: client.workspace.settings.agents, size: 32)
                Text(agent.name).type(17, .bold).foregroundStyle(Theme.text)
                    .accessibilityAddTraits(.isHeader)
                FolderChip(folder: agent.folder)
            }
            Spacer(minLength: 0)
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
            IconButton(icon: "close", label: "Close", size: 18) { app.sheet = nil }
        }
        .padding(.top, 14)
        .padding(.leading, 4)
        .padding(.trailing, 8)
        .frame(minHeight: 66)
    }
}

private struct InspectorBody: View {
    let agent: Agents.Agent

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            switch agent.inspector {
            case .pr(let pr): PullRequestBody(pr: pr, answer: agent.answer)
            case .visual(let evidence): EvidenceBody(evidence: evidence, answer: agent.answer)
            case .gate(let gate): GateBody(agent: agent, gate: gate)
            case .task(let note): TaskBody(agent: agent, note: note)
            case nil: TaskBody(agent: agent, note: "")
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

private struct DetailTitle: View {
    let text: String

    var body: some View {
        Text(text).type(23, .bold).foregroundStyle(Theme.text)
            .accessibilityAddTraits(.isHeader)
    }
}

private struct Summary: View {
    let text: String

    var body: some View {
        Text(rich).type(15).lineSpacing(4).foregroundStyle(Theme.text2).padding(.top, 6)
    }

    private var rich: AttributedString {
        Prose.runs(text).reduce(into: AttributedString()) { result, run in
            var piece = AttributedString(run.text)
            if run.isCode {
                piece.font = .mono(13)
                piece.foregroundColor = Theme.text
                piece.backgroundColor = Theme.chip
            }
            result += piece
        }
    }
}

private struct LastAnswer: View {
    let text: String

    var body: some View {
        if !text.isEmpty {
            VStack(alignment: .leading, spacing: 6) {
                Text("Last answer").type(13.5, .semibold).foregroundStyle(Theme.text3)
                    .accessibilityAddTraits(.isHeader)
                MarkdownText(source: text, isArriving: false)
            }
            .padding(.top, 18)
            .padding(.bottom, 7)
        }
    }
}

private struct Meta<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        Flow(spacing: 7) { content }
            .type(13.5)
            .foregroundStyle(Theme.text3)
            .padding(.top, 10)
    }
}

private struct Fact: View {
    let text: Text
    var warns = false

    var body: some View {
        HStack(spacing: 9) {
            if warns {
                Dot(color: Theme.amber).frame(width: 14)
            } else {
                Icon("check", 14).foregroundStyle(Theme.green)
            }
            text.type(14.5).foregroundStyle(Theme.text2)
        }
        .accessibilityElement(children: .combine)
        .accessibilityValue(warns ? Text("Attention") : Text(verbatim: ""))
    }
}

private struct PullRequestBody: View {
    let pr: Agents.PullRequest
    let answer: String

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 12) {
            DetailTitle(text: pr.title)
            Spacer(minLength: 0)
            DiffStat(additions: pr.additions, deletions: pr.deletions, size: 14.5)
        }
        Meta {
            Text(verbatim: "PR #\(pr.number)").mono(12.5)
            Text(verbatim: "·")
            HStack(spacing: 5) {
                Icon("branch", 13)
                Text(pr.branch).mono(12.5).lineLimit(1)
            }
            Text(verbatim: "·")
            Text("\(pr.files.count) files")
        }
        LastAnswer(text: answer)
        VStack(spacing: 10) {
            ForEach(pr.files.indices, id: \.self) {
                FileDiffView(file: pr.files[$0], isCollapsible: true, isOpen: $0 == 0)
            }
        }
        .padding(.top, 10)
        VStack(alignment: .leading, spacing: 8) {
            Fact(text: checks, warns: pr.checksTotal == 0 || pr.checksPassed < pr.checksTotal)
            switch pr.mergeable {
            case true: Fact(text: Text("No conflicts with \(pr.base)"))
            case false: Fact(text: Text("Conflicts with \(pr.base)"), warns: true)
            default: Fact(text: Text("Conflicts not checked"), warns: true)
            }
        }
        .padding(.top, 13)
    }

    private var checks: Text {
        if pr.checksTotal == 0 { return Text("No checks") }
        return pr.checksPassed == pr.checksTotal
            ? Text("CI green · \(pr.checksPassed)/\(pr.checksTotal) checks")
            : Text("CI not green · \(pr.checksPassed)/\(pr.checksTotal) checks")
    }
}

private struct EvidenceBody: View {
    let evidence: Agents.VisualEvidence
    let answer: String

    var body: some View {
        DetailTitle(text: evidence.title)
        Summary(text: evidence.summary)
        LastAnswer(text: answer)
        let shots = [evidence.before, evidence.after].compactMap(\.self)
        let isWide = shots.contains { $0.width > $0.height }
        let layout =
            isWide
            ? AnyLayout(VStackLayout(spacing: 18))
            : AnyLayout(HStackLayout(alignment: .top, spacing: 12))
        layout {
            if let before = evidence.before {
                ShotView(name: "before", tone: Theme.red, shot: before)
            }
            ShotView(name: "after", tone: Theme.green, shot: evidence.after)
        }
        .padding(.top, 14)
        if evidence.checksTotal > 0 {
            let passed = Text("\(evidence.checksPassed)/\(evidence.checksTotal) checks ok")
            let notes = evidence.notes.joined(separator: " · ")
            Fact(
                text: notes.isEmpty ? passed : Text("\(passed) · \(notes)"),
                warns: evidence.checksPassed < evidence.checksTotal
            )
            .padding(.top, 13)
        } else if !evidence.notes.isEmpty {
            Text(evidence.notes.joined(separator: " · "))
                .type(14.5)
                .foregroundStyle(Theme.text2)
                .padding(.top, 13)
        }
    }
}

private struct ShotView: View {
    let name: LocalizedStringKey
    let tone: Color
    let shot: Agents.Shot
    @State private var isOpen = false

    var body: some View {
        let isWide = shot.width > shot.height
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 6) {
                Dot(color: tone)
                Text(name).type(14.5, .semibold).foregroundStyle(Theme.text)
                Spacer(minLength: 0)
                Text(shot.label).mono(11.5).foregroundStyle(tone)
            }
            .lineLimit(1)
            .frame(minHeight: 22)
            Button {
                isOpen = true
            } label: {
                RemoteImage(path: shot.path)
                    .aspectRatio(
                        CGFloat(max(shot.width, 1)) / CGFloat(max(shot.height, 1)),
                        contentMode: .fit
                    )
                    .background(Theme.drawerCode)
                    .clipShape(.rect(cornerRadius: isWide ? 10 : 17))
                    .padding(isWide ? 0 : 4)
                    .background(
                        isWide ? .clear : Color(hex: 0x252525),
                        in: .rect(cornerRadius: isWide ? 10 : 21))
            }
            .buttonStyle(.plain)
            .padding(.top, 6)
            .accessibilityLabel("Enlarge the capture, \(Text(name))")
            Text(shot.caption).type(13).foregroundStyle(Theme.text3).padding(.top, 8)
        }
        .fullScreenCover(isPresented: $isOpen) { ShotViewer(shot: shot) }
    }
}

private struct ShotViewer: View {
    @Environment(\.dismiss) private var dismiss
    let shot: Agents.Shot
    @State private var zoom: CGFloat = 1
    @State private var pinch: CGFloat = 1

    var body: some View {
        GeometryReader { screen in
            ScrollView([.horizontal, .vertical]) {
                RemoteImage(path: shot.path, detail: min(max(shot.width, shot.height, 1), 4096))
                    .aspectRatio(
                        CGFloat(max(shot.width, 1)) / CGFloat(max(shot.height, 1)),
                        contentMode: .fit
                    )
                    .frame(width: screen.size.width * zoom * pinch)
                    .frame(minHeight: screen.size.height)
            }
            .scrollIndicators(.hidden)
        }
        .gesture(
            MagnifyGesture()
                .onChanged { pinch = $0.magnification }
                .onEnded { _ in
                    zoom = min(max(zoom * pinch, 1), 4)
                    pinch = 1
                }
        )
        .background(Theme.stage)
        .overlay(alignment: .topTrailing) {
            IconButton(icon: "close", label: "Close capture", size: 18) { dismiss() }
                .background(Theme.menu, in: .circle)
                .padding(12)
        }
    }
}

private struct GateBody: View {
    let agent: Agents.Agent
    let gate: Agents.Gate

    var body: some View {
        DetailTitle(text: gate.title)
        Summary(text: gate.summary)
        Meta {
            Text("elapsed")
            Ticking { Text(agent.elapsed(now: $0)).mono(12.5) }
            Text(verbatim: "·")
            Text(agent.provider).mono(12.5)
            Text(verbatim: "·")
            files
        }
        LastAnswer(text: agent.answer)
        VStack(spacing: 10) {
            ForEach(gate.files.indices, id: \.self) {
                FileDiffView(file: gate.files[$0], isCollapsible: false, isOpen: true)
            }
        }
        .padding(.top, 10)
        VStack(alignment: .leading, spacing: 8) {
            ForEach(gate.facts.indices, id: \.self) {
                Fact(text: Text(gate.facts[$0].text), warns: gate.facts[$0].warn)
            }
        }
        .padding(.top, 13)
    }

    private var files: Text {
        gate.isMigration
            ? Text("\(gate.files.count) migrations") : Text("\(gate.files.count) files")
    }
}

extension Agents.Gate {
    var isMigration: Bool { !files.isEmpty && files.allSatisfy { $0.path.hasSuffix(".sql") } }
}

private struct TaskBody: View {
    let agent: Agents.Agent
    let note: String

    var body: some View {
        DetailTitle(text: agent.task)
        if !agent.answer.hasPrefix(opening) { Summary(text: note) }
        LastAnswer(text: agent.answer)
        VStack(spacing: 0) {
            row("Status") {
                Dot(color: agent.status.color)
                agent.statusText.foregroundStyle(Theme.text)
            }
            row("Time") {
                Ticking { Text(agent.elapsed(now: $0)).mono(14).foregroundStyle(Theme.text) }
            }
            row("Provider") { Text(agent.provider).mono(14).foregroundStyle(Theme.text) }
        }
        .padding(.top, 18)
    }

    private var opening: Substring {
        note.hasSuffix("...") ? note.dropLast(3) : note[...]
    }

    private func row(_ name: LocalizedStringKey, @ViewBuilder value: () -> some View) -> some View {
        VStack(spacing: 0) {
            Hairline()
            HStack(spacing: 8) {
                Text(name).foregroundStyle(Theme.text3)
                Spacer()
                value()
            }
            .type(15.5)
            .frame(minHeight: 47)
        }
        .accessibilityElement(children: .combine)
    }
}

private struct InspectorFoot: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @Environment(\.openURL) private var openURL
    let agent: Agents.Agent

    var body: some View {
        switch agent.inspector {
        case .pr(let pr):
            bar(isApproved: agent.approved) {
                requestButton
                Button {
                    if let url = URL.web(pr.url) { openURL(url) }
                } label: {
                    HStack(spacing: 8) {
                        Text("Open PR")
                        Icon("external", 15)
                    }
                }
                .buttonStyle(ActionButtonStyle(kind: .go))
                .accessibilityLabel("Open PR \(String(pr.number))")
            }
        case .visual(let evidence):
            let done: LocalizedStringResource =
                evidence.pr.map { "PR #\(String($0.number)) approved" } ?? "Evidence approved"
            bar(isApproved: agent.approved) {
                requestButton
                if !agent.approved {
                    approveButton(evidence.pr == nil ? "Approve" : "Approve PR", done)
                }
            }
        case .gate:
            bar {
                requestButton
                approveButton("Approve", "Gate approved")
            }
        case .task, nil:
            if agent.takesMessages { bar { requestButton } }
        }
    }

    private var requestButton: some View {
        let label: LocalizedStringKey = agent.hasReview ? "Request changes" : "Reply"
        return Button(label) {
            app.save { try client.requests.open(agent.id, gate: agent.gateID) }
        }
        .buttonStyle(ActionButtonStyle())
    }

    private func approveButton(
        _ label: LocalizedStringKey, _ done: LocalizedStringResource
    ) -> some View {
        ApproveButton(agent: agent.id, gate: agent.gateID, label: label, done: done)
    }

    private func bar(
        isApproved: Bool = false, @ViewBuilder _ actions: () -> some View
    ) -> some View {
        VStack(spacing: 0) {
            Hairline()
            if isApproved {
                HStack(spacing: 7) {
                    Icon("check", 15)
                    Text("Approved").type(14.5, .semibold)
                }
                .foregroundStyle(Theme.green)
                .padding(.top, 10)
                .accessibilityElement(children: .combine)
            }
            HStack(spacing: 10, content: actions)
                .padding(.top, 10)
                .padding(.bottom, 2)
                .padding(.horizontal, 16)
        }
        .background(Theme.drawer)
    }
}

private struct ApproveButton: View {
    @Environment(AppModel.self) private var app
    let agent: String
    let gate: String?
    let label: LocalizedStringKey
    let done: LocalizedStringResource
    @State private var isSending = false
    @State private var approvals = 0

    var body: some View {
        Button {
            isSending = true
            Task {
                let command = Command.agents(.approveGate(agent: agent, gate: gate))
                if await app.attempt(command, done: done) {
                    approvals += 1
                    app.leave(agent: agent)
                }
                isSending = false
            }
        } label: {
            HStack(spacing: 8) {
                Icon("check", 15)
                Text(label)
            }
        }
        .buttonStyle(ActionButtonStyle(kind: .approve))
        .disabled(isSending)
        .sensoryFeedback(.success, trigger: approvals)
    }
}
