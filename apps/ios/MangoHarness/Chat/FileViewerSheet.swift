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

    private enum Status {
        case loading
        case loaded(FsReadFile)
        case mediaImage
        case mediaAudio
        case mediaVideo(AVPlayer)
        case mediaPdf(URL)
        case failed(FsReadError)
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
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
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
                if let player = InlineMediaStripView.streamingPlayer(
                    client: client,
                    path: SyncClient.fsMediaStreamPath(for: target.path),
                    mime: InlineMediaStripView.guessVideoMime(for: target.fileName))
                {
                    status = .mediaVideo(player)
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
