import HarnessLive
import HarnessPresentation
import HarnessProtocol
import HarnessSync
import SwiftUI

struct BrowserView: View {
    @Environment(SyncClient.self) private var client
    let agent: String

    var body: some View {
        if let session = client.workspace.browser.session(of: agent) {
            LiveBrowser(
                session: session,
                agent: client.workspace.agents.agents.first { $0.id == agent },
                stream: BrowserStream(endpoint: client.endpoint, path: session.streamPath))
        } else {
            ClosedBrowser()
        }
    }
}

private struct ClosedBrowser: View {
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(spacing: 18) {
            Text("This browser has closed.").type(16).foregroundStyle(Theme.text3)
            Button("Back") { dismiss() }.buttonStyle(OutlineButtonStyle(ink: Theme.text))
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Theme.canvas)
    }
}

private struct LiveBrowser: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var phase
    let session: Browser.Session
    let agent: Agents.Agent?
    @State var stream: BrowserStream
    @State private var viewport = Viewport()
    @State private var host = CGSize.zero
    @State private var hasMoved = false
    @State private var tookControl = false
    @State private var isAsking = false
    @State private var hasLeft = false

    private var hasControl: Bool { session.controller == .owner }

    var body: some View {
        VStack(spacing: 0) {
            AddressBar(
                url: session.url, isWhole: viewport.showsWholePage, onClose: { dismiss() }
            ) {
                hasMoved = true
                withAnimation(.easeOut(duration: 0.2)) {
                    if viewport.showsWholePage {
                        viewport.zoomIn(on: stream.activity)
                    } else {
                        viewport.showWholePage()
                    }
                }
            }
            stage
            if hasControl {
                KeyRow(send: stream.send) { control(false) }
            } else {
                BrowserFoot(
                    agent: agent,
                    profiles: client.workspace.settings.agents,
                    isAsking: isAsking
                ) { control(true) }
            }
        }
        .background(Theme.canvas)
        .background {
            KeyCatcher(isActive: hasControl, send: stream.send).frame(width: 1, height: 1)
        }
        .toast()
        .onAppear {
            hasLeft = false
            stream.start()
        }
        .onDisappear {
            hasLeft = true
            stream.stop()
            if tookControl, hasControl {
                app.perform(.browser(.releaseControl(agent: session.agent)))
            }
        }
        .onChange(of: hasControl, initial: true) { stream.hasControl = hasControl }
        .onChange(of: phase) { _, phase in
            switch phase {
            case .active: stream.start()
            case .background: stream.stop()
            default: break
            }
        }
        .onChange(of: stream.activity) { last, point in
            guard let point, !hasMoved, !viewport.showsWholePage, last == nil || !hasControl
            else { return }
            withAnimation(.easeOut(duration: 0.35)) { viewport.follow(point) }
        }
    }

    private var stage: some View {
        let page = viewport.pageFrame
        return Theme.stage
            .overlay(alignment: .topLeading) {
                VideoSurface(stream: stream)
                    .frame(width: page.width, height: page.height)
                    .offset(x: page.minX, y: page.minY)
            }
            .overlay {
                TouchPad(
                    viewport: $viewport, hasControl: hasControl, onTouch: { hasMoved = true },
                    send: stream.send)
            }
            .overlay(alignment: .topTrailing) {
                if !viewport.showsWholePage, !hasControl {
                    PageMap(stream: stream, visible: viewport.visible, size: stream.size)
                        .padding(12)
                        .allowsHitTesting(false)
                }
            }
            .overlay {
                if stream.isGone {
                    Text("This browser has closed.").type(16).foregroundStyle(Theme.text3)
                } else if !stream.isLive {
                    ProgressView().accessibilityLabel("Connecting to the browser")
                }
            }
            .clipped()
            .overlay {
                if hasControl { Rectangle().strokeBorder(Theme.blue, lineWidth: 2.5) }
            }
            .overlay(alignment: .bottom) {
                Presence(
                    text: hasControl
                        ? "You have control"
                        : "\(agent?.name ?? session.agent) is using the browser"
                )
                .padding(.bottom, 16)
            }
            .onGeometryChange(for: CGSize.self) {
                $0.size
            } action: {
                host = $0
            }
            .onChange(of: Layout(host: host, page: stream.size), initial: true) { _, layout in
                viewport.layout(host: layout.host, page: layout.page, around: stream.activity)
            }
            .accessibilityElement(children: .contain)
            .accessibilityLabel("\(agent?.name ?? session.agent)'s page, \(session.title)")
    }

    private struct Layout: Equatable {
        let host: CGSize
        let page: CGSize
    }

    private func control(_ take: Bool) {
        isAsking = true
        Task {
            let id = session.agent
            if await app.attempt(
                .browser(take ? .takeControl(agent: id) : .releaseControl(agent: id)))
            {
                tookControl = take
                if take, hasLeft { app.perform(.browser(.releaseControl(agent: id))) }
            }
            isAsking = false
        }
    }
}

private struct AddressBar: View {
    let url: String
    let isWhole: Bool
    let onClose: () -> Void
    let onFit: () -> Void

    var body: some View {
        let address = Prose.address(url)
        HStack(spacing: 2) {
            IconButton(icon: "close", label: "Close browser", size: 18, action: onClose)
            HStack(spacing: 7) {
                if url.hasPrefix("https:") { Icon("lock", 13).foregroundStyle(Theme.muted) }
                HStack(spacing: 0) {
                    Text(address.host).foregroundStyle(Theme.text).layoutPriority(1)
                    Text(address.path).foregroundStyle(Theme.muted)
                }
                .type(14.5)
                .lineLimit(1)
                .truncationMode(.middle)
            }
            .padding(.horizontal, 12)
            .frame(maxWidth: .infinity, minHeight: 38)
            .background(Theme.search, in: .rect(cornerRadius: 12))
            .accessibilityElement(children: .combine)
            IconButton(
                icon: "fit", label: isWhole ? "Zoom in" : "See the whole page", action: onFit)
        }
        .padding(.horizontal, 4)
        .frame(minHeight: 54)
    }
}

private struct Presence: View {
    let text: LocalizedStringKey

    var body: some View {
        HStack(spacing: 8) {
            Pulse(color: Color(hex: 0x7fcf9d))
            Text(text).type(14, .medium)
        }
        .foregroundStyle(Color(hex: 0xf7f4ea))
        .padding(.leading, 12)
        .padding(.trailing, 14)
        .frame(minHeight: 36)
        .background(Color(hex: 0x171812), in: .capsule)
        .shadow(color: .black.opacity(0.28), radius: 11, y: 8)
        .allowsHitTesting(false)
    }
}

private struct PageMap: View {
    let stream: BrowserStream
    let visible: CGRect
    let size: CGSize

    var body: some View {
        let height = 108 * size.height / max(size.width, 1)
        VideoSurface(stream: stream)
            .frame(width: 108, height: height)
            .overlay(alignment: .topLeading) {
                RoundedRectangle(cornerRadius: 3)
                    .fill(Theme.blue.opacity(0.12))
                    .strokeBorder(Theme.blue, lineWidth: 1.5)
                    .frame(width: visible.width * 108, height: visible.height * height)
                    .offset(x: visible.minX * 108, y: visible.minY * height)
            }
            .clipShape(.rect(cornerRadius: 9))
            .overlay {
                RoundedRectangle(cornerRadius: 9)
                    .strokeBorder(Color(hex: 0x171812).opacity(0.16))
            }
            .shadow(color: .black.opacity(0.22), radius: 10, y: 8)
            .accessibilityHidden(true)
    }
}

private struct BrowserFoot: View {
    let agent: Agents.Agent?
    let profiles: [Settings.AgentProfile]
    let isAsking: Bool
    let onTake: () -> Void

    var body: some View {
        HStack(spacing: 11) {
            if let agent {
                DeployedAvatar(
                    agent: agent, profiles: profiles, size: 38, isAnimated: agent.isActive)
                VStack(alignment: .leading, spacing: 0) {
                    HStack(spacing: 7) {
                        Text(agent.name).type(16, .bold).foregroundStyle(Theme.text)
                            .lineLimit(1)
                            .truncationMode(.tail)
                        FolderChip(folder: agent.folder)
                            .layoutPriority(1)
                    }
                    HStack(spacing: 5) {
                        Icon("key", 13)
                        Text("Shared session").type(13)
                    }
                    .foregroundStyle(Theme.muted)
                }
                .lineLimit(1)
            }
            Spacer(minLength: 0)
            Button(action: onTake) {
                HStack(spacing: 8) {
                    Icon("pointer", 15)
                    Text("Take control")
                }
                .padding(.leading, 13)
                .padding(.trailing, 16)
            }
            .buttonStyle(ActionButtonStyle(kind: .go, height: 46))
            .fixedSize()
            .disabled(isAsking)
        }
        .padding(.horizontal, 16)
        .padding(.top, 12)
        .padding(.bottom, 6)
    }
}

private struct KeyRow: View {
    let send: ([StreamInput]) -> Void
    let onRelease: () -> Void

    var body: some View {
        HStack(spacing: 6) {
            key("Esc", "Escape", .escape)
            key("Tab", "Tab key", .tab)
            key("←", "Left arrow", .left)
            key("→", "Right arrow", .right)
            Spacer(minLength: 0)
            Button("Give back control", action: onRelease)
                .buttonStyle(OutlineButtonStyle(size: 15, weight: .semibold, ink: Theme.text))
        }
        .padding(.horizontal, 8)
        .frame(minHeight: 54)
    }

    private func key(_ text: String, _ label: LocalizedStringKey, _ code: Keysym) -> some View {
        Button {
            send(StreamInput.press(code))
        } label: {
            Text(text)
                .type(15, .medium)
                .foregroundStyle(Theme.text2)
                .padding(.horizontal, 9)
                .frame(minWidth: 40, minHeight: 38)
                .background(Theme.chip, in: .rect(cornerRadius: 10))
                .contentShape(.rect.inset(by: -3))
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
    }
}
