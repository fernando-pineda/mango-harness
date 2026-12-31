import AVFoundation
import AVKit
import HarnessPresentation
import HarnessSync
import SwiftUI

struct FileViewerSheet: View {
    @Environment(AppModel.self) private var app
    @Environment(SyncClient.self) private var client
    @Environment(\.dismiss) private var dismiss
    let target: FileTarget

    @State private var status: Status = .loading
    @State private var videoLoader: AuthenticatedMediaResourceLoader?
    @State private var videoFallbackUsed = false

    private enum Status {
        case loading
        case loaded(FsReadFile)
        case mediaImage
        case mediaAudio
        case mediaVideo(AVPlayer)
        case mediaPdf(URL)
        case failed(FsReadError)
        case failedStream(MediaStreamError)
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                Icon("file", 18).foregroundStyle(Theme.text3)
                VStack(alignment: .leading, spacing: 1) {
                    HStack(spacing: 6) {
                        Text(verbatim: target.fileName)
                            .type(16.5, .bold)
                            .foregroundStyle(Theme.text)
                            .lineLimit(1)
                        if let badge = target.lineBadge {
                            Text(verbatim: badge)
                                .mono(11.5)
                                .foregroundStyle(Theme.blue)
                                .padding(.horizontal, 6)
                                .padding(.vertical, 2)
                                .background(Theme.chip, in: .rect(cornerRadius: 6))
                        }
                    }
                    Text(verbatim: target.path)
                        .mono(11.5)
                        .foregroundStyle(Theme.muted)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
                Spacer(minLength: 4)
                IconButton(icon: "copy", label: "Copy path", size: 17, width: 38) {
                    UIPasteboard.general.string = target.path
                    app.notify("Copied")
                }
                IconButton(icon: "close", label: "Close", size: 18, width: 38) { dismiss() }
            }
            .padding(.top, 14)
            .padding(.horizontal, 14)
            .padding(.bottom, 10)
            Hairline()

            switch status {
            case .loading:
                ProgressView()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .accessibilityLabel("Loading file")
            case .mediaImage:
                RemoteZoomableImage(
                    path: SyncClient.fsMediaPath(for: target.path),
                    label: target.fileName
                )
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(Color.black)
            case .mediaVideo(let player):
                VideoPlayer(player: player)
                    .id(ObjectIdentifier(player))
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .task(id: ObjectIdentifier(player)) {
                        await observeVideo(player)
                    }
                    .onDisappear { player.pause() }
            case .mediaAudio:
                VStack {
                    InlineAudioCard(
                        item: ChatMediaItem(
                            fileMedia: InlineFileMedia(target: target, kind: .audio)))
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            case .mediaPdf(let url):
                PDFKitRepresentable(url: url)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            case .failed(let error):
                VStack(spacing: 8) {
                    Text(errorMessage(error))
                        .type(15)
                        .foregroundStyle(Theme.text3)
                        .multilineTextAlignment(.center)
                        .padding(.horizontal, 28)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            case .failedStream(let error):
                VStack(spacing: 12) {
                    Text(streamErrorMessage(error))
                        .type(15)
                        .foregroundStyle(Theme.text3)
                        .multilineTextAlignment(.center)
                        .padding(.horizontal, 28)
                    if error == .contentChanged {
                        Button {
                            Task { await load() }
                        } label: {
                            Label("Retry", systemImage: "arrow.clockwise")
                                .type(13, .medium)
                                .foregroundStyle(Theme.text)
                                .padding(.horizontal, 12)
                                .padding(.vertical, 7)
                                .background(Theme.bubble, in: .rect(cornerRadius: 8))
                        }
                        .buttonStyle(.plain)
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            case .loaded(let file):
                if file.binary {
                    VStack(spacing: 8) {
                        Text("Binary file cannot be previewed.")
                            .type(15)
                            .foregroundStyle(Theme.text3)
                        Text(
                            verbatim: ByteCountFormatter.string(
                                fromByteCount: Int64(file.size), countStyle: .file)
                        )
                        .mono(12.5)
                        .foregroundStyle(Theme.muted)
                    }
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    fileContent(file)
                }
            }
        }
        .background(Theme.drawer)
        .toast()
        .presentationDetents([.large])
        .presentationDragIndicator(.visible)
        .presentationCornerRadius(22)
        .presentationBackground(Theme.drawer)
        .task(id: target.id) { await load() }
        .onDisappear {
            videoLoader?.invalidate()
            videoLoader = nil
        }
    }

    private func fileContent(_ file: FsReadFile) -> some View {
        let lines = file.content.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline)
            .map(String.init)
        return VStack(spacing: 0) {
            if file.truncated {
                HStack(spacing: 6) {
                    Dot(color: Theme.amber, size: 6)
                    Text("Preview truncated for size.")
                        .type(12.5)
                        .foregroundStyle(Theme.text3)
                    Spacer()
                }
                .padding(.horizontal, 14)
                .padding(.vertical, 7)
                .background(Theme.panel)
                Hairline()
            }
            ScrollViewReader { proxy in
                ScrollView([.vertical, .horizontal]) {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        ForEach(lines.indices, id: \.self) { index in
                            let lineNo = index + 1
                            let highlighted = target.containsLine(lineNo)
                            HStack(alignment: .firstTextBaseline, spacing: 12) {
                                Text(verbatim: "\(lineNo)")
                                    .mono(11.5)
                                    .foregroundStyle(highlighted ? Theme.blue : Theme.muted)
                                    .frame(minWidth: 34, alignment: .trailing)
                                Text(verbatim: lines[index].isEmpty ? " " : lines[index])
                                    .mono(12.5)
                                    .foregroundStyle(Theme.text)
                                    .textSelection(.enabled)
                            }
                            .padding(.horizontal, 12)
                            .padding(.vertical, 2)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(highlighted ? Theme.blue.opacity(0.14) : .clear)
                            .id(lineNo)
                        }
                    }
                    .padding(.vertical, 10)
                }
                .onAppear {
                    if let start = target.lineStart {
                        proxy.scrollTo(start, anchor: .center)
                    }
                }
            }
        }
    }

    private func load() async {
        videoLoader?.invalidate()
        videoLoader = nil
        videoFallbackUsed = false
        status = .loading
        if let kind = target.mediaKind {
            switch kind {
            case .image where !target.fileName.lowercased().hasSuffix(".svg"):
                status = .mediaImage
                return
            case .image:
                break
            case .audio:
                status = .mediaAudio
                return
            case .video:
                guard client.link == .online else {
                    status = .failed(.offline)
                    return
                }
                guard AuthenticatedMediaResourceLoader.isNativelySupportedVideoExtension(
                    target.fileName)
                else {
                    status = .failed(.unsupportedMedia)
                    return
                }
                if let built = InlineMediaStripView.streamingPlayerWithLoader(
                    client: client,
                    path: SyncClient.fsMediaStreamPath(for: target.path),
                    mime: InlineMediaStripView.guessVideoMime(for: target.fileName))
                {
                    configureAudioSession()
                    videoLoader = built.loader
                    status = .mediaVideo(built.player)
                    built.player.play()
                } else {
                    status = .failed(.invalidPath)
                }
                return
            case .pdf:
                do {
                    let url = try await client.downloadRemoteMedia(
                        path: target.path, fileName: target.fileName)
                    status = .mediaPdf(url)
                } catch let error as FsReadError {
                    status = .failed(error)
                } catch {
                    status = .failed(.unreadable(error.localizedDescription))
                }
                return
            }
        }
        do {
            let file = try await client.readRemoteFile(path: target.path)
            status = .loaded(file)
        } catch let error as FsReadError {
            status = .failed(error)
        } catch {
            status = .failed(.unreadable(error.localizedDescription))
        }
    }

    private func configureAudioSession() {
        do {
            let session = AVAudioSession.sharedInstance()
            try session.setCategory(.playback, mode: .moviePlayback)
            try session.setActive(true)
        } catch {
            AuthenticatedMediaResourceLoader.logInlineVideoEvent(
                "FileViewer audio session configuration failed: \(error.localizedDescription)")
        }
    }

    private func streamErrorMessage(_ failure: MediaStreamError) -> LocalizedStringKey {
        switch failure {
        case .fsError(let err): errorMessage(err)
        case .unsupportedFormat: "Unsupported media format."
        case .contentChanged: "The media file changed while playing. Retry to reload it."
        case .httpStatus(401): "Authentication required to play this media."
        case .httpStatus(403): "Permission denied for this file."
        case .httpStatus(404): "File not found."
        case .httpStatus(413): "This media file exceeds the preview size limit."
        case .httpStatus(415): "Unsupported media format."
        case .httpStatus(416): "Could not read the requested media range."
        case .httpStatus(500...599): "The daemon could not stream this media right now."
        case .httpStatus, .network: "Could not read this file."
        case .invalidURL: "Invalid file path."
        }
    }

    private func observeVideo(_ player: AVPlayer) async {
        let watchedItem = player.currentItem
        let endFailureTask = Task {
            guard let watchedItem else { return }
            for await note in NotificationCenter.default.notifications(
                named: AVPlayerItem.failedToPlayToEndTimeNotification, object: watchedItem
            ) {
                guard !Task.isCancelled else { return }
                let err = note.userInfo?[AVPlayerItemFailedToPlayToEndTimeErrorKey] as? Error
                await handleVideoFailure(player: player, item: watchedItem, explicitError: err)
                return
            }
        }
        defer { endFailureTask.cancel() }

        var unknownSince: ContinuousClock.Instant?
        while !Task.isCancelled {
            if player.status == .failed {
                await handleVideoFailure(
                    player: player, item: player.currentItem, explicitError: nil)
                return
            }
            if let currentItem = player.currentItem {
                switch currentItem.status {
                case .failed:
                    await handleVideoFailure(
                        player: player, item: currentItem, explicitError: nil)
                    return
                case .readyToPlay:
                    unknownSince = nil
                case .unknown:
                    if let start = unknownSince {
                        if start.duration(to: .now) >= .seconds(20) {
                            await handleVideoFailure(
                                player: player, item: currentItem, explicitError: nil)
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

    private func handleVideoFailure(
        player: AVPlayer, item currentItem: AVPlayerItem?, explicitError: Error?
    ) async {
        let logEvents = (currentItem?.errorLog()?.events ?? []).map {
            (status: $0.errorStatusCode, domain: $0.errorDomain, comment: $0.errorComment)
        }
        let loaderFailure = videoLoader?.currentFailure()
        let diagnostic = AuthenticatedMediaResourceLoader.formatDiagnosticError(
            itemError: explicitError ?? currentItem?.error,
            playerError: player.error,
            errorLogEvents: logEvents,
            loaderFailure: loaderFailure
        )
        AuthenticatedMediaResourceLoader.logInlineVideoEvent(
            "FileViewer video failure name=\(target.fileName) fallback=\(videoFallbackUsed) \(diagnostic)"
        )
        player.pause()
        videoLoader?.invalidate()
        videoLoader = nil

        if !videoFallbackUsed, !(loaderFailure?.isTerminalServerOrFormatError ?? false) {
            videoFallbackUsed = true
            guard client.link == .online else {
                status = .failed(.offline)
                return
            }
            do {
                let info = try await client.readRemoteMediaInfo(path: target.path)
                if info.size > AuthenticatedMediaResourceLoader.maxLocalFallbackBytes {
                    status = .failed(.tooLarge)
                    return
                }
                let localURL = try await client.downloadRemoteMedia(
                    path: target.path, fileName: target.fileName, forceRefresh: true)
                guard !Task.isCancelled else { return }
                configureAudioSession()
                let fallback = AVPlayer(url: localURL)
                status = .mediaVideo(fallback)
                fallback.play()
                return
            } catch let error as FsReadError {
                guard !Task.isCancelled else { return }
                status = .failed(error)
                return
            } catch {
                guard !Task.isCancelled else { return }
                if let loaderFailure {
                    status = .failedStream(loaderFailure)
                } else {
                    status = .failed(.unreadable(error.localizedDescription))
                }
                return
            }
        }

        if let loaderFailure {
            status = .failedStream(loaderFailure)
        } else {
            let message = (explicitError ?? currentItem?.error ?? player.error)?
                .localizedDescription ?? "Video playback failed"
            status = .failed(.unreadable(message))
        }
    }

    private func errorMessage(_ error: FsReadError) -> LocalizedStringKey {
        switch error {
        case .offline: "Offline. Connect to the daemon to read files."
        case .notFound: "File not found."
        case .outsideAllowed: "This path is outside allowed project folders."
        case .permissionDenied: "Permission denied for this file."
        case .isDirectory: "This path is a directory."
        case .notAFile: "This path is not a regular file."
        case .invalidPath: "Invalid file path."
        case .unsupportedMedia: "Unsupported media format."
        case .tooLarge: "This media file exceeds the preview size limit."
        case .unreadable: "Could not read this file."
        }
    }
}
