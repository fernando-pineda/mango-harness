import HarnessPresentation
import HarnessProtocol
import Observation
import UIKit

@Observable
final class ChatModel {
    struct Quote: Equatable {
        let id: String
        let text: String
    }

    enum Editing: Equatable {
        case reply(Quote)
        case edit(Quote)
    }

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

    var draft = ""
    var editing: Editing?
    var stagedAttachments: [StagedAttachment] = []
    var isPickerOpen = false
    var pickerSearch = ""
    var isUsageOpen = false
    var isLearningOpen = false
    var learningStore = Learning.Store.memorias
    var focused: String?
    let recorder = Recorder()
    private var parked: (draft: String, editing: Editing?) = ("", nil)

    var hasUploadingAttachments: Bool {
        stagedAttachments.contains {
            if case .uploading = $0.state { true } else { false }
        }
    }

    var readyAttachments: [Chat.Attachment] {
        stagedAttachments.compactMap {
            if case .ready(let attachment) = $0.state { attachment } else { nil }
        }
    }

    func removeStaged(_ id: UUID) {
        stagedAttachments.removeAll { $0.id == id }
    }

    func startEditing(_ quote: Quote) {
        if case .edit = editing {} else { parked = (draft, editing) }
        editing = .edit(quote)
        draft = quote.text
    }

    func stopEditing() {
        if case .edit = editing { (draft, editing) = parked } else { editing = nil }
    }

    func startTag() {
        if ProjectTag.query(in: draft) == nil {
            draft += draft.isEmpty || draft.last?.isWhitespace == true ? "#" : " #"
        }
        openPicker()
    }

    func openPicker() {
        pickerSearch = ""
        isPickerOpen = true
    }

    func choose(_ folder: String) {
        draft = ProjectTag.choose(folder, in: draft)
        isPickerOpen = false
    }

    func draftChanged(from old: String) {
        if ProjectTag.query(in: draft) == nil {
            isPickerOpen = false
        } else if draft.count == old.count + 1, draft.last == "#" {
            openPicker()
        }
    }

    func clear() {
        draft = ""
        editing = nil
        stagedAttachments = []
        isPickerOpen = false
    }
}
