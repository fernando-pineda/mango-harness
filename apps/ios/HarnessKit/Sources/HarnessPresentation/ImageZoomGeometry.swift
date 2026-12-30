import Foundation

public enum ImageZoomGeometry {
    public struct Size: Equatable, Sendable {
        public var width: Double
        public var height: Double

        public init(width: Double, height: Double) {
            self.width = width
            self.height = height
        }

        public static let zero = Size(width: 0, height: 0)
    }

    public struct Point: Equatable, Sendable {
        public var x: Double
        public var y: Double

        public init(x: Double, y: Double) {
            self.x = x
            self.y = y
        }

        public static let zero = Point(x: 0, y: 0)
    }

    public struct Rect: Equatable, Sendable {
        public var x: Double
        public var y: Double
        public var width: Double
        public var height: Double

        public init(x: Double, y: Double, width: Double, height: Double) {
            self.x = x
            self.y = y
            self.width = width
            self.height = height
        }

        public static let zero = Rect(x: 0, y: 0, width: 0, height: 0)
    }

    public static let minimumScale: Double = 1.0
    public static let maximumScale: Double = 6.0
    public static let doubleTapScale: Double = 2.5
    public static let zoomedEpsilon: Double = 0.01
    public static let accessibilitySteps: [Double] = [1.0, 2.0, 3.5, 6.0]

    public static func clampedScale(_ scale: Double) -> Double {
        guard scale.isFinite else { return minimumScale }
        return min(max(scale, minimumScale), maximumScale)
    }

    public static func isZoomed(_ scale: Double) -> Bool {
        scale.isFinite && scale > minimumScale + zoomedEpsilon
    }

    public static func fittedSize(image: Size, in container: Size) -> Size {
        guard
            image.width.isFinite, image.height.isFinite,
            container.width.isFinite, container.height.isFinite,
            image.width > 0, image.height > 0,
            container.width > 0, container.height > 0
        else { return .zero }

        let factor = min(container.width / image.width, container.height / image.height)
        guard factor.isFinite, factor > 0 else { return .zero }

        let width = min(container.width, image.width * factor)
        let height = min(container.height, image.height * factor)
        return Size(width: width, height: height)
    }

    public static func doubleTapTargetScale(current: Double) -> Double {
        isZoomed(current) ? minimumScale : doubleTapScale
    }

    public static func zoomRect(
        forScale targetScale: Double, center: Point, imageSize: Size
    ) -> Rect {
        guard
            imageSize.width.isFinite, imageSize.height.isFinite,
            imageSize.width > 0, imageSize.height > 0
        else { return .zero }

        let scale = clampedScale(targetScale)
        let width = imageSize.width / scale
        let height = imageSize.height / scale
        let safeX =
            center.x.isFinite ? min(max(center.x, 0), imageSize.width) : imageSize.width * 0.5
        let safeY =
            center.y.isFinite ? min(max(center.y, 0), imageSize.height) : imageSize.height * 0.5

        let maxX = max(0, imageSize.width - width)
        let maxY = max(0, imageSize.height - height)
        let originX = min(max(safeX - width * 0.5, 0), maxX)
        let originY = min(max(safeY - height * 0.5, 0), maxY)
        return Rect(x: originX, y: originY, width: width, height: height)
    }

    public static func centeredOrigin(contentSize: Size, containerSize: Size) -> Point {
        guard
            contentSize.width.isFinite, contentSize.height.isFinite,
            containerSize.width.isFinite, containerSize.height.isFinite
        else { return .zero }

        let x = max((containerSize.width - contentSize.width) * 0.5, 0)
        let y = max((containerSize.height - contentSize.height) * 0.5, 0)
        return Point(x: x, y: y)
    }

    public static func clampedOffset(
        _ offset: Point, contentSize: Size, containerSize: Size
    ) -> Point {
        guard
            offset.x.isFinite, offset.y.isFinite,
            contentSize.width.isFinite, contentSize.height.isFinite,
            containerSize.width.isFinite, containerSize.height.isFinite
        else { return .zero }

        let maxX = max(contentSize.width - containerSize.width, 0)
        let maxY = max(contentSize.height - containerSize.height, 0)
        return Point(
            x: min(max(offset.x, 0), maxX),
            y: min(max(offset.y, 0), maxY)
        )
    }

    public static func steppedScale(current: Double, zoomingIn: Bool) -> Double {
        let clamped = clampedScale(current)
        if zoomingIn {
            for step in accessibilitySteps where step > clamped + zoomedEpsilon {
                return step
            }
            return maximumScale
        } else {
            for step in accessibilitySteps.reversed() where step < clamped - zoomedEpsilon {
                return step
            }
            return minimumScale
        }
    }

    public static func resizedOffset(
        previousOffset: Point,
        previousContentSize: Size,
        previousViewport: Size,
        newContentSize: Size,
        newViewport: Size,
        wasZoomed: Bool
    ) -> Point {
        guard
            wasZoomed,
            previousContentSize.width > 0, previousContentSize.height > 0,
            newContentSize.width > 0, newContentSize.height > 0,
            previousOffset.x.isFinite, previousOffset.y.isFinite,
            previousViewport.width.isFinite, previousViewport.height.isFinite,
            newViewport.width.isFinite, newViewport.height.isFinite
        else { return .zero }

        let centerRatioX = min(
            max((previousOffset.x + previousViewport.width * 0.5) / previousContentSize.width, 0), 1
        )
        let centerRatioY = min(
            max(
                (previousOffset.y + previousViewport.height * 0.5) / previousContentSize.height, 0),
            1)
        let rawOffset = Point(
            x: centerRatioX * newContentSize.width - newViewport.width * 0.5,
            y: centerRatioY * newContentSize.height - newViewport.height * 0.5
        )
        return clampedOffset(rawOffset, contentSize: newContentSize, containerSize: newViewport)
    }
}
