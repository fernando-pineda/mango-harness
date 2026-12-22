import HarnessLive
import SwiftUI

struct TouchPad: UIViewRepresentable {
    @Binding var viewport: Viewport
    let hasControl: Bool
    let onTouch: () -> Void
    let send: ([StreamInput]) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(pad: self) }

    func makeUIView(context: Context) -> UIView {
        let view = UIView()
        let coordinator = context.coordinator
        let tap = UITapGestureRecognizer(target: coordinator, action: #selector(Coordinator.tap))
        let twice = UITapGestureRecognizer(
            target: coordinator, action: #selector(Coordinator.twice))
        twice.numberOfTapsRequired = 2
        let pan = UIPanGestureRecognizer(target: coordinator, action: #selector(Coordinator.pan))
        pan.maximumNumberOfTouches = 2
        let pinch = UIPinchGestureRecognizer(
            target: coordinator, action: #selector(Coordinator.pinch))
        let hold = UILongPressGestureRecognizer(
            target: coordinator, action: #selector(Coordinator.hold))
        for recognizer in [tap, twice, pan, pinch, hold] {
            recognizer.delegate = coordinator
            view.addGestureRecognizer(recognizer)
        }
        coordinator.doubleTap = twice
        return view
    }

    func updateUIView(_ view: UIView, context: Context) {
        context.coordinator.pad = self
        context.coordinator.doubleTap?.isEnabled = !hasControl
    }

    final class Coordinator: NSObject, UIGestureRecognizerDelegate {
        var pad: TouchPad
        weak var doubleTap: UITapGestureRecognizer?
        private var isDragging = false

        init(pad: TouchPad) { self.pad = pad }

        func gestureRecognizer(
            _ first: UIGestureRecognizer,
            shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
        ) -> Bool {
            [first, other].allSatisfy {
                $0 is UIPanGestureRecognizer || $0 is UIPinchGestureRecognizer
            }
        }

        private func move(to point: CGPoint) -> StreamInput {
            let target = pad.viewport.toPage(point)
            return .move(x: Int(target.x), y: Int(target.y))
        }

        @objc func tap(_ gesture: UITapGestureRecognizer) {
            guard pad.hasControl else { return }
            pad.send([move(to: gesture.location(in: gesture.view))] + StreamInput.click())
        }

        @objc func twice(_ gesture: UITapGestureRecognizer) {
            pad.onTouch()
            let point = pad.viewport.toPage(gesture.location(in: gesture.view))
            withAnimation(.easeOut(duration: 0.2)) {
                if pad.viewport.showsWholePage {
                    pad.viewport.zoomIn(on: point)
                } else {
                    pad.viewport.showWholePage()
                }
            }
        }

        @objc func pan(_ gesture: UIPanGestureRecognizer) {
            pad.onTouch()
            if gesture.state == .began, pad.hasControl {
                pad.send([move(to: gesture.location(in: gesture.view))])
            }
            let step = gesture.translation(in: gesture.view)
            gesture.setTranslation(.zero, in: gesture.view)
            let rest = pad.viewport.pan(by: CGSize(width: step.x, height: step.y))
            guard pad.hasControl, rest != .zero else { return }
            let scale = pad.viewport.scale
            pad.send([.scroll(dx: -rest.width / scale, dy: -rest.height / scale)])
        }

        @objc func pinch(_ gesture: UIPinchGestureRecognizer) {
            pad.onTouch()
            pad.viewport.pinch(by: gesture.scale, at: gesture.location(in: gesture.view))
            gesture.scale = 1
        }

        @objc func hold(_ gesture: UILongPressGestureRecognizer) {
            guard pad.hasControl else {
                isDragging = false
                return
            }
            let point = move(to: gesture.location(in: gesture.view))
            switch gesture.state {
            case .began: pad.send([point])
            case .changed:
                if !isDragging {
                    isDragging = true
                    pad.send([.button(.left, isDown: true)])
                }
                pad.send([point])
            case .ended:
                pad.send(
                    isDragging
                        ? [point, .button(.left, isDown: false)] : StreamInput.click(.right))
                isDragging = false
            default:
                if isDragging { pad.send([.button(.left, isDown: false)]) }
                isDragging = false
            }
        }
    }
}

struct KeyCatcher: UIViewRepresentable {
    let isActive: Bool
    let send: ([StreamInput]) -> Void

    func makeUIView(context: Context) -> Field { Field() }

    func updateUIView(_ field: Field, context: Context) {
        field.send = send
        guard isActive != field.isFirstResponder else { return }
        Task { if isActive { field.becomeFirstResponder() } else { field.resignFirstResponder() } }
    }

    final class Field: UIView, UIKeyInput {
        var send: ([StreamInput]) -> Void = { _ in }
        var autocorrectionType = UITextAutocorrectionType.no
        var autocapitalizationType = UITextAutocapitalizationType.none
        var spellCheckingType = UITextSpellCheckingType.no
        var smartQuotesType = UITextSmartQuotesType.no
        var smartDashesType = UITextSmartDashesType.no

        let hasText = true

        override var canBecomeFirstResponder: Bool { true }

        func insertText(_ text: String) { send(StreamInput.type(text)) }

        func deleteBackward() { send(StreamInput.press(.backspace)) }

        override func paste(_ sender: Any?) {
            if let text = UIPasteboard.general.string { send(StreamInput.paste(text)) }
        }
    }
}
