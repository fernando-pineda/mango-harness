import AVFoundation
import AVKit
import HarnessPresentation
import HarnessProtocol
import HarnessSync
import PDFKit
import QuickLook
import SwiftUI

struct ChatMediaItem: Identifiable, Equatable {
    enum Source: Equatable {
        case attachment(Chat.Attachment)
        case localFile(FileTarget)
        case remoteURL(URL)
    }

    let id: String
    let name: String
    let mime: String?
    let size: UInt64?
    let kind: MediaKind?
    let isSvg: Bool
    let source: Source

    init(attachment: Chat.Attachment) {
        self.id = "att:\(attachment.id)"
        self.name = attachment.name
        self.mime = attachment.mime.isEmpty ? nil : attachment.mime
        self.size = attachment.size > 0 ? UInt64(attachment.size) : nil
        self.kind = MediaKind.classify(name: attachment.name, mime: attachment.mime)
        self.isSvg =
            attachment.mime.lowercased().hasPrefix("image/svg")
            || attachment.name.lowercased().hasSuffix(".svg")
        self.source = .attachment(attachment)
    }

    init(fileMedia: InlineFileMedia) {
        self.id = fileMedia.id
        self.name = fileMedia.displayName
        self.size = nil
        self.kind = fileMedia.kind
        switch fileMedia.source {
        case .localFile(let target):
            self.mime = InlineMediaStripView.guessVideoMime(for: target.fileName)
            self.isSvg = target.fileName.lowercased().hasSuffix(".svg")
            self.source = .localFile(target)
        case .remoteURL(let url):
            self.mime = InlineMediaStripView.guessVideoMime(for: url.lastPathComponent)
            self.isSvg = url.pathExtension.lowercased() == "svg"
            self.source = .remoteURL(url)
        }
    }

    var externalURL: URL? {
        if case .remoteURL(let url) = source { return url }
        return nil
    }

    var previewPath: String {
        switch (source, kind) {
        case (.attachment(let att), .image):
            att.path
        case (.attachment(let att), .video), (.attachment(let att), .pdf):
            "\(att.path)/thumb"
        case (.attachment(let att), _):
            att.path
        case (.localFile(let target), .image):
            SyncClient.fsMediaPath(for: target.path)
        case (.localFile(let target), .video), (.localFile(let target), .pdf):
            SyncClient.fsPreviewPath(for: target.path, page: 1)
        case (.localFile(let target), _):
            SyncClient.fsMediaPath(for: target.path)
        case (.remoteURL(let url), _):
            url.absoluteString
        }
    }

    var streamPath: String {
        switch source {
        case .attachment(let att): att.path
        case .localFile(let target): SyncClient.fsMediaStreamPath(for: target.path)
        case .remoteURL(let url): url.absoluteString
        }
    }

    var fullImagePath: String {
        switch source {
        case .attachment(let att): att.path
        case .localFile(let target): SyncClient.fsMediaPath(for: target.path)
        case .remoteURL(let url): url.absoluteString
        }
    }
}

struct InlineMediaStripView: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    let items: [ChatMediaItem]
    let alignment: HorizontalAlignment

    @State private var fullImage: ChatMediaItem?
    @State private var playingVideo: VideoViewerItem?
    @State private var viewingPdf: PdfViewerItem?
    @State private var previewFile: URL?

    private struct VideoViewerItem: Identifiable {
        let id = UUID()
        let player: AVPlayer
    }

    private struct PdfViewerItem: Identifiable {
        let id = UUID()
        let title: String
        let url: URL
    }

    static func guessVideoMime(for fileName: String) -> String? {
        switch (fileName as NSString).pathExtension.lowercased() {
        case "mp4": "video/mp4"
        case "mov": "video/quicktime"
        case "m4v": "video/x-m4v"
        case "webm": "video/webm"
        case "mkv": "video/x-matroska"
        case "avi": "video/x-msvideo"
        default: nil
        }
    }

    static func streamingPlayerWithLoader(
        client: SyncClient, path: String, mime: String? = nil
    ) -> (player: AVPlayer, loader: AuthenticatedMediaResourceLoader)? {
        guard
            let built = AuthenticatedMediaResourceLoader.makeAuthenticatedAsset(
                endpoint: client.endpoint, path: path, mimeHint: mime)
        else { return nil }
        let player = AVPlayer(playerItem: AVPlayerItem(asset: built.asset))
        return (player, built.loader)
    }

    static func streamingPlayer(
        client: SyncClient, path: String, mime: String? = nil
    ) -> AVPlayer? {
        streamingPlayerWithLoader(client: client, path: path, mime: mime)?.player
    }

    static func remoteStreamingPlayer(url: URL, mime: String? = nil) -> AVPlayer? {
        guard let scheme = url.scheme?.lowercased(), scheme == "https" || scheme == "http" else {
            return nil
        }
        let asset = AVURLAsset(url: url)
        return AVPlayer(playerItem: AVPlayerItem(asset: asset))
    }

    @Environment(\.openURL) private var openURL

    private var isImageGallery: Bool {
        items.count > 1 && items.allSatisfy { $0.kind == .image && !$0.isSvg }
    }

    var body: some View {
        Group {
            if isImageGallery {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(alignment: .bottom, spacing: 8) {
                        ForEach(items) { item in
                            InlineImageCard(item: item, maxWidth: 200, maxHeight: 280) {
                                fullImage = item
                            }
                        }
                    }
                }
            } else {
                VStack(alignment: alignment, spacing: 8) {
                    ForEach(items) { item in
                        switch item.kind {
                        case .image where item.isSvg:
                            fileChip(item)
                        case .image:
                            InlineImageCard(item: item, maxWidth: 260, maxHeight: 280) {
                                fullImage = item
                            }
                        case .video:
                            InlineVideoCard(
                                item: item,
                                onExpand: { player in
                                    playingVideo = VideoViewerItem(player: player)
                                },
                                onOpenExternally: {
                                    Task { await openVideoExternally(item) }
                                }
                            )
                        case .audio:
                            InlineAudioCard(item: item)
                        case .pdf:
                            pdfCard(item)
                        case nil:
                            fileChip(item)
                        }
                    }
                }
            }
        }
        .sheet(item: $fullImage) { item in
            NavigationStack {
                Group {
                    if let url = item.externalURL {
                        RemoteZoomableImage(url: url, label: item.name)
                    } else {
                        RemoteZoomableImage(path: item.fullImagePath, label: item.name)
                    }
                }
                .background(Color.black)
                .ignoresSafeArea(edges: .bottom)
                .navigationTitle(item.name)
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    if let url = item.externalURL {
                        ToolbarItemGroup(placement: .topBarLeading) {
                            Link("Open link", destination: url)
                            Button("Copy") {
                                UIPasteboard.general.string = url.absoluteString
                                app.notify("Copied")
                            }
                        }
                    }
                    ToolbarItem(placement: .topBarTrailing) {
                        Button("Close") { fullImage = nil }
                    }
                }
            }
            .preferredColorScheme(.dark)
        }
        .sheet(item: $playingVideo) { item in
            VideoPlayer(player: item.player)
                .ignoresSafeArea()
                .onDisappear { item.player.pause() }
        }
        .sheet(item: $viewingPdf) { item in
            NavigationStack {
                PDFKitRepresentable(url: item.url)
                    .ignoresSafeArea(edges: .bottom)
                    .navigationTitle(item.title)
                    .navigationBarTitleDisplayMode(.inline)
                    .toolbar {
                        ToolbarItem(placement: .topBarTrailing) {
                            Button("Close") { viewingPdf = nil }
                        }
                    }
            }
        }
        .quickLookPreview($previewFile)
    }

    private func openVideoExternally(_ item: ChatMediaItem) async {
        switch item.source {
        case .remoteURL(let url):
            openURL(url)
        case .attachment, .localFile:
            do {
                previewFile = try await downloadItem(item)
            } catch {
                app.notify("Could not load \(item.name).")
            }
        }
    }

    private func pdfCard(_ item: ChatMediaItem) -> some View {
        Button {
            Task { await openPdf(item) }
        } label: {
            VStack(spacing: 0) {
                ZStack {
                    RemoteImage(path: item.previewPath, detail: 512, contentMode: .fit)
                        .background(Color.white)
                }
                .frame(width: 224, height: 156)
                .clipped()

                HStack(spacing: 7) {
                    Text("PDF")
                        .mono(10, .semibold)
                        .foregroundStyle(Theme.red)
                        .padding(.horizontal, 5)
                        .padding(.vertical, 2)
                        .background(Theme.red.opacity(0.14), in: .rect(cornerRadius: 4))
                    VStack(alignment: .leading, spacing: 1) {
                        Text(verbatim: item.name)
                            .type(12.5, .medium)
                            .foregroundStyle(Theme.text)
                            .lineLimit(1)
                        if let size = item.size {
                            Text(
                                verbatim: ByteCountFormatter.string(
                                    fromByteCount: Int64(size), countStyle: .file)
                            )
                            .type(11)
                            .foregroundStyle(Theme.muted)
                        }
                    }
                    Spacer(minLength: 4)
                    Image(systemName: "arrow.up.left.and.arrow.down.right")
                        .font(.system(size: 12))
                        .foregroundStyle(Theme.text3)
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 8)
                .background(Theme.composer)
            }
            .frame(width: 224)
            .clipShape(.rect(cornerRadius: 14))
            .overlay {
                RoundedRectangle(cornerRadius: 14)
                    .strokeBorder(Theme.composerBorder)
            }
        }
        .buttonStyle(.plain)
        .accessibilityLabel("PDF · \(item.name)")
    }

    private func fileChip(_ item: ChatMediaItem) -> some View {
        Button {
            Task { await openOther(item) }
        } label: {
            HStack(spacing: 7) {
                Image(systemName: "doc.text")
                    .font(.system(size: 14))
                    .foregroundStyle(Theme.text2)
                Text(verbatim: item.name)
                    .type(13, .medium)
                    .foregroundStyle(Theme.text)
                    .lineLimit(1)
                if let size = item.size {
                    Text(
                        verbatim: ByteCountFormatter.string(
                            fromByteCount: Int64(size), countStyle: .file)
                    )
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

    private func downloadItem(_ item: ChatMediaItem) async throws -> URL {
        switch item.source {
        case .attachment(let attachment):
            try await client.downloadAttachment(attachment)
        case .localFile(let target):
            try await client.downloadRemoteMedia(path: target.path, fileName: target.fileName)
        case .remoteURL(let url):
            url
        }
    }

    private func openPdf(_ item: ChatMediaItem) async {
        do {
            let url = try await downloadItem(item)
            viewingPdf = PdfViewerItem(title: item.name, url: url)
        } catch {
            app.notify("Could not load \(item.name).")
        }
    }

    private func openOther(_ item: ChatMediaItem) async {
        switch item.source {
        case .localFile(let target):
            app.viewingFile = target
        case .remoteURL(let url):
            openURL(url)
        case .attachment(let attachment):
            do {
                previewFile = try await client.downloadAttachment(attachment)
            } catch {
                app.notify("Could not load \(attachment.name).")
            }
        }
    }
}

private struct InlineImageCard: View {
    @Environment(\.openURL) private var openURL
    let item: ChatMediaItem
    let maxWidth: CGFloat
    let maxHeight: CGFloat
    let onTap: () -> Void
    @State private var naturalSize: CGSize?
    @State private var failed = false

    private var fittedSize: CGSize {
        guard let size = naturalSize, size.width > 0, size.height > 0 else {
            return CGSize(width: min(maxWidth, 210), height: 156)
        }
        let scale = min(maxWidth / size.width, maxHeight / size.height, 1.0)
        return CGSize(
            width: max(size.width * scale, 84),
            height: max(size.height * scale, 64))
    }

    var body: some View {
        if failed, let url = item.externalURL {
            Button {
                openURL(url)
            } label: {
                HStack(spacing: 7) {
                    Image(systemName: "photo")
                        .font(.system(size: 14))
                        .foregroundStyle(Theme.text2)
                    Text(verbatim: item.name)
                        .type(13, .medium)
                        .foregroundStyle(Theme.text)
                        .lineLimit(1)
                    Image(systemName: "arrow.up.right")
                        .font(.system(size: 11, weight: .medium))
                        .foregroundStyle(Theme.muted)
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
            .accessibilityLabel(item.name)
        } else {
            let size = fittedSize
            Button(action: onTap) {
                Group {
                    if let url = item.externalURL {
                        RemoteImage(
                            url: url, detail: 720, contentMode: .fit,
                            onLoad: {
                                failed = false
                                naturalSize = $0
                            },
                            onFailure: { failed = true })
                    } else {
                        RemoteImage(path: item.previewPath, detail: 720, contentMode: .fit) {
                            naturalSize = $0
                        }
                    }
                }
                .frame(width: size.width, height: size.height)
                .background(Theme.bubble.opacity(0.5))
                .clipShape(.rect(cornerRadius: 14))
                .overlay {
                    RoundedRectangle(cornerRadius: 14)
                        .strokeBorder(Theme.composerBorder)
                }
            }
            .buttonStyle(.plain)
            .accessibilityLabel(item.name)
        }
    }
}

struct InlineVideoCard: View {
    @Environment(SyncClient.self) private var client
    let item: ChatMediaItem
    let onExpand: (AVPlayer) -> Void
    let onOpenExternally: () -> Void

    private enum Phase: Equatable {
        case idle
        case loading
        case playing
        case paused
        case ended
        case failed(String)
    }

    @State private var player: AVPlayer?
    @State private var loader: AuthenticatedMediaResourceLoader?
    @State private var sessionID = UUID()
    @State private var phase: Phase = .idle
    @State private var elapsed: Double = 0
    @State private var duration: Double = 0
    @State private var isMuted = false
    @State private var hasAudioTrack = true
    @State private var checkedAudioForItem: ObjectIdentifier?
    @State private var expandedToSheet = false
    @State private var isReplaying = false
    @State private var usedLocalFallback = false
    @State private var isFallingBack = false

    private let cardWidth: CGFloat = 268
    private let stageHeight: CGFloat = 156

    var body: some View {
        Group {
            switch phase {
            case .idle:
                idlePoster
            case .failed(let detail):
                errorView(detail)
            case .loading, .playing, .paused, .ended:
                activePlayer
            }
        }
        .frame(width: cardWidth)
        .clipShape(.rect(cornerRadius: 14))
        .overlay {
            RoundedRectangle(cornerRadius: 14)
                .strokeBorder(Theme.composerBorder)
        }
        .task(id: sessionID) {
            await observePlayback()
        }
        .onDisappear {
            if !expandedToSheet {
                player?.pause()
                if case .playing = phase {
                    phase = .paused
                }
            }
            expandedToSheet = false
        }
    }

    @ViewBuilder
    private var posterBackground: some View {
        if let url = item.externalURL {
            RemoteImage(url: url, detail: 480)
                .background(Theme.bubble)
        } else {
            RemoteImage(path: item.previewPath, detail: 480)
                .background(Theme.bubble)
        }
    }

    private var idlePoster: some View {
        ZStack(alignment: .bottom) {
            Button {
                startPlayback()
            } label: {
                ZStack {
                    posterBackground
                    Color.black.opacity(0.28)
                    Image(systemName: "play.fill")
                        .font(.system(size: 18))
                        .foregroundStyle(.white)
                        .frame(width: 44, height: 44)
                        .background(.black.opacity(0.66), in: .circle)
                        .overlay(
                            Circle()
                                .strokeBorder(.white.opacity(0.18), lineWidth: 1)
                        )
                }
                .frame(width: cardWidth, height: stageHeight)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("\(item.name), \(String(localized: "Play"))")

            HStack(spacing: 6) {
                Text("Video")
                    .mono(10, .semibold)
                    .foregroundStyle(.white.opacity(0.92))
                    .padding(.horizontal, 5)
                    .padding(.vertical, 2)
                    .background(.white.opacity(0.16), in: .rect(cornerRadius: 4))
                Text(verbatim: item.name)
                    .type(12, .medium)
                    .foregroundStyle(.white)
                    .lineLimit(1)
                Spacer(minLength: 0)
                if let size = item.size {
                    Text(
                        verbatim: ByteCountFormatter.string(
                            fromByteCount: Int64(size), countStyle: .file)
                    )
                    .type(11)
                    .foregroundStyle(.white.opacity(0.8))
                }
                Button {
                    expandVideo()
                } label: {
                    Image(systemName: "arrow.up.left.and.arrow.down.right")
                        .font(.system(size: 11, weight: .medium))
                        .foregroundStyle(.white)
                        .frame(width: 32, height: 32)
                        .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Fullscreen")
            }
            .padding(.leading, 8)
            .padding(.trailing, 2)
            .padding(.vertical, 2)
            .background(.black.opacity(0.64), in: .rect(cornerRadius: 8))
            .padding(8)
        }
        .frame(width: cardWidth, height: stageHeight)
    }

    private var activePlayer: some View {
        VStack(spacing: 0) {
            ZStack {
                Color.black
                if let player {
                    AVPlayerLayerView(player: player)
                }
                if case .loading = phase {
                    posterBackground
                        .opacity(0.45)
                    HStack(spacing: 7) {
                        ProgressView()
                            .tint(.white)
                            .controlSize(.small)
                        Text("Loading video...")
                            .type(12, .medium)
                            .foregroundStyle(.white)
                    }
                    .padding(.horizontal, 10)
                    .padding(.vertical, 6)
                    .background(.black.opacity(0.72), in: .capsule)
                } else if phase == .paused || phase == .ended {
                    Color.black.opacity(0.22)
                    Image(systemName: phase == .ended ? "arrow.counterclockwise" : "play.fill")
                        .font(.system(size: 18))
                        .foregroundStyle(.white)
                        .frame(width: 44, height: 44)
                        .background(.black.opacity(0.66), in: .circle)
                        .overlay(
                            Circle()
                                .strokeBorder(.white.opacity(0.18), lineWidth: 1)
                        )
                }
            }
            .frame(width: cardWidth, height: stageHeight)
            .contentShape(.rect)
            .onTapGesture {
                togglePlayback()
            }

            controlsBar
        }
        .background(Color.black)
    }

    private var controlsBar: some View {
        let compact = cardWidth < 290
        return HStack(spacing: compact ? 6 : 8) {
            Button {
                togglePlayback()
            } label: {
                Image(
                    systemName: (phase == .playing || phase == .loading)
                        ? "pause.fill"
                        : (phase == .ended ? "arrow.counterclockwise" : "play.fill")
                )
                .font(.system(size: 13))
                .foregroundStyle(.white)
                .frame(width: 32, height: 32)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(
                (phase == .playing || phase == .loading)
                    ? "Pause"
                    : (phase == .ended ? "Replay" : "Play"))

            GeometryReader { geo in
                let fraction = duration > 0 ? min(max(elapsed / duration, 0), 1) : 0
                ZStack(alignment: .leading) {
                    Capsule()
                        .fill(.white.opacity(0.24))
                        .frame(height: 5)
                    Capsule()
                        .fill(Theme.blue)
                        .frame(width: geo.size.width * fraction, height: 5)
                }
                .frame(maxHeight: .infinity)
                .contentShape(.rect)
                .gesture(
                    DragGesture(minimumDistance: 0)
                        .onChanged { value in
                            seek(toFraction: value.location.x / max(geo.size.width, 1))
                        }
                )
            }
            .frame(height: 28)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("Seek")
            .accessibilityValue(fullTimeText)
            .accessibilityAdjustableAction { direction in
                guard duration > 0 else { return }
                let step = 0.05
                let currentFrac = min(max(elapsed / duration, 0), 1)
                switch direction {
                case .increment:
                    seek(toFraction: currentFrac + step)
                case .decrement:
                    seek(toFraction: currentFrac - step)
                @unknown default:
                    break
                }
            }

            Text(verbatim: compact ? formatTime(elapsed) : fullTimeText)
                .mono(10)
                .foregroundStyle(.white.opacity(0.76))
                .lineLimit(1)
                .fixedSize(horizontal: true, vertical: false)

            Button {
                isMuted.toggle()
                player?.isMuted = isMuted
            } label: {
                Image(
                    systemName: (isMuted || !hasAudioTrack)
                        ? "speaker.slash.fill" : "speaker.wave.2.fill"
                )
                .font(.system(size: 12))
                .foregroundStyle(hasAudioTrack ? .white : .white.opacity(0.38))
                .frame(width: 32, height: 32)
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .disabled(!hasAudioTrack)
            .accessibilityLabel(isMuted ? "Unmute" : "Mute")

            Button {
                expandVideo()
            } label: {
                Image(systemName: "arrow.up.left.and.arrow.down.right")
                    .font(.system(size: 12))
                    .foregroundStyle(.white)
                    .frame(width: 32, height: 32)
                    .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Fullscreen")
        }
        .padding(.horizontal, compact ? 6 : 10)
        .frame(height: 40)
        .background(.black.opacity(0.84))
    }

    private func errorView(_ detail: String) -> some View {
        VStack(spacing: 10) {
            VStack(spacing: 4) {
                Image(systemName: "exclamationmark.circle.fill")
                    .font(.system(size: 20))
                    .foregroundStyle(Theme.red)
                Text("Could not play video")
                    .type(13, .semibold)
                    .foregroundStyle(Theme.text)
                if !detail.isEmpty {
                    Text(verbatim: detail)
                        .type(11.5)
                        .foregroundStyle(Theme.muted)
                        .multilineTextAlignment(.center)
                        .lineLimit(3)
                }
                Text(verbatim: item.name)
                    .mono(10.5)
                    .foregroundStyle(Theme.text3)
                    .lineLimit(1)
            }
            HStack(spacing: 8) {
                Button {
                    startPlayback()
                } label: {
                    Label("Retry", systemImage: "arrow.clockwise")
                        .type(12, .medium)
                        .foregroundStyle(Theme.text)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 6)
                        .background(Theme.bubble, in: .rect(cornerRadius: 8))
                }
                .buttonStyle(.plain)

                Button {
                    onOpenExternally()
                } label: {
                    Label("Open externally", systemImage: "arrow.up.right.square")
                        .type(12, .medium)
                        .foregroundStyle(Theme.text)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 6)
                        .background(Theme.bubble, in: .rect(cornerRadius: 8))
                }
                .buttonStyle(.plain)
            }
        }
        .padding(14)
        .frame(width: cardWidth)
        .frame(minHeight: stageHeight)
        .background(Theme.composer)
    }

    private var fullTimeText: String {
        if duration > 0 {
            return "\(formatTime(elapsed)) / \(formatTime(duration))"
        }
        return formatTime(elapsed)
    }

    private func seek(toFraction raw: Double) {
        guard let player, duration > 0 else { return }
        let frac = min(max(raw, 0), 1)
        let target = duration * frac
        player.seek(to: CMTime(seconds: target, preferredTimescale: 600))
        elapsed = target
    }

    private func formatTime(_ seconds: Double) -> String {
        guard seconds.isFinite, seconds > 0 else { return "0:00" }
        let total = Int(seconds.rounded())
        let hours = total / 3600
        let mins = (total % 3600) / 60
        let secs = total % 60
        if hours > 0 {
            return String(format: "%d:%02d:%02d", hours, mins, secs)
        }
        return String(format: "%d:%02d", mins, secs)
    }

    private func makePlayerWithLoader() -> (
        player: AVPlayer, loader: AuthenticatedMediaResourceLoader?
    )? {
        if let url = item.externalURL {
            guard let player = InlineMediaStripView.remoteStreamingPlayer(url: url, mime: item.mime)
            else { return nil }
            return (player, nil)
        }
        guard client.link == .online else { return nil }
        return InlineMediaStripView.streamingPlayerWithLoader(
            client: client, path: item.streamPath, mime: item.mime)
    }

    private func configureAudioSession() {
        do {
            let session = AVAudioSession.sharedInstance()
            try session.setCategory(.playback, mode: .moviePlayback)
            try session.setActive(true)
        } catch {
            AuthenticatedMediaResourceLoader.logInlineVideoEvent(
                "Audio session configuration failed: \(error.localizedDescription)")
        }
    }

    private func startPlayback() {
        player?.pause()
        loader?.invalidate()
        loader = nil
        elapsed = 0
        duration = 0
        isReplaying = false
        usedLocalFallback = false
        isFallingBack = false
        hasAudioTrack = true
        checkedAudioForItem = nil

        if item.externalURL == nil,
            !AuthenticatedMediaResourceLoader.isNativelySupportedVideoExtension(item.name)
        {
            player = nil
            phase = .failed(String(localized: "Unsupported media format."))
            return
        }

        guard let built = makePlayerWithLoader() else {
            player = nil
            phase = .failed(String(localized: "Connect to the daemon to play this video."))
            return
        }
        configureAudioSession()
        built.player.isMuted = isMuted
        player = built.player
        loader = built.loader
        phase = .loading
        sessionID = UUID()
        built.player.play()
    }

    private func togglePlayback() {
        guard let player else {
            startPlayback()
            return
        }
        switch phase {
        case .playing, .loading:
            player.pause()
            phase = .paused
        case .ended:
            isReplaying = true
            elapsed = 0
            phase = .loading
            Task {
                await player.seek(to: .zero)
                isReplaying = false
                configureAudioSession()
                player.play()
            }
        case .paused:
            configureAudioSession()
            player.play()
            if player.currentItem?.status == .readyToPlay {
                phase = .playing
            } else {
                phase = .loading
            }
        case .idle, .failed:
            startPlayback()
        }
    }

    private func expandVideo() {
        if let player {
            configureAudioSession()
            expandedToSheet = true
            onExpand(player)
            return
        }
        if item.externalURL == nil,
            !AuthenticatedMediaResourceLoader.isNativelySupportedVideoExtension(item.name)
        {
            phase = .failed(String(localized: "Unsupported media format."))
            return
        }
        guard let built = makePlayerWithLoader() else {
            phase = .failed(String(localized: "Connect to the daemon to play this video."))
            return
        }
        configureAudioSession()
        built.player.isMuted = isMuted
        player = built.player
        loader = built.loader
        usedLocalFallback = false
        isFallingBack = false
        hasAudioTrack = true
        checkedAudioForItem = nil
        phase = .loading
        sessionID = UUID()
        expandedToSheet = true
        built.player.play()
        onExpand(built.player)
    }

    private func localizedFsError(_ error: FsReadError) -> String {
        switch error {
        case .offline: String(localized: "Offline. Connect to the daemon to read files.")
        case .notFound: String(localized: "File not found.")
        case .outsideAllowed: String(localized: "This path is outside allowed project folders.")
        case .permissionDenied: String(localized: "Permission denied for this file.")
        case .isDirectory: String(localized: "This path is a directory.")
        case .notAFile: String(localized: "This path is not a regular file.")
        case .invalidPath: String(localized: "Invalid file path.")
        case .unsupportedMedia: String(localized: "Unsupported media format.")
        case .tooLarge: String(localized: "This media file exceeds the preview size limit.")
        case .unreadable: String(localized: "Could not play video")
        }
    }

    private func localizedStreamFailure(_ failure: MediaStreamError) -> String {
        switch failure {
        case .fsError(let err):
            localizedFsError(err)
        case .unsupportedFormat:
            String(localized: "Unsupported media format.")
        case .contentChanged:
            String(localized: "The media file changed while playing. Retry to reload it.")
        case .httpStatus(401):
            String(localized: "Authentication required to play this media.")
        case .httpStatus(404):
            String(localized: "File not found.")
        case .httpStatus(403):
            String(localized: "Permission denied for this file.")
        case .httpStatus(413):
            String(localized: "This media file exceeds the preview size limit.")
        case .httpStatus(415):
            String(localized: "Unsupported media format.")
        case .httpStatus(416):
            String(localized: "Could not read the requested media range.")
        case .httpStatus(500...599):
            String(localized: "The daemon could not stream this media right now.")
        default:
            String(localized: "Could not play video")
        }
    }

    private func handlePlaybackFailure(
        item currentItem: AVPlayerItem?,
        player: AVPlayer,
        explicitError: Error?,
        reason: String
    ) async {
        guard !isFallingBack else { return }
        if case .failed = phase { return }

        let logEvents = (currentItem?.errorLog()?.events ?? []).map {
            (status: $0.errorStatusCode, domain: $0.errorDomain, comment: $0.errorComment)
        }
        let loaderFailure = loader?.currentFailure()
        let diagnostic = AuthenticatedMediaResourceLoader.formatDiagnosticError(
            itemError: explicitError ?? currentItem?.error,
            playerError: player.error,
            errorLogEvents: logEvents,
            loaderFailure: loaderFailure
        )
        AuthenticatedMediaResourceLoader.logInlineVideoEvent(
            "InlineVideo failure [\(reason)] name=\(item.name) fallback=\(usedLocalFallback) \(diagnostic)"
        )
        player.pause()

        if item.externalURL == nil,
            !usedLocalFallback,
            !(loaderFailure?.isTerminalServerOrFormatError ?? false)
        {
            await attemptLocalFallback(loaderFailure: loaderFailure)
            return
        }

        loader?.invalidate()
        loader = nil
        if let loaderFailure {
            phase = .failed(localizedStreamFailure(loaderFailure))
        } else if let message = (explicitError ?? currentItem?.error ?? player.error)?
            .localizedDescription, !message.isEmpty
        {
            phase = .failed(message)
        } else {
            phase = .failed(String(localized: "Could not play video"))
        }
    }

    private func attemptLocalFallback(loaderFailure: MediaStreamError?) async {
        usedLocalFallback = true
        isFallingBack = true
        phase = .loading
        loader?.invalidate()
        loader = nil
        defer { isFallingBack = false }

        guard client.link == .online else {
            phase = .failed(String(localized: "Connect to the daemon to play this video."))
            return
        }

        do {
            let localURL: URL
            switch item.source {
            case .attachment(let attachment):
                if let knownSize = item.size,
                    knownSize > AuthenticatedMediaResourceLoader.maxLocalFallbackBytes
                {
                    phase = .failed(
                        String(localized: "This media file exceeds the preview size limit."))
                    return
                }
                localURL = try await client.downloadAttachment(attachment)
            case .localFile(let target):
                let info = try await client.readRemoteMediaInfo(path: target.path)
                if info.size > AuthenticatedMediaResourceLoader.maxLocalFallbackBytes {
                    phase = .failed(
                        String(localized: "This media file exceeds the preview size limit."))
                    return
                }
                localURL = try await client.downloadRemoteMedia(
                    path: target.path, fileName: target.fileName, forceRefresh: true)
            case .remoteURL:
                return
            }

            guard !Task.isCancelled else { return }
            configureAudioSession()
            let fallbackPlayer = AVPlayer(url: localURL)
            fallbackPlayer.isMuted = isMuted
            elapsed = 0
            duration = 0
            isReplaying = false
            hasAudioTrack = true
            checkedAudioForItem = nil
            player = fallbackPlayer
            phase = .loading
            sessionID = UUID()
            fallbackPlayer.play()
        } catch {
            guard !Task.isCancelled else { return }
            AuthenticatedMediaResourceLoader.logInlineVideoEvent(
                "InlineVideo local fallback failed name=\(item.name) error=\(error.localizedDescription)"
            )
            if let fsErr = error as? FsReadError {
                phase = .failed(localizedFsError(fsErr))
            } else if let loaderFailure {
                phase = .failed(localizedStreamFailure(loaderFailure))
            } else {
                phase = .failed(String(localized: "Could not play video"))
            }
        }
    }

    private func observePlayback() async {
        guard let player else { return }
        let watchedSession = sessionID
        let watchedItem = player.currentItem
        let endFailureTask = Task {
            guard let watchedItem else { return }
            for await note in NotificationCenter.default.notifications(
                named: AVPlayerItem.failedToPlayToEndTimeNotification, object: watchedItem
            ) {
                guard !Task.isCancelled, sessionID == watchedSession else { return }
                let err = note.userInfo?[AVPlayerItemFailedToPlayToEndTimeErrorKey] as? Error
                await handlePlaybackFailure(
                    item: watchedItem, player: player, explicitError: err,
                    reason: "failedToPlayToEnd")
                return
            }
        }
        defer { endFailureTask.cancel() }

        var unknownSince: ContinuousClock.Instant?
        while !Task.isCancelled {
            guard sessionID == watchedSession else { return }
            if isFallingBack {
                try? await Task.sleep(for: .milliseconds(250))
                continue
            }
            if player.status == .failed {
                await handlePlaybackFailure(
                    item: player.currentItem, player: player, explicitError: nil,
                    reason: "playerFailed")
                return
            }
            if let currentItem = player.currentItem {
                switch currentItem.status {
                case .failed:
                    await handlePlaybackFailure(
                        item: currentItem, player: player, explicitError: nil,
                        reason: "itemFailed")
                    return
                case .readyToPlay:
                    unknownSince = nil
                    let itemID = ObjectIdentifier(currentItem)
                    if checkedAudioForItem != itemID {
                        checkedAudioForItem = itemID
                        let tracks =
                            (try? await currentItem.asset.loadTracks(withMediaType: .audio)) ?? []
                        if !Task.isCancelled, player.currentItem === currentItem {
                            hasAudioTrack = !tracks.isEmpty
                        }
                    }
                    if isReplaying {
                        break
                    }
                    let current = player.currentTime().seconds
                    if current.isFinite {
                        elapsed = max(current, 0)
                    }
                    let total = currentItem.duration.seconds
                    if total.isFinite, total > 0 {
                        duration = total
                        if elapsed >= total - 0.05 && player.timeControlStatus != .playing {
                            phase = .ended
                        } else if player.timeControlStatus == .waitingToPlayAtSpecifiedRate {
                            phase = .loading
                        } else if player.timeControlStatus == .playing {
                            phase = .playing
                        } else {
                            phase = .paused
                        }
                    } else if player.timeControlStatus == .playing {
                        phase = .playing
                    } else if player.timeControlStatus == .waitingToPlayAtSpecifiedRate {
                        phase = .loading
                    } else {
                        phase = .paused
                    }
                case .unknown:
                    if case .failed = phase {
                        return
                    }
                    if let start = unknownSince {
                        if start.duration(to: .now) >= .seconds(20) {
                            await handlePlaybackFailure(
                                item: currentItem, player: player, explicitError: nil,
                                reason: "unknownTimeout20s")
                            return
                        }
                    } else {
                        unknownSince = .now
                    }
                @unknown default:
                    break
                }
            }
            try? await Task.sleep(for: .milliseconds(250))
        }
    }
}

private struct AVPlayerLayerView: UIViewRepresentable {
    let player: AVPlayer

    func makeUIView(context: Context) -> PlayerLayerContainer {
        let view = PlayerLayerContainer()
        view.playerLayer.videoGravity = .resizeAspect
        view.playerLayer.player = player
        return view
    }

    func updateUIView(_ uiView: PlayerLayerContainer, context: Context) {
        if uiView.playerLayer.player !== player {
            uiView.playerLayer.player = player
        }
    }

    final class PlayerLayerContainer: UIView {
        override class var layerClass: AnyClass { AVPlayerLayer.self }
        var playerLayer: AVPlayerLayer { layer as! AVPlayerLayer }
    }
}

struct InlineAudioCard: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    let item: ChatMediaItem

    @State private var player: AVPlayer?
    @State private var isLoading = false
    @State private var isPlaying = false
    @State private var elapsed: Double = 0
    @State private var duration: Double = 0

    var body: some View {
        HStack(spacing: 10) {
            Button {
                Task { await togglePlayback() }
            } label: {
                ZStack {
                    Circle()
                        .fill(Theme.blue)
                        .frame(width: 34, height: 34)
                    if isLoading {
                        ProgressView().tint(.white).controlSize(.small)
                    } else {
                        Image(systemName: isPlaying ? "pause.fill" : "play.fill")
                            .font(.system(size: 13))
                            .foregroundStyle(.white)
                    }
                }
            }
            .buttonStyle(.plain)
            .accessibilityLabel(isPlaying ? "Pause" : "Play")

            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 6) {
                    Image(systemName: "waveform")
                        .font(.system(size: 11))
                        .foregroundStyle(Theme.text3)
                    Text(verbatim: item.name)
                        .type(12.5, .medium)
                        .foregroundStyle(Theme.text)
                        .lineLimit(1)
                    Spacer(minLength: 4)
                    if let label = timeText {
                        Text(verbatim: label)
                            .mono(10.5)
                            .foregroundStyle(Theme.muted)
                    } else {
                        Text("Audio")
                            .mono(10.5)
                            .foregroundStyle(Theme.muted)
                    }
                }

                GeometryReader { geo in
                    let fraction = duration > 0 ? min(max(elapsed / duration, 0), 1) : 0
                    ZStack(alignment: .leading) {
                        Capsule()
                            .fill(Theme.line)
                            .frame(height: 4)
                        Capsule()
                            .fill(Theme.blue)
                            .frame(width: geo.size.width * fraction, height: 4)
                    }
                    .frame(maxHeight: .infinity)
                    .contentShape(.rect)
                    .onTapGesture { loc in
                        guard let player, duration > 0 else { return }
                        let frac = min(max(loc.x / max(geo.size.width, 1), 0), 1)
                        let target = duration * frac
                        player.seek(to: CMTime(seconds: target, preferredTimescale: 600))
                        elapsed = target
                    }
                }
                .frame(height: 14)
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 9)
        .frame(width: 268)
        .background(Theme.composer, in: .rect(cornerRadius: 12))
        .overlay {
            RoundedRectangle(cornerRadius: 12)
                .strokeBorder(Theme.composerBorder)
        }
        .task(id: isPlaying) {
            guard isPlaying else { return }
            while !Task.isCancelled, isPlaying {
                if let player {
                    if player.currentItem?.status == .failed {
                        isPlaying = false
                        app.notify("Could not load \(item.name).")
                        break
                    }
                    let current = player.currentTime().seconds
                    if current.isFinite { elapsed = max(current, 0) }
                    if let total = player.currentItem?.duration.seconds, total.isFinite, total > 0 {
                        duration = total
                        if elapsed >= total - 0.05 {
                            isPlaying = false
                            await player.seek(to: .zero)
                            elapsed = 0
                            break
                        }
                    }
                }
                try? await Task.sleep(for: .milliseconds(250))
            }
        }
        .onDisappear {
            player?.pause()
            isPlaying = false
        }
    }

    private var timeText: String? {
        if duration > 0 {
            return "\(formatTime(elapsed)) / \(formatTime(duration))"
        }
        if let size = item.size {
            return ByteCountFormatter.string(fromByteCount: Int64(size), countStyle: .file)
        }
        return nil
    }

    private func formatTime(_ seconds: Double) -> String {
        let total = max(Int(seconds.rounded()), 0)
        return String(format: "%d:%02d", total / 60, total % 60)
    }

    private func togglePlayback() async {
        if let player {
            if isPlaying {
                player.pause()
                isPlaying = false
            } else {
                player.play()
                isPlaying = true
            }
            return
        }
        isLoading = true
        defer { isLoading = false }
        do {
            let url: URL =
                switch item.source {
                case .attachment(let attachment):
                    try await client.downloadAttachment(attachment)
                case .localFile(let target):
                    try await client.downloadRemoteMedia(
                        path: target.path, fileName: target.fileName)
                case .remoteURL(let remote):
                    remote
                }
            let av = AVPlayer(url: url)
            player = av
            av.play()
            isPlaying = true
        } catch {
            app.notify("Could not load \(item.name).")
        }
    }
}

struct PDFKitRepresentable: UIViewRepresentable {
    let url: URL

    func makeUIView(context: Context) -> PDFView {
        let view = PDFView()
        view.autoScales = true
        view.displayMode = .singlePageContinuous
        view.displayDirection = .vertical
        view.document = PDFDocument(url: url)
        return view
    }

    func updateUIView(_ uiView: PDFView, context: Context) {
        if uiView.document?.documentURL != url {
            uiView.document = PDFDocument(url: url)
        }
    }
}
