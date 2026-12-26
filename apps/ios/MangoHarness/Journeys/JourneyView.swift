import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

struct JourneyView: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @Environment(\.colorScheme) private var scheme
    let id: String
    @State private var captures: ColorScheme?
    @State private var screen: String?
    @State private var pin: Pin?
    @State private var replying: String?
    @State private var isSending = false
    @State private var width: CGFloat = 390
    @State private var draft = ""
    @FocusState private var isTyping: Bool

    private struct Pin {
        let screen: String
        let point: CGPoint
    }

    var body: some View {
        let journey = client.workspace.journeys.journeys.first { $0.id == id }
        VStack(spacing: 0) {
            header(journey)
            if let journey {
                stage(journey)
                comments(journey)
            } else {
                Text("This journey no longer exists.").type(15).foregroundStyle(Theme.text3)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .background(Theme.canvas)
        .toolbarVisibility(.hidden, for: .navigationBar)
        .onAppear { screen = screen ?? journey?.firstToReview }
        .onChange(of: screen) { if pin?.screen != screen { (pin, replying) = (nil, nil) } }
    }

    private func header(_ journey: Journeys.Journey?) -> some View {
        let shown = captures ?? scheme
        return HStack(spacing: 0) {
            IconButton(icon: "back", label: "Back to Journeys", size: 19, width: 31) {
                app.pages.removeLast()
            }
            VStack(alignment: .leading, spacing: 0) {
                Text(journey?.title ?? id).type(16, .bold).foregroundStyle(Theme.text)
                    .accessibilityAddTraits(.isHeader)
                if let journey {
                    Text(
                        "\(Text("\(journey.screens.count) screens")) · \(Text(journey.status.label))"
                    )
                    .type(12.5)
                    .foregroundStyle(Theme.muted)
                }
            }
            .lineLimit(1)
            Spacer(minLength: 8)
            IconButton(
                icon: shown == .dark ? "sun" : "moon",
                label: shown == .dark ? "See light captures" : "See dark captures"
            ) { captures = shown == .dark ? .light : .dark }
        }
        .padding(.horizontal, 6)
        .frame(minHeight: 50)
    }

    private func stage(_ journey: Journeys.Journey) -> some View {
        let isMobile = journey.platform == .mobile
        let room = CGSize(width: isMobile ? 132 : 306, height: isMobile && !isTyping ? 240 : 192)
        return ScrollView(.horizontal) {
            LazyHStack(alignment: .top, spacing: 28) {
                ForEach(Array(journey.screens.enumerated()), id: \.element.id) { index, item in
                    ScreenCard(
                        number: index + 1, screen: item, platform: journey.platform, room: room,
                        path: item.capture(for: captures ?? scheme),
                        comments: journey.comments.filter { $0.screen == item.id && !$0.resolved },
                        pin: item.id == pin?.screen ? pin?.point : nil, isFirst: index == 0
                    ) { point in
                        (pin, replying) = (Pin(screen: item.id, point: point), nil)
                        screen = item.id
                        isTyping = true
                    }
                    .id(item.id)
                }
            }
            .scrollTargetLayout()
        }
        .contentMargins(.horizontal, max(0, (width - room.width) / 2), for: .scrollContent)
        .contentMargins(.top, 34, for: .scrollContent)
        .scrollTargetBehavior(.viewAligned)
        .scrollPosition(id: $screen, anchor: .center)
        .scrollIndicators(.hidden)
        .frame(height: room.height + (isTyping ? 44 : 100))
        .onGeometryChange(for: CGFloat.self) {
            $0.size.width
        } action: {
            width = $0
        }
        .background(DotGrid())
        .overlay(alignment: .bottom) { PageDots(journey: journey, screen: screen) }
        .clipped()
        .accessibilityLabel("Screens")
    }

    private func comments(_ journey: Journeys.Journey) -> some View {
        let threads = journey.comments.filter { $0.screen == screen }
        let open = threads.count { !$0.resolved }
        let title = journey.screens.first { $0.id == screen }?.title ?? journey.title
        return VStack(spacing: 0) {
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    HStack(alignment: .firstTextBaseline) {
                        Text("Comments").type(17, .bold).foregroundStyle(Theme.text)
                            .accessibilityAddTraits(.isHeader)
                        Spacer()
                        Text(open == 0 ? "None open" : "\(open) open")
                            .type(13.5)
                            .foregroundStyle(Theme.muted)
                    }
                    ForEach(threads) { comment in
                        CommentThread(comment: comment) {
                            replying = comment.id
                            pin = nil
                            isTyping = true
                        } onSettle: {
                            settle(comment)
                        }
                    }
                }
                .padding(.horizontal, 16)
                .padding(.top, 16)
                .padding(.bottom, 10)
            }
            .scrollIndicators(.hidden)
            .scrollDismissesKeyboard(.interactively)
            CommentBox(
                prompt: replying == nil
                    ? "Comment on \(title) or tap the capture" : "Reply to the comment",
                text: $draft, isTyping: $isTyping, isSending: isSending, onSend: send)
        }
    }

    private func settle(_ comment: Journeys.Comment) {
        let command: Journeys.Command =
            comment.resolved
            ? .reopen(journey: id, comment: comment.id)
            : .resolve(journey: id, comment: comment.id)
        app.perform(
            .journeys(command), done: comment.resolved ? "Comment reopened" : "Comment resolved")
    }

    private func send() {
        let body = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !body.isEmpty, let screen else { return }
        let point = pin?.point ?? CGPoint(x: 0.5, y: 0.5)
        let command: Journeys.Command =
            if let replying {
                .reply(journey: id, comment: replying, body: body)
            } else {
                .addComment(
                    journey: id, screen: screen, pinX: Double(point.x), pinY: Double(point.y),
                    body: body)
            }
        isSending = true
        Task {
            if await app.attempt(.journeys(command)) {
                (draft, pin, replying, isTyping) = ("", nil, nil, false)
            }
            isSending = false
        }
    }
}

extension Journeys.Journey {
    fileprivate var firstToReview: String? {
        comments.first { !$0.resolved }?.screen ?? screens.first?.id
    }
}

private struct ScreenCard: View {
    let number: Int
    let screen: Journeys.Screen
    let platform: Journeys.Platform
    let room: CGSize
    let path: String?
    let comments: [Journeys.Comment]
    let pin: CGPoint?
    let isFirst: Bool
    let onPin: (CGPoint) -> Void

    @State private var capture: CGSize?

    private var size: CGSize {
        let usual =
            platform == .mobile
            ? CGSize(width: 390, height: 844) : CGSize(width: 1440, height: 900)
        let known =
            capture.flatMap { $0.width > 0 && $0.height > 0 ? $0 : nil } ?? usual
        let scale = min(room.width / known.width, room.height / known.height)
        return CGSize(width: known.width * scale, height: known.height * scale)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 11) {
            CaptureImage(path: path, detail: 918) { capture = $0 }
                .frame(width: size.width, height: size.height)
                .clipShape(.rect(cornerRadius: 10))
                .overlay { RoundedRectangle(cornerRadius: 10).strokeBorder(Theme.lineStrong) }
                .shadow(color: .black.opacity(0.2), radius: 14, y: 12)
                .contentShape(.rect)
                .onTapGesture { point in
                    guard size.width > 0, size.height > 0 else { return }
                    onPin(
                        CGPoint(x: point.x / size.width, y: point.y / size.height))
                }
                .overlay(alignment: .topLeading) {
                    ForEach(Array(comments.enumerated()), id: \.element.id) { index, comment in
                        marker("\(index + 1)", at: CGPoint(x: comment.pinX, y: comment.pinY))
                    }
                    if let pin { marker("+", at: pin) }
                }
                .overlay(alignment: .leading) {
                    if !isFirst {
                        Icon("arrow", 20).foregroundStyle(Theme.muted).offset(x: -24)
                    }
                }
                .accessibilityElement()
                .accessibilityLabel("Capture \(number), \(screen.title)")
                .accessibilityHint("Tap to comment on a point")
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(verbatim: number < 10 ? "0\(number)" : "\(number)").mono(12)
                    .foregroundStyle(Theme.muted)
                Text(screen.title).type(14.5, .semibold).foregroundStyle(Theme.text)
            }
            .lineLimit(1)
        }
        .frame(width: room.width, alignment: .leading)
    }

    private func marker(_ text: String, at point: CGPoint) -> some View {
        Text(text)
            .font(.geist(fixed: 14, .bold))
            .foregroundStyle(.white)
            .frame(width: 28, height: 28)
            .background(
                Theme.blueButton,
                in: .rect(
                    topLeadingRadius: 14, bottomLeadingRadius: 4, bottomTrailingRadius: 14,
                    topTrailingRadius: 14)
            )
            .padding(2)
            .background(
                .white,
                in: .rect(
                    topLeadingRadius: 16, bottomLeadingRadius: 6, bottomTrailingRadius: 16,
                    topTrailingRadius: 16)
            )
            .shadow(color: .black.opacity(0.3), radius: 7, y: 5)
            .offset(x: point.x * size.width - 6, y: point.y * size.height - 30)
            .allowsHitTesting(false)
            .accessibilityHidden(true)
    }
}

private struct DotGrid: View {
    var body: some View {
        Canvas(renderer: Self.makeRenderer(color: Theme.lineStrong))
            .background(Theme.panel)
            .accessibilityHidden(true)
    }

    nonisolated private static func makeRenderer(
        color: Color
    ) -> (inout GraphicsContext, CGSize) -> Void {
        { context, size in
            guard size.width.isFinite, size.height.isFinite, size.width > 0, size.height > 0 else {
                return
            }
            for x in stride(from: 15.0, to: size.width, by: 20) {
                for y in stride(from: 18.0, to: size.height, by: 20) {
                    context.fill(
                        Path(ellipseIn: CGRect(x: x - 1, y: y - 1, width: 2, height: 2)),
                        with: .color(color))
                }
            }
        }
    }
}

private struct PageDots: View {
    let journey: Journeys.Journey
    let screen: String?

    var body: some View {
        HStack(spacing: 6) {
            if journey.screens.count <= 12 {
                ForEach(journey.screens) { item in
                    Capsule()
                        .fill(item.id == screen ? Theme.text3 : Theme.lineStrong)
                        .frame(width: item.id == screen ? 16 : 6, height: 6)
                }
            } else {
                let index = journey.screens.firstIndex { $0.id == screen } ?? 0
                Text("\(index + 1) of \(journey.screens.count)").mono(12)
                    .foregroundStyle(Theme.muted)
            }
        }
        .padding(.bottom, 13)
        .animation(.easeOut(duration: 0.18), value: screen)
        .accessibilityHidden(true)
    }
}

private struct CommentThread: View {
    let comment: Journeys.Comment
    let onReply: () -> Void
    let onSettle: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Remark(
                author: comment.author, byAgent: comment.byAgent, text: comment.body, at: comment.at
            )
            ForEach(comment.replies.indices, id: \.self) { index in
                let reply = comment.replies[index]
                Remark(
                    author: reply.author, byAgent: reply.byAgent, text: reply.body, at: reply.at)
            }
            HStack(spacing: 8) {
                if comment.resolved {
                    Text("Resolved").type(13.5).foregroundStyle(Theme.muted).padding(.trailing, 4)
                    Button("Reopen", action: onSettle)
                } else {
                    Button("Reply", action: onReply)
                    Button("Resolve", action: onSettle)
                }
            }
            .buttonStyle(
                OutlineButtonStyle(height: 40, size: 15, weight: .semibold, ink: Theme.text)
            )
            .padding(.leading, 41)
        }
        .padding(.top, 14)
    }
}

private struct Remark: View {
    @Environment(SyncClient.self) private var client
    let author: String
    let byAgent: Bool
    let text: String
    let at: Int

    private var signer: String {
        if !author.isEmpty { return author }
        return byAgent ? "Agent" : "Owner"
    }

    var body: some View {
        let chief = client.workspace.settings.chief
        HStack(alignment: .top, spacing: 11) {
            if byAgent, author == chief.displayName {
                ChiefAvatar(avatar: chief.avatar, size: 28).frame(width: 30, height: 30)
            } else {
                Text(signer.prefix(1).uppercased())
                    .type(13.5, .bold)
                    .foregroundStyle(Theme.text2)
                    .frame(width: 30, height: 30)
                    .background(Theme.chip, in: .circle)
                    .accessibilityHidden(true)
            }
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 4) {
                    Text(signer).type(14.5, .semibold).foregroundStyle(Theme.text)
                    Ticking(every: 60) { now in
                        Text("· \(Moment.ago(at, now: now))").type(13)
                            .foregroundStyle(Theme.muted)
                    }
                }
                Text(text).type(15.5).lineSpacing(3).foregroundStyle(Theme.text)
            }
            Spacer(minLength: 0)
        }
        .accessibilityElement(children: .combine)
    }
}

private struct CommentBox: View {
    let prompt: LocalizedStringKey
    @Binding var text: String
    @FocusState.Binding var isTyping: Bool
    let isSending: Bool
    let onSend: () -> Void

    var body: some View {
        HStack(spacing: 6) {
            TextField(
                prompt, text: $text, prompt: Text(prompt).foregroundStyle(Theme.muted),
                axis: .vertical
            )
            .type(16)
            .foregroundStyle(Theme.text)
            .lineLimit(1...4)
            .focused($isTyping)
            .disabled(isSending)
            .padding(.vertical, 14)
            Button(action: onSend) {
                Icon("send", 18)
                    .foregroundStyle(text.isEmpty ? Theme.text3 : .white)
                    .frame(width: 40, height: 40)
                    .background(text.isEmpty ? .clear : Theme.blueButton, in: .circle)
                    .contentShape(.circle.inset(by: -4))
            }
            .buttonStyle(.plain)
            .disabled(text.isEmpty || isSending)
            .accessibilityLabel("Send comment")
        }
        .padding(.leading, 17)
        .padding(.trailing, 6)
        .background(Theme.composer, in: .rect(cornerRadius: 26))
        .overlay { RoundedRectangle(cornerRadius: 26).strokeBorder(Theme.composerBorder) }
        .padding(.horizontal, 10)
        .padding(.bottom, 4)
    }
}
