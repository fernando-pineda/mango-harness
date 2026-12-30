import HarnessPresentation
import HarnessSync
import SwiftUI
import UIKit

/// Full-screen zoomable image viewer backed by a native `UIScrollView` + `UIImageView`.
/// Supports smooth pinch-to-zoom (1x..6x), double-tap zoom centered on the tap point,
/// clamped panning when zoomed, seamless sheet swipe-to-dismiss at 1x, orientation/bounds
/// resize preservation, VoiceOver adjustable zoom controls, and `accessibilityReduceMotion`.
struct RemoteZoomableImage: View {
    enum Source: Equatable {
        case daemon(String)
        case external(URL)
        case staticImage(UIImage)
    }

    @Environment(SyncClient.self) private var client: SyncClient?
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.locale) private var locale

    let source: Source
    let label: String
    var detail: Int = 3072
    #if DEBUG
        var debugInitialZoom: CGFloat? = nil
        var debugInitialFocus: CGPoint? = nil
    #endif

    @State private var uiImage: UIImage?
    @State private var isBroken = false
    @State private var isZoomed = false
    @State private var resetToken = 0

    init(path: String, label: String, detail: Int = 3072) {
        self.source = .daemon(path)
        self.label = label
        self.detail = detail
    }

    init(url: URL, label: String, detail: Int = 3072) {
        self.source = .external(url)
        self.label = label
        self.detail = detail
    }

    #if DEBUG
        init(
            image: UIImage,
            label: String,
            debugInitialZoom: CGFloat? = nil,
            debugInitialFocus: CGPoint? = nil
        ) {
            self.source = .staticImage(image)
            self.label = label
            self.debugInitialZoom = debugInitialZoom
            self.debugInitialFocus = debugInitialFocus
            self._uiImage = State(initialValue: image)
        }
    #endif

    var body: some View {
        ZStack(alignment: .bottomTrailing) {
            Color.black.ignoresSafeArea()

            if let uiImage {
                ZoomableImageRepresentable(
                    image: uiImage,
                    label: label,
                    reduceMotion: reduceMotion,
                    resetToken: resetToken,
                    strings: accessibilityStrings,
                    debugInitialZoom: debugInitialZoomValue,
                    debugInitialFocus: debugInitialFocusValue,
                    onZoomStateChange: { zoomed in
                        if isZoomed != zoomed {
                            isZoomed = zoomed
                        }
                    }
                )
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if isBroken {
                Text("No image")
                    .type(12)
                    .foregroundStyle(Theme.muted)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ProgressView()
                    .tint(.white.opacity(0.8))
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .accessibilityLabel("Loading image")
            }

            if isZoomed {
                Button {
                    resetToken &+= 1
                } label: {
                    Text("Reset zoom")
                        .type(13, .medium)
                        .foregroundStyle(Color.white)
                        .padding(.horizontal, 14)
                        .padding(.vertical, 10)
                        .frame(minWidth: 44, minHeight: 44)
                        .background(Color.black.opacity(0.68), in: Capsule())
                        .overlay(Capsule().strokeBorder(Color.white.opacity(0.18), lineWidth: 0.5))
                }
                .buttonStyle(.plain)
                .padding(.trailing, 16)
                .padding(.bottom, 44)
                .transition(
                    reduceMotion
                        ? .opacity
                        : .opacity.combined(with: .scale(scale: 0.95))
                )
            }
        }
        .animation(reduceMotion ? nil : .easeOut(duration: 0.16), value: isZoomed)
        .onChange(of: source) {
            isZoomed = false
            isBroken = false
            if case .staticImage(let image) = source {
                uiImage = image
            } else {
                uiImage = nil
            }
        }
        .task(id: LoadRequest(source: source, detail: detail, isReady: isReadyToLoad)) {
            await load()
        }
    }

    private var debugInitialZoomValue: CGFloat? {
        #if DEBUG
            debugInitialZoom
        #else
            nil
        #endif
    }

    private var debugInitialFocusValue: CGPoint? {
        #if DEBUG
            debugInitialFocus
        #else
            nil
        #endif
    }

    private var accessibilityStrings: ZoomAccessibilityStrings {
        ZoomAccessibilityStrings(
            hint: String(localized: "Double-tap or swipe up and down to zoom.", locale: locale),
            zoomIn: String(localized: "Zoom in", locale: locale),
            zoomOut: String(localized: "Zoom out", locale: locale),
            resetZoom: String(localized: "Reset zoom", locale: locale)
        )
    }

    private var isReadyToLoad: Bool {
        switch source {
        case .daemon: client?.link == .online
        case .external, .staticImage: true
        }
    }

    private struct LoadRequest: Equatable {
        let source: Source
        let detail: Int
        let isReady: Bool
    }

    private func load() async {
        switch source {
        case .staticImage(let image):
            uiImage = image
            isBroken = false
            return
        case .daemon(let path):
            guard isReadyToLoad, let client else { return }
            let request = client.endpoint.request(path)
            let loaded = await RemoteImage.fetchDaemon(request, pixels: detail)
            guard !Task.isCancelled else { return }
            apply(loaded)
        case .external(let url):
            let loaded = await RemoteImage.fetchExternal(url, pixels: detail)
            guard !Task.isCancelled else { return }
            apply(loaded)
        }
    }

    private func apply(_ loaded: CGImage?) {
        if let loaded {
            uiImage = UIImage(cgImage: loaded, scale: 1, orientation: .up)
            isBroken = false
        } else {
            uiImage = nil
            isBroken = true
        }
    }
}

private struct ZoomAccessibilityStrings: Equatable {
    let hint: String
    let zoomIn: String
    let zoomOut: String
    let resetZoom: String
}

private struct ZoomableImageRepresentable: UIViewRepresentable {
    let image: UIImage
    let label: String
    let reduceMotion: Bool
    let resetToken: Int
    let strings: ZoomAccessibilityStrings
    let debugInitialZoom: CGFloat?
    let debugInitialFocus: CGPoint?
    let onZoomStateChange: (Bool) -> Void

    func makeCoordinator() -> Coordinator {
        Coordinator()
    }

    func makeUIView(context: Context) -> ZoomableImageScrollView {
        let scrollView = ZoomableImageScrollView()
        scrollView.delegate = context.coordinator
        scrollView.onZoomStateChange = onZoomStateChange
        scrollView.reduceMotion = reduceMotion
        scrollView.imageLabel = label
        scrollView.strings = strings
        scrollView.debugInitialZoom = debugInitialZoom
        scrollView.debugInitialFocus = debugInitialFocus
        scrollView.configure(image: image)
        context.coordinator.lastResetToken = resetToken
        return scrollView
    }

    func updateUIView(_ uiView: ZoomableImageScrollView, context: Context) {
        uiView.onZoomStateChange = onZoomStateChange
        uiView.reduceMotion = reduceMotion
        uiView.imageLabel = label
        uiView.strings = strings
        uiView.configure(image: image)
        if context.coordinator.lastResetToken != resetToken {
            context.coordinator.lastResetToken = resetToken
            uiView.resetZoom(animated: !reduceMotion)
        }
    }

    final class Coordinator: NSObject, UIScrollViewDelegate {
        var lastResetToken = 0

        func viewForZooming(in scrollView: UIScrollView) -> UIView? {
            (scrollView as? ZoomableImageScrollView)?.imageView
        }

        func scrollViewDidZoom(_ scrollView: UIScrollView) {
            guard let zoomView = scrollView as? ZoomableImageScrollView else { return }
            zoomView.centerImageView()
            zoomView.syncZoomState()
        }

        func scrollViewDidEndZooming(
            _ scrollView: UIScrollView,
            with view: UIView?,
            atScale scale: CGFloat
        ) {
            guard let zoomView = scrollView as? ZoomableImageScrollView else { return }
            zoomView.centerImageView()
            zoomView.syncZoomState()
        }
    }
}

private final class ZoomableImageScrollView: UIScrollView {
    let imageView: UIImageView = {
        let view = UIImageView()
        view.contentMode = .scaleAspectFit
        view.clipsToBounds = true
        view.isUserInteractionEnabled = true
        return view
    }()

    var reduceMotion = false
    var imageLabel = ""
    var strings = ZoomAccessibilityStrings(
        hint: "", zoomIn: "", zoomOut: "", resetZoom: ""
    ) {
        didSet {
            if oldValue != strings {
                rebuildAccessibilityActions()
            }
        }
    }
    var debugInitialZoom: CGFloat?
    var debugInitialFocus: CGPoint?
    var onZoomStateChange: ((Bool) -> Void)?

    private var currentImage: UIImage?
    private var lastBoundsSize: CGSize = .zero
    private var lastReportedZoomed = false
    private var appliedDebugInitialZoom = false

    override init(frame: CGRect) {
        super.init(frame: frame)
        backgroundColor = .black
        minimumZoomScale = CGFloat(ImageZoomGeometry.minimumScale)
        maximumZoomScale = CGFloat(ImageZoomGeometry.maximumScale)
        bounces = true
        bouncesZoom = true
        alwaysBounceVertical = false
        alwaysBounceHorizontal = false
        showsHorizontalScrollIndicator = false
        showsVerticalScrollIndicator = false
        contentInsetAdjustmentBehavior = .never
        decelerationRate = .fast
        panGestureRecognizer.isEnabled = false

        addSubview(imageView)

        let doubleTap = UITapGestureRecognizer(target: self, action: #selector(handleDoubleTap(_:)))
        doubleTap.numberOfTapsRequired = 2
        addGestureRecognizer(doubleTap)

        isAccessibilityElement = true
        accessibilityTraits = [.image, .adjustable]
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    func configure(image: UIImage) {
        guard currentImage !== image else { return }
        currentImage = image
        imageView.image = image
        appliedDebugInitialZoom = false
        zoomScale = CGFloat(ImageZoomGeometry.minimumScale)
        contentOffset = .zero
        lastBoundsSize = .zero
        setNeedsLayout()
        layoutIfNeeded()
    }

    func resetZoom(animated: Bool) {
        setZoomScale(CGFloat(ImageZoomGeometry.minimumScale), animated: animated)
        if !animated {
            centerImageView()
            syncZoomState()
        }
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard bounds.width > 0, bounds.height > 0, let image = currentImage else { return }

        if bounds.size != lastBoundsSize {
            let previousBounds = lastBoundsSize
            let previousContentSize = contentSize
            let previousOffset = contentOffset
            let previousScale = zoomScale
            let wasZoomed = ImageZoomGeometry.isZoomed(Double(previousScale))

            let fitted = ImageZoomGeometry.fittedSize(
                image: ImageZoomGeometry.Size(
                    width: Double(image.size.width),
                    height: Double(image.size.height)
                ),
                in: ImageZoomGeometry.Size(
                    width: Double(bounds.width),
                    height: Double(bounds.height)
                )
            )
            let fittedCGSize = CGSize(width: fitted.width, height: fitted.height)

            zoomScale = CGFloat(ImageZoomGeometry.minimumScale)
            imageView.frame = CGRect(origin: .zero, size: fittedCGSize)
            contentSize = fittedCGSize

            if wasZoomed, previousBounds.width > 0, previousBounds.height > 0 {
                let restoredScale = CGFloat(ImageZoomGeometry.clampedScale(Double(previousScale)))
                zoomScale = restoredScale
                let newOffset = ImageZoomGeometry.resizedOffset(
                    previousOffset: ImageZoomGeometry.Point(
                        x: Double(previousOffset.x),
                        y: Double(previousOffset.y)
                    ),
                    previousContentSize: ImageZoomGeometry.Size(
                        width: Double(previousContentSize.width),
                        height: Double(previousContentSize.height)
                    ),
                    previousViewport: ImageZoomGeometry.Size(
                        width: Double(previousBounds.width),
                        height: Double(previousBounds.height)
                    ),
                    newContentSize: ImageZoomGeometry.Size(
                        width: Double(contentSize.width),
                        height: Double(contentSize.height)
                    ),
                    newViewport: ImageZoomGeometry.Size(
                        width: Double(bounds.width),
                        height: Double(bounds.height)
                    ),
                    wasZoomed: true
                )
                contentOffset = CGPoint(x: newOffset.x, y: newOffset.y)
            } else {
                contentOffset = .zero
            }

            lastBoundsSize = bounds.size
            applyDebugInitialZoomIfNeeded()
            centerImageView()
            syncZoomState()
        } else {
            centerImageView()
        }
    }

    private func applyDebugInitialZoomIfNeeded() {
        #if DEBUG
            guard !appliedDebugInitialZoom, let targetScale = debugInitialZoom else { return }
            appliedDebugInitialZoom = true
            let clamped = CGFloat(ImageZoomGeometry.clampedScale(Double(targetScale)))
            guard ImageZoomGeometry.isZoomed(Double(clamped)) else { return }
            let focus = debugInitialFocus ?? CGPoint(x: 0.5, y: 0.5)
            let center = ImageZoomGeometry.Point(
                x: Double(imageView.bounds.width * focus.x),
                y: Double(imageView.bounds.height * focus.y)
            )
            let rect = ImageZoomGeometry.zoomRect(
                forScale: Double(clamped),
                center: center,
                imageSize: ImageZoomGeometry.Size(
                    width: Double(imageView.bounds.width),
                    height: Double(imageView.bounds.height)
                )
            )
            zoom(
                to: CGRect(x: rect.x, y: rect.y, width: rect.width, height: rect.height),
                animated: false
            )
        #endif
    }

    func centerImageView() {
        let origin = ImageZoomGeometry.centeredOrigin(
            contentSize: ImageZoomGeometry.Size(
                width: Double(imageView.frame.width),
                height: Double(imageView.frame.height)
            ),
            containerSize: ImageZoomGeometry.Size(
                width: Double(bounds.width),
                height: Double(bounds.height)
            )
        )
        imageView.frame.origin = CGPoint(x: origin.x, y: origin.y)
    }

    func syncZoomState() {
        let zoomed = ImageZoomGeometry.isZoomed(Double(zoomScale))
        if panGestureRecognizer.isEnabled != zoomed {
            panGestureRecognizer.isEnabled = zoomed
        }
        if zoomed != lastReportedZoomed {
            lastReportedZoomed = zoomed
            onZoomStateChange?(zoomed)
        }
    }

    @objc private func handleDoubleTap(_ recognizer: UITapGestureRecognizer) {
        guard imageView.bounds.width > 0, imageView.bounds.height > 0 else { return }
        let targetScale = ImageZoomGeometry.doubleTapTargetScale(current: Double(zoomScale))
        if !ImageZoomGeometry.isZoomed(targetScale) {
            resetZoom(animated: !reduceMotion)
            return
        }
        let tapPoint = recognizer.location(in: imageView)
        zoom(toScale: targetScale, around: tapPoint, animated: !reduceMotion)
    }

    private func zoom(toScale targetScale: Double, around point: CGPoint, animated: Bool) {
        guard imageView.bounds.width > 0, imageView.bounds.height > 0 else { return }
        let clamped = ImageZoomGeometry.clampedScale(targetScale)
        if !ImageZoomGeometry.isZoomed(clamped) {
            resetZoom(animated: animated)
            return
        }
        let rect = ImageZoomGeometry.zoomRect(
            forScale: clamped,
            center: ImageZoomGeometry.Point(x: Double(point.x), y: Double(point.y)),
            imageSize: ImageZoomGeometry.Size(
                width: Double(imageView.bounds.width),
                height: Double(imageView.bounds.height)
            )
        )
        zoom(
            to: CGRect(x: rect.x, y: rect.y, width: rect.width, height: rect.height),
            animated: animated
        )
        if !animated {
            centerImageView()
            syncZoomState()
        }
    }

    // MARK: - Accessibility

    override var accessibilityLabel: String? {
        get { imageLabel }
        set {}
    }

    override var accessibilityValue: String? {
        get { Double(zoomScale).formatted(.percent.precision(.fractionLength(0))) }
        set {}
    }

    override var accessibilityHint: String? {
        get { strings.hint }
        set {}
    }

    override func accessibilityIncrement() {
        stepZoom(zoomingIn: true)
    }

    override func accessibilityDecrement() {
        stepZoom(zoomingIn: false)
    }

    private func stepZoom(zoomingIn: Bool) {
        let next = ImageZoomGeometry.steppedScale(current: Double(zoomScale), zoomingIn: zoomingIn)
        let center = CGPoint(x: imageView.bounds.midX, y: imageView.bounds.midY)
        zoom(toScale: next, around: center, animated: !reduceMotion)
    }

    private func rebuildAccessibilityActions() {
        guard !strings.zoomIn.isEmpty else { return }
        accessibilityCustomActions = [
            UIAccessibilityCustomAction(name: strings.zoomIn) { [weak self] _ in
                self?.stepZoom(zoomingIn: true)
                return true
            },
            UIAccessibilityCustomAction(name: strings.zoomOut) { [weak self] _ in
                self?.stepZoom(zoomingIn: false)
                return true
            },
            UIAccessibilityCustomAction(name: strings.resetZoom) { [weak self] _ in
                guard let self else { return false }
                self.resetZoom(animated: !self.reduceMotion)
                return true
            },
        ]
    }
}
