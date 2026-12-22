import HarnessProtocol
import Intents
import SwiftUI
import UserNotifications

nonisolated final class NotificationService: UNNotificationServiceExtension {
    private var plain: UNNotificationContent?
    private var deliver: ((UNNotificationContent) -> Void)?

    override func didReceive(
        _ request: UNNotificationRequest,
        withContentHandler deliver: @escaping (UNNotificationContent) -> Void
    ) {
        (plain, self.deliver) = (request.content, deliver)
        guard let sender = Push.Sender(notification: request.content.userInfo),
            let picture = Self.portrait(of: sender)
        else { return finish(with: request.content) }
        let content = request.content
        finish(with: Self.message(content, picture) ?? Self.attach(picture, to: content) ?? content)
    }

    override func serviceExtensionTimeWillExpire() {
        if let plain { finish(with: plain) }
    }

    private func finish(with content: UNNotificationContent) {
        deliver?(content)
        deliver = nil
    }

    private static func portrait(of sender: Push.Sender) -> Data? {
        let draw = { @MainActor in
            let renderer = ImageRenderer(content: Portrait(sender: sender))
            renderer.scale = 3
            return renderer.uiImage?.pngData()
        }
        if Thread.isMainThread { return MainActor.assumeIsolated(draw) }
        return DispatchQueue.main.sync { MainActor.assumeIsolated(draw) }
    }

    private static func message(
        _ content: UNNotificationContent, _ picture: Data
    ) -> UNNotificationContent? {
        guard let content = content.mutableCopy() as? UNMutableNotificationContent else {
            return nil
        }
        content.body = [content.subtitle, content.body].filter { !$0.isEmpty }.joined(
            separator: "\n")
        let thread = content.threadIdentifier
        let person = INPerson(
            personHandle: INPersonHandle(value: thread, type: .unknown), nameComponents: nil,
            displayName: content.title, image: INImage(imageData: picture),
            contactIdentifier: nil, customIdentifier: thread)
        let intent = INSendMessageIntent(
            recipients: nil, outgoingMessageType: .outgoingMessageText, content: content.body,
            speakableGroupName: nil, conversationIdentifier: thread, serviceName: nil,
            sender: person, attachments: nil)
        let interaction = INInteraction(intent: intent, response: nil)
        interaction.direction = .incoming
        interaction.donate()
        return try? content.updating(from: intent)
    }

    private static func attach(
        _ picture: Data, to content: UNNotificationContent
    ) -> UNNotificationContent? {
        let file = URL.temporaryDirectory.appending(path: "\(UUID().uuidString).png")
        guard (try? picture.write(to: file)) != nil,
            let attachment = try? UNNotificationAttachment(identifier: "avatar", url: file),
            let content = content.mutableCopy() as? UNMutableNotificationContent
        else { return nil }
        content.attachments = [attachment]
        return content
    }
}

private struct Portrait: View {
    let sender: Push.Sender

    var body: some View {
        Group {
            switch sender {
            case .agent(let shape): AgentAvatar(shape: shape, size: 44)
            case .chief(let avatar): ChiefAvatar(avatar: avatar, size: 44)
            }
        }
        .frame(width: 64, height: 64)
        .background(Color(hex: 0x262626))
    }
}
