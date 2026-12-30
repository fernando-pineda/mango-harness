import HarnessPresentation
import HarnessProtocol
import SwiftUI

extension Settings.Chief {
    var displayName: String { name.isEmpty ? "Chief" : name }
}

struct Failure: View {
    let text: String

    var body: some View {
        Text(text).type(13).foregroundStyle(Theme.red)
    }
}

struct Bubble: View {
    let text: String
    var audioMs: Int?

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            if let audioMs { VoiceLength(seconds: audioMs / 1000) }
            if !text.isEmpty {
                Text(text).type(15.5).lineSpacing(3).foregroundStyle(Board.backgroundFull)
            }
        }
        .padding(.horizontal, 15)
        .padding(.vertical, 10)
        .background(
            Theme.text,
            in: .rect(
                topLeadingRadius: 20, bottomLeadingRadius: 20, bottomTrailingRadius: 6,
                topTrailingRadius: 20)
        )
        .containerRelativeFrame(.horizontal, alignment: .trailing, Self.maxBubbleWidth)
    }

    nonisolated private static func maxBubbleWidth(_ width: CGFloat, _: Axis) -> CGFloat {
        max((width - 32) * 0.80, 0)
    }
}

struct BotReplyBubble<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            content
        }
        .padding(.horizontal, 15)
        .padding(.vertical, 12)
        .background(
            Board.backgroundSecondaryDefault,
            in: .rect(
                topLeadingRadius: 20, bottomLeadingRadius: 6, bottomTrailingRadius: 20,
                topTrailingRadius: 20)
        )
        .containerRelativeFrame(.horizontal, alignment: .leading, Self.maxReplyWidth)
    }

    nonisolated private static func maxReplyWidth(_ width: CGFloat, _: Axis) -> CGFloat {
        max((width - 32) * 0.88, 0)
    }
}

struct ChatAttachmentsView: View {
    let attachments: [Chat.Attachment]
    let alignment: HorizontalAlignment

    var body: some View {
        InlineMediaStripView(
            items: attachments.map(ChatMediaItem.init(attachment:)),
            alignment: alignment)
    }
}

struct StagedAttachmentStrip: View {
    let items: [ChatModel.StagedAttachment]
    let onRemove: (UUID) -> Void

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(items) { item in
                    ZStack(alignment: .topTrailing) {
                        tileContent(item)
                            .frame(width: 56, height: 56)
                            .clipShape(.rect(cornerRadius: 12))
                            .overlay {
                                RoundedRectangle(cornerRadius: 12)
                                    .strokeBorder(Theme.composerBorder)
                            }
                        if case .uploading = item.state {
                            ProgressView()
                                .controlSize(.small)
                                .frame(width: 56, height: 56)
                                .background(.ultraThinMaterial, in: .rect(cornerRadius: 12))
                        } else {
                            Button {
                                onRemove(item.id)
                            } label: {
                                Image(systemName: "xmark")
                                    .font(.system(size: 9, weight: .bold))
                                    .foregroundStyle(.white)
                                    .frame(width: 18, height: 18)
                                    .background(.black.opacity(0.6), in: .circle)
                            }
                            .buttonStyle(.plain)
                            .padding(3)
                            .accessibilityLabel("Remove \(item.name)")
                        }
                    }
                }
            }
            .padding(.trailing, 8)
        }
    }

    @ViewBuilder
    private func tileContent(_ item: ChatModel.StagedAttachment) -> some View {
        if let image = item.thumbnail {
            Image(uiImage: image).resizable().scaledToFill()
        } else {
            VStack(spacing: 4) {
                Image(systemName: item.kind == .video ? "play.rectangle.fill" : "doc.fill")
                    .font(.system(size: 18))
                    .foregroundStyle(Theme.text2)
                Text(item.name)
                    .font(.system(size: 9, weight: .medium))
                    .foregroundStyle(Theme.muted)
                    .lineLimit(1)
                    .padding(.horizontal, 4)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(Theme.bubble)
        }
    }
}
