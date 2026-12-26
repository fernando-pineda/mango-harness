import HarnessSync
import ImageIO
import SwiftUI

struct RemoteImage: View {
    @Environment(SyncClient.self) private var client
    @Environment(\.displayScale) private var scale
    let path: String
    var refresh: Duration?
    var detail: Int?
    var contentMode: ContentMode = .fill
    var onLoad: (CGSize) -> Void = { _ in }
    @State private var image: CGImage?
    @State private var isBroken = false
    @State private var width: CGFloat = 0

    var body: some View {
        Color.clear
            .overlay {
                if let image {
                    if contentMode == .fit {
                        Image(decorative: image, scale: scale).resizable().scaledToFit()
                    } else {
                        Image(decorative: image, scale: scale).resizable().scaledToFill()
                    }
                } else if isBroken {
                    Text("No image").type(12).foregroundStyle(Theme.muted)
                }
            }
            .clipped()
            .onGeometryChange(for: CGFloat.self) {
                max($0.size.width, $0.size.height)
            } action: {
                width = $0
            }
            .onChange(of: path) { (image, isBroken) = (nil, false) }
            .task(id: Request(path: path, pixels: pixels, isOnline: client.link == .online)) {
                await load()
            }
    }

    private var pixels: Int { detail ?? Int(width * scale) }

    private struct Request: Equatable {
        let path: String
        let pixels: Int
        let isOnline: Bool
    }

    private func load() async {
        guard pixels > 0 else { return }
        let request = client.endpoint.request(path)
        while !Task.isCancelled {
            let loaded = await Self.fetch(request, pixels: pixels)
            guard !Task.isCancelled else { return }
            if let loaded {
                image = loaded
                onLoad(CGSize(width: loaded.width, height: loaded.height))
            }
            isBroken = image == nil
            guard let refresh else { return }
            try? await Task.sleep(for: refresh)
        }
    }

    @concurrent
    private static func fetch(_ request: URLRequest, pixels: Int) async -> CGImage? {
        guard let (data, response) = try? await URLSession.shared.data(for: request),
            (response as? HTTPURLResponse).map({ $0.statusCode == 200 }) ?? true,
            let source = CGImageSourceCreateWithData(data as CFData, nil)
        else { return nil }
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: pixels,
        ]
        return CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
    }
}
