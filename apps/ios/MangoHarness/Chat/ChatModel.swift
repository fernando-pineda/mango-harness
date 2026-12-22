import HarnessPresentation
import HarnessProtocol
import Observation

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

    var draft = ""
    var editing: Editing?
    var isPickerOpen = false
    var pickerSearch = ""
    var isUsageOpen = false
    var isLearningOpen = false
    var learningStore = Learning.Store.memorias
    var focused: String?
    let recorder = Recorder()
    private var parked: (draft: String, editing: Editing?) = ("", nil)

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
        isPickerOpen = false
    }
}
