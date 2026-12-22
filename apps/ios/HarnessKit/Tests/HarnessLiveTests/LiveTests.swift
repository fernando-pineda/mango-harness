import CoreGraphics
import CoreMedia
import Foundation
import HarnessSync
import HarnessTesting
import Testing

@testable import HarnessLive

private let key = Data(
    base64Encoded:
        "AAAAAWdCwAraEewFqBAQKgAAAwACAAADAGUeJE1AAAAAAWjOA7yAAAABZYiEOhGKAAJnMcAARN44AAntScRigACVzHAAFTaOAAKQMnXXT11109eA"
)!
private let delta = Data(base64Encoded: "AAAAAUGaIqEcUAAQuIwAARvUOAAJG9NP+JWz+fsfzJ22/nW4")!

private func video(_ frame: UInt8, _ picture: Data, isKey: Bool = true) -> Data {
    Data([1, isKey ? 1 : 0, 0, 0, 0, frame] + [UInt8](repeating: 0, count: 10)) + picture
}

struct WireTests {
    @Test func readsTheVideoHeader() throws {
        let packet = try #require(
            VideoPacket(Data([1, 1, 1, 2, 3, 4] + [UInt8](0..<10) + [9, 8])))
        #expect(packet.isKey)
        #expect(packet.frame == 0x0102_0304)
        #expect([UInt8](packet.data) == [9, 8])
        #expect(VideoPacket(video(1, Data())) == nil)
        #expect(VideoPacket(Data(#"{"t":"hello","w":1440,"h":848}"#.utf8)) == nil)
    }

    @Test func readsNotices() {
        func notice(_ text: String) -> Notice { Notice(Data(text.utf8)) }
        #expect(
            notice(#"{"t":"hello","w":1440,"h":848,"os":"linux"}"#)
                == .size(width: 1440, height: 848))
        #expect(notice(#"{"t":"ping","s":17}"#) == .ping(17))
        #expect(notice(#"{"t":"close"}"#) == .close)
        #expect(notice(#"{"t":"clip","d":"x"}"#) == .other)
    }

    @Test func writesInputAsTheBrowserReadsIt() {
        #expect(StreamInput.move(x: 4, y: 9).text == "m,4,9")
        #expect(StreamInput.click().map(\.text) == ["b,1,1", "b,1,0"])
        #expect(StreamInput.click(.right).map(\.text) == ["b,3,1", "b,3,0"])
        #expect(StreamInput.scroll(dx: 0, dy: -12.345).text == "sp,0.0,-12.3")
        #expect(
            StreamInput.type("ñ€\n").map(\.text).filter { $0.hasSuffix(",1") } == [
                "k,241,1", "k,16785580,1", "k,65293,1",
            ])
        #expect(
            StreamInput.paste("a,b").map(\.text) == [
                "r", "c,a,b", "k,65507,1", "k,118,1", "k,118,0", "k,65507,0",
            ])
    }
}

struct ViewportTests {
    private let host = CGSize(width: 390, height: 642)
    private let page = CGSize(width: 1440, height: 848)

    private func viewport(around center: CGPoint? = nil) -> Viewport {
        var viewport = Viewport()
        viewport.layout(host: host, page: page, around: center)
        return viewport
    }

    @Test func startsFillingTheHeightAroundTheActiveZone() {
        let viewport = viewport(around: CGPoint(x: 1000, y: 100))
        #expect(viewport.visible.height == 1)
        #expect(abs(viewport.visible.midX - 1000 / 1440) < 0.001)
        #expect(!viewport.showsWholePage)
    }

    @Test func neverShowsBeyondThePage() {
        let viewport = viewport(around: CGPoint(x: 5000, y: 0))
        #expect(viewport.pageFrame.maxX == host.width)
        #expect(viewport.toPage(CGPoint(x: 9999, y: -50)) == CGPoint(x: 1439, y: 0))
    }

    @Test func theWholePageFitsAndIsCentered() {
        var viewport = viewport()
        viewport.showWholePage()
        #expect(viewport.showsWholePage)
        #expect(viewport.pageFrame.width == 390)
        #expect(viewport.pageFrame.midY == host.height / 2)
    }

    @Test func pinchingKeepsThePointUnderTheFingers() {
        var viewport = viewport()
        let finger = CGPoint(x: 200, y: 300)
        let before = viewport.toPage(finger)
        viewport.pinch(by: 1.8, at: finger)
        #expect(viewport.toPage(finger) == before)
        viewport.pinch(by: 100, at: finger)
        #expect(viewport.scale == 4)
    }

    @Test func panningReturnsWhatThePageStillHasToScroll() {
        var viewport = viewport(around: CGPoint(x: 0, y: 0))
        #expect(viewport.pan(by: CGSize(width: 0, height: -30)) == CGSize(width: 0, height: -30))
        #expect(viewport.pan(by: CGSize(width: -40, height: 0)) == .zero)
        #expect(viewport.origin.x == -40)
    }

    @Test func waitsForARealScreenSize() {
        var viewport = Viewport()
        viewport.layout(host: CGSize(width: 390, height: 0), page: page, around: nil)
        viewport.layout(host: host, page: page, around: nil)
        #expect(viewport == self.viewport())
    }

    @Test func theWholePageStaysWholeWhenTheScreenChanges() {
        var viewport = viewport()
        viewport.showWholePage()
        viewport.layout(host: CGSize(width: 300, height: 642), page: page, around: nil)
        #expect(viewport.showsWholePage)
        #expect(viewport.pageFrame.width == 300)
    }

    @Test func aShorterScreenKeepsTheSameCenter() {
        var viewport = viewport(around: CGPoint(x: 1000, y: 400))
        let center = viewport.visible.midX
        viewport.layout(host: CGSize(width: 390, height: 395), page: page, around: nil)
        #expect(abs(viewport.visible.midX - center) < 0.001)
    }
}

struct ActivityMapTests {
    @Test func findsWhereThePictureChanged() {
        var map = ActivityMap()
        var cells = [UInt8](repeating: 200, count: ActivityMap.columns * ActivityMap.rows)
        #expect(map.change(to: cells) == nil)
        cells[10 * ActivityMap.columns + 21] = 90
        cells[10 * ActivityMap.columns + 22] = 90
        cells[12 * ActivityMap.columns + 30] = 90
        let point = map.change(to: cells)
        #expect(point == CGPoint(x: 26.0 / 36, y: 11.5 / 21))
        #expect(map.change(to: cells) == nil)
        #expect(map.change(to: cells.map { $0 / 3 }) == nil)
    }
}

struct VideoDecoderTests {
    @Test func splitsAnnexBAndDecodesAKeyframeAndADelta() async throws {
        #expect(AnnexB.units(key).map(AnnexB.kind) == [7, 8, 5])
        let decoder = VideoDecoder()
        let first = try #require(try await decoder.decode(key))
        let format = try #require(first.sample.formatDescription)
        #expect(format.dimensions.width == 64)
        #expect(format.dimensions.height == 48)
        #expect(try await decoder.decode(delta) != nil)
    }

    @Test func aDeltaWithoutItsKeyframeFails() async {
        await #expect(throws: DecodeError.self) { try await VideoDecoder().decode(delta) }
    }
}

private final class FakeConnection: Connection {
    private let incoming: AsyncThrowingStream<Data, any Error>
    private let feed: AsyncThrowingStream<Data, any Error>.Continuation
    private let sent: AsyncStream<String>
    private let record: AsyncStream<String>.Continuation

    init() {
        (incoming, feed) = AsyncThrowingStream.makeStream()
        (sent, record) = AsyncStream.makeStream()
    }

    func send(_ text: String) async throws { record.yield(text) }

    func receive() async throws -> Data {
        for try await data in incoming { return data }
        throw URLError(.networkConnectionLost)
    }

    func ping() async throws {}

    func close() {
        feed.finish()
        record.finish()
    }

    func push(_ data: Data) { feed.yield(data) }

    func next() async -> String? { await sent.first { _ in true } }
}

private struct FakeBrowser: Transport {
    let connection: FakeConnection

    func connect(_ request: URLRequest) async throws -> any Connection { connection }
}

@MainActor
@Suite(.timeLimit(.minutes(1)))
struct BrowserStreamTests {
    private func open(
        clock: any Clock<Duration> = ContinuousClock()
    ) async -> (BrowserStream, FakeConnection) {
        let connection = FakeConnection()
        let request = URLRequest(url: URL(string: "http://100.64.0.7:4870/v1/browser/nico/stream")!)
        let stream = BrowserStream(
            request: request, transport: FakeBrowser(connection: connection),
            clock: clock)
        stream.start()
        #expect(await connection.next() == "v,1")
        return (stream, connection)
    }

    @Test func acknowledgesPicturesAndShowsThem() async {
        let (stream, connection) = await open()
        let (shown, show) = AsyncStream<Void>.makeStream()
        _ = stream.attach { _ in show.yield() }
        connection.push(Data(#"{"t":"hello","w":64,"h":48}"#.utf8))
        connection.push(video(7, key))
        #expect(await connection.next() == "a,7")
        for await _ in shown { break }
        #expect(stream.isLive)
        #expect(stream.size == CGSize(width: 64, height: 48))
        stream.stop()
    }

    @Test func asksForAKeyframeWhenItCannotDecode() async {
        let (stream, connection) = await open()
        connection.push(video(8, delta, isKey: false))
        #expect(await connection.next() == "a,8")
        #expect(await connection.next() == "kf")
        connection.push(Data(#"{"t":"ping","s":17}"#.utf8))
        #expect(await connection.next() == "po,17")
        stream.stop()
    }

    @Test func aSilentConnectionIsClosed() async {
        let clock = ManualClock()
        let (stream, connection) = await open(clock: clock)
        await clock.untilSleeping(for: .seconds(5))
        connection.push(Data(#"{"t":"ping","s":17}"#.utf8))
        #expect(await connection.next() == "po,17")
        await clock.advance(by: .seconds(5))
        await clock.advance(by: .seconds(5))
        #expect(await connection.next() == nil)
        stream.stop()
    }

    @Test func inputLeavesOnlyWithControlAndLettingGoReleasesTheKeys() async {
        let (stream, connection) = await open()
        stream.send(StreamInput.click())
        stream.hasControl = true
        stream.send([.move(x: 1, y: 2)])
        #expect(await connection.next() == "m,1,2")
        stream.hasControl = false
        #expect(await connection.next() == "r")
        stream.stop()
    }
}
