import Foundation
import HarnessPresentation
import Testing

@Suite("Image zoom geometry")
struct ImageZoomGeometryTests {
    @Test("clampedScale bounds scale and handles non-finite inputs")
    func clampedScaleBounds() {
        #expect(ImageZoomGeometry.clampedScale(0.25) == ImageZoomGeometry.minimumScale)
        #expect(ImageZoomGeometry.clampedScale(1.0) == 1.0)
        #expect(ImageZoomGeometry.clampedScale(3.2) == 3.2)
        #expect(ImageZoomGeometry.clampedScale(12.0) == ImageZoomGeometry.maximumScale)
        #expect(ImageZoomGeometry.clampedScale(.nan) == ImageZoomGeometry.minimumScale)
        #expect(ImageZoomGeometry.clampedScale(.infinity) == ImageZoomGeometry.minimumScale)
    }

    @Test("isZoomed respects epsilon threshold")
    func isZoomedThreshold() {
        #expect(!ImageZoomGeometry.isZoomed(1.0))
        #expect(!ImageZoomGeometry.isZoomed(1.005))
        #expect(!ImageZoomGeometry.isZoomed(.nan))
        #expect(ImageZoomGeometry.isZoomed(1.02))
        #expect(ImageZoomGeometry.isZoomed(2.5))
    }

    @Test("fittedSize preserves aspect ratio without exceeding container")
    func fittedSizeAspectFit() {
        let container = ImageZoomGeometry.Size(width: 390, height: 700)

        let landscape = ImageZoomGeometry.fittedSize(
            image: ImageZoomGeometry.Size(width: 2000, height: 1000),
            in: container
        )
        #expect(abs(landscape.width - 390) < 0.001)
        #expect(abs(landscape.height - 195) < 0.001)
        #expect(landscape.width <= container.width)
        #expect(landscape.height <= container.height)

        let portrait = ImageZoomGeometry.fittedSize(
            image: ImageZoomGeometry.Size(width: 500, height: 2000),
            in: container
        )
        #expect(abs(portrait.width - 175) < 0.001)
        #expect(abs(portrait.height - 700) < 0.001)
        #expect(portrait.width <= container.width)
        #expect(portrait.height <= container.height)

        let small = ImageZoomGeometry.fittedSize(
            image: ImageZoomGeometry.Size(width: 100, height: 50),
            in: container
        )
        #expect(abs(small.width - 390) < 0.001)
        #expect(abs(small.height - 195) < 0.001)

        #expect(
            ImageZoomGeometry.fittedSize(
                image: ImageZoomGeometry.Size(width: 0, height: 100),
                in: container
            ) == .zero)
        #expect(
            ImageZoomGeometry.fittedSize(
                image: ImageZoomGeometry.Size(width: .nan, height: 100),
                in: container
            ) == .zero)
    }

    @Test("doubleTapTargetScale toggles between fit and zoom")
    func doubleTapToggle() {
        #expect(
            ImageZoomGeometry.doubleTapTargetScale(current: 1.0)
                == ImageZoomGeometry.doubleTapScale)
        #expect(
            ImageZoomGeometry.doubleTapTargetScale(current: 1.005)
                == ImageZoomGeometry.doubleTapScale)
        #expect(
            ImageZoomGeometry.doubleTapTargetScale(current: 1.5)
                == ImageZoomGeometry.minimumScale)
        #expect(
            ImageZoomGeometry.doubleTapTargetScale(current: 4.0)
                == ImageZoomGeometry.minimumScale)
    }

    @Test("zoomRect centers on tap and clamps strictly to image edges")
    func zoomRectCenteringAndClamping() {
        let image = ImageZoomGeometry.Size(width: 400, height: 200)

        let centerRect = ImageZoomGeometry.zoomRect(
            forScale: 2.0,
            center: ImageZoomGeometry.Point(x: 200, y: 100),
            imageSize: image
        )
        #expect(abs(centerRect.width - 200) < 0.001)
        #expect(abs(centerRect.height - 100) < 0.001)
        #expect(abs(centerRect.x - 100) < 0.001)
        #expect(abs(centerRect.y - 50) < 0.001)

        let topLeftRect = ImageZoomGeometry.zoomRect(
            forScale: 2.5,
            center: ImageZoomGeometry.Point(x: 10, y: 5),
            imageSize: image
        )
        #expect(topLeftRect.x == 0)
        #expect(topLeftRect.y == 0)
        #expect(abs(topLeftRect.width - 160) < 0.001)
        #expect(abs(topLeftRect.height - 80) < 0.001)

        let bottomRightRect = ImageZoomGeometry.zoomRect(
            forScale: 2.5,
            center: ImageZoomGeometry.Point(x: 395, y: 195),
            imageSize: image
        )
        #expect(abs(bottomRightRect.x - 240) < 0.001)
        #expect(abs(bottomRightRect.y - 120) < 0.001)

        let letterboxRect = ImageZoomGeometry.zoomRect(
            forScale: 2.0,
            center: ImageZoomGeometry.Point(x: 500, y: -40),
            imageSize: image
        )
        #expect(abs(letterboxRect.x - 200) < 0.001)
        #expect(letterboxRect.y == 0)
    }

    @Test("centeredOrigin centers smaller content and pins larger content to zero")
    func centeredOriginAlignment() {
        let container = ImageZoomGeometry.Size(width: 390, height: 700)

        let fit = ImageZoomGeometry.centeredOrigin(
            contentSize: ImageZoomGeometry.Size(width: 390, height: 200),
            containerSize: container
        )
        #expect(fit.x == 0)
        #expect(abs(fit.y - 250) < 0.001)

        let zoomed = ImageZoomGeometry.centeredOrigin(
            contentSize: ImageZoomGeometry.Size(width: 975, height: 500),
            containerSize: container
        )
        #expect(zoomed.x == 0)
        #expect(abs(zoomed.y - 100) < 0.001)

        let oversized = ImageZoomGeometry.centeredOrigin(
            contentSize: ImageZoomGeometry.Size(width: 1200, height: 900),
            containerSize: container
        )
        #expect(oversized == .zero)
    }

    @Test("steppedScale advances cleanly through accessibility zoom stops")
    func accessibilitySteps() {
        #expect(ImageZoomGeometry.steppedScale(current: 1.0, zoomingIn: true) == 2.0)
        #expect(ImageZoomGeometry.steppedScale(current: 2.0, zoomingIn: true) == 3.5)
        #expect(ImageZoomGeometry.steppedScale(current: 2.005, zoomingIn: true) == 3.5)
        #expect(ImageZoomGeometry.steppedScale(current: 3.5, zoomingIn: true) == 6.0)
        #expect(ImageZoomGeometry.steppedScale(current: 6.0, zoomingIn: true) == 6.0)

        #expect(ImageZoomGeometry.steppedScale(current: 6.0, zoomingIn: false) == 3.5)
        #expect(ImageZoomGeometry.steppedScale(current: 3.5, zoomingIn: false) == 2.0)
        #expect(ImageZoomGeometry.steppedScale(current: 2.005, zoomingIn: false) == 1.0)
        #expect(ImageZoomGeometry.steppedScale(current: 1.0, zoomingIn: false) == 1.0)
    }

    @Test("resizedOffset stays zero at fit and preserves clamped focal point when zoomed")
    func resizeBehavior() {
        let atFit = ImageZoomGeometry.resizedOffset(
            previousOffset: ImageZoomGeometry.Point(x: 50, y: 50),
            previousContentSize: ImageZoomGeometry.Size(width: 390, height: 260),
            previousViewport: ImageZoomGeometry.Size(width: 390, height: 700),
            newContentSize: ImageZoomGeometry.Size(width: 700, height: 390),
            newViewport: ImageZoomGeometry.Size(width: 700, height: 390),
            wasZoomed: false
        )
        #expect(atFit == .zero)

        let zoomed = ImageZoomGeometry.resizedOffset(
            previousOffset: ImageZoomGeometry.Point(x: 400, y: 200),
            previousContentSize: ImageZoomGeometry.Size(width: 1000, height: 1000),
            previousViewport: ImageZoomGeometry.Size(width: 400, height: 600),
            newContentSize: ImageZoomGeometry.Size(width: 1200, height: 1200),
            newViewport: ImageZoomGeometry.Size(width: 600, height: 400),
            wasZoomed: true
        )
        // Previous center ratio: x = (400 + 200) / 1000 = 0.6, y = (200 + 300) / 1000 = 0.5
        // New offset: x = 0.6 * 1200 - 300 = 420, y = 0.5 * 1200 - 200 = 400
        #expect(abs(zoomed.x - 420) < 0.001)
        #expect(abs(zoomed.y - 400) < 0.001)

        let clamped = ImageZoomGeometry.resizedOffset(
            previousOffset: ImageZoomGeometry.Point(x: 900, y: 900),
            previousContentSize: ImageZoomGeometry.Size(width: 1000, height: 1000),
            previousViewport: ImageZoomGeometry.Size(width: 400, height: 400),
            newContentSize: ImageZoomGeometry.Size(width: 800, height: 800),
            newViewport: ImageZoomGeometry.Size(width: 500, height: 500),
            wasZoomed: true
        )
        #expect(clamped.x == 300)
        #expect(clamped.y == 300)
    }
}
