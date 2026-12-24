import AVFoundation
import HarnessLive
import SwiftUI

struct VideoSurface: UIViewRepresentable {
    let stream: BrowserStream

    func makeUIView(context: Context) -> Surface { Surface(stream: stream) }

    func updateUIView(_ view: Surface, context: Context) {}

    static func dismantleUIView(_ view: Surface, coordinator: ()) { view.detach() }

    final class Surface: UIView {
        override static var layerClass: AnyClass { AVSampleBufferDisplayLayer.self }

        private let stream: BrowserStream
        private var subscription: UUID?

        init(stream: BrowserStream) {
            self.stream = stream
            super.init(frame: .zero)
            isUserInteractionEnabled = false
            if let video = layer as? AVSampleBufferDisplayLayer {
                video.videoGravity = .resize
                subscription = stream.attach { [renderer = video.sampleBufferRenderer] picture in
                    if renderer.status == .failed { renderer.flush() }
                    renderer.enqueue(picture.sample)
                }
            }
        }

        required init?(coder: NSCoder) { nil }

        func detach() { subscription.map(stream.detach) }
    }
}
