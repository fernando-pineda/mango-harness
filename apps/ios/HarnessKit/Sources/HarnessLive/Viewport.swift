import CoreGraphics

public struct Viewport: Equatable, Sendable {
    static let deepest: CGFloat = 4

    public private(set) var scale: CGFloat = 1
    public private(set) var origin = CGPoint.zero
    private var host = CGSize.zero
    private var page = CGSize.zero

    public init() {}

    public var pageFrame: CGRect {
        CGRect(origin: origin, size: CGSize(width: page.width * scale, height: page.height * scale))
    }

    public var visible: CGRect {
        guard page.width > 0, page.height > 0 else { return .zero }
        let shown = CGRect(
            x: -origin.x / scale, y: -origin.y / scale, width: host.width / scale,
            height: host.height / scale
        ).intersection(CGRect(origin: .zero, size: page))
        return CGRect(
            x: shown.minX / page.width, y: shown.minY / page.height,
            width: shown.width / page.width, height: shown.height / page.height)
    }

    public var showsWholePage: Bool { scale <= whole * 1.001 }

    private var whole: CGFloat {
        page.width > 0 && page.height > 0
            ? min(host.width / page.width, host.height / page.height) : 1
    }

    private var filling: CGFloat { page.height > 0 ? host.height / page.height : 1 }

    public mutating func layout(host: CGSize, page: CGSize, around center: CGPoint?) {
        guard host != self.host || page != self.page, host.width > 0, host.height > 0,
            page.width > 0, page.height > 0
        else { return }
        let isFirst = self.host == .zero || page != self.page
        let wasWhole = showsWholePage
        let middle = toPage(CGPoint(x: self.host.width / 2, y: self.host.height / 2))
        (self.host, self.page) = (host, page)
        if isFirst {
            zoomIn(on: center)
        } else if wasWhole {
            showWholePage()
        } else {
            show(middle, scale: max(scale, whole))
        }
    }

    public mutating func showWholePage() {
        show(CGPoint(x: page.width / 2, y: page.height / 2), scale: whole)
    }

    public mutating func zoomIn(on point: CGPoint?) {
        show(point ?? CGPoint(x: page.width / 2, y: page.height / 2), scale: max(filling, whole))
    }

    public mutating func follow(_ point: CGPoint) { show(point, scale: scale) }

    public mutating func pinch(by factor: CGFloat, at anchor: CGPoint) {
        let held = toExactPage(anchor)
        let next = min(max(scale * factor, whole), max(whole, Self.deepest))
        scale = next
        place(CGPoint(x: anchor.x - held.x * next, y: anchor.y - held.y * next))
    }

    public mutating func pan(by delta: CGSize) -> CGSize {
        let before = origin
        place(CGPoint(x: origin.x + delta.width, y: origin.y + delta.height))
        return CGSize(
            width: delta.width - (origin.x - before.x), height: delta.height - (origin.y - before.y)
        )
    }

    public func toPage(_ point: CGPoint) -> CGPoint {
        let exact = toExactPage(point)
        return CGPoint(
            x: min(max(exact.x.rounded(), 0), max(page.width - 1, 0)),
            y: min(max(exact.y.rounded(), 0), max(page.height - 1, 0)))
    }

    private func toExactPage(_ point: CGPoint) -> CGPoint {
        CGPoint(x: (point.x - origin.x) / scale, y: (point.y - origin.y) / scale)
    }

    private mutating func show(_ point: CGPoint, scale next: CGFloat) {
        scale = next
        place(CGPoint(x: host.width / 2 - point.x * next, y: host.height / 2 - point.y * next))
    }

    private mutating func place(_ point: CGPoint) {
        origin = CGPoint(
            x: Self.settle(point.x, page.width * scale, host.width),
            y: Self.settle(point.y, page.height * scale, host.height))
    }

    private static func settle(_ at: CGFloat, _ size: CGFloat, _ host: CGFloat) -> CGFloat {
        size <= host ? (host - size) / 2 : min(max(at, host - size), 0)
    }
}
