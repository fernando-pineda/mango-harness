import HarnessPresentation
import HarnessProtocol
import Observation
import UIKit

enum ChatField {
    case message, search
}

@Observable
final class ChatModel {
    struct StagedAttachment: Identifiable {
        enum State {
            case uploading
            case ready(Chat.Attachment)
        }

        let id = UUID()
        let name: String
        let kind: Chat.AttachmentKind
        let thumbnail: UIImage?
        var state: State
    }

    var isUsageOpen = false
}
