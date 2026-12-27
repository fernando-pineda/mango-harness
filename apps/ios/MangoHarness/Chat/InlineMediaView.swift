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
    let size: UInt64?
    let kind: MediaKind?
    let isSvg: Bool
    let source: Source

    init(attachment: Chat.Attachment) {
        self.id = "att:\(attachment.id)"
        self.name = attachment.name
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
            self.isSvg = target.fileName.lowercased().hasSuffix(".svg")
            self.source = .localFile(target)
        case .remoteURL(let url):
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

    static func streamingPlayer(client: SyncClient, path: String) -> AVPlayer? {
        let req = client.endpoint.request(path)
        guard let url = req.url else { return nil }
        let headers = req.allHTTPHeaderFields ?? [:]
        let asset = AVURLAsset(url: url, options: ["AVURLAssetHTTPHeaderFieldsKey": headers])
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
                            videoCard(item)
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
                        RemoteImage(url: url, detail: 2048, contentMode: .fit)
                    } else {
                        RemoteImage(path: item.fullImagePath, detail: 2048, contentMode: .fit)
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

    private func videoCard(_ item: ChatMediaItem) -> some View {
        Button {
            Task { await openVideo(item) }
        } label: {
            ZStack {
                RemoteImage(path: item.previewPath, detail: 480)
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
                        Text("Video")
                            .mono(10, .semibold)
                            .foregroundStyle(.white.opacity(0.9))
                            .padding(.horizontal, 5)
                            .padding(.vertical, 2)
                            .background(.white.opacity(0.18), in: .rect(cornerRadius: 4))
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
                    }
                    .padding(.horizontal, 10)
                    .padding(.vertical, 6)
                    .background(.black.opacity(0.55))
                }
            }
            .frame(width: 248, height: 148)
            .clipShape(.rect(cornerRadius: 14))
            .overlay {
                RoundedRectangle(cornerRadius: 14)
                    .strokeBorder(Theme.composerBorder)
            }
        }
        .buttonStyle(.plain)
        .accessibilityLabel(item.name)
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

    private func openVideo(_ item: ChatMediaItem) async {
        guard client.link == .online,
            let player = Self.streamingPlayer(client: client, path: item.fullImagePath)
        else {
            app.notify("Could not load \(item.name).")
            return
        }
        player.play()
        playingVideo = VideoViewerItem(player: player)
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
