import CoreGraphics
import CoreMedia
import Foundation
import VideoToolbox

public struct Picture: @unchecked Sendable {
    public let sample: CMSampleBuffer
    let change: CGPoint?
}

struct DecodeError: Error {
    let status: OSStatus
}

enum AnnexB {
    static func units(_ stream: Data) -> [Data] {
        let bytes = [UInt8](stream)
        var starts: [(code: Int, unit: Int)] = []
        var index = 0
        while index + 2 < bytes.count {
            if bytes[index] == 0, bytes[index + 1] == 0, bytes[index + 2] == 1 {
                let code = index > 0 && bytes[index - 1] == 0 ? index - 1 : index
                starts.append((code, index + 3))
                index += 3
            } else {
                index += 1
            }
        }
        return starts.indices.map { position in
            let end = position + 1 < starts.count ? starts[position + 1].code : bytes.count
            return Data(bytes[starts[position].unit..<end])
        }.filter { !$0.isEmpty }
    }

    static func lengthPrefixed(_ units: [Data]) -> Data {
        units.reduce(into: Data()) { result, unit in
            withUnsafeBytes(of: UInt32(unit.count).bigEndian) { result.append(contentsOf: $0) }
            result.append(unit)
        }
    }

    static func kind(_ unit: Data) -> UInt8 { (unit.first ?? 0) & 0x1f }
}

actor VideoDecoder {
    private var session: VTDecompressionSession?
    private var format: CMVideoFormatDescription?
    private var activity = ActivityMap()

    func decode(_ data: Data) throws -> Picture? {
        let units = AnnexB.units(data)
        let sets = units.filter { [7, 8].contains(AnnexB.kind($0)) }
        if sets.contains(where: { AnnexB.kind($0) == 7 }) { try adopt(sets) }
        let slices = units.filter { [1, 5].contains(AnnexB.kind($0)) }
        guard !slices.isEmpty else { return nil }
        guard let session, let format else { throw DecodeError(status: kVTInvalidSessionErr) }
        let sample = try Self.compressed(AnnexB.lengthPrefixed(slices), format)
        nonisolated(unsafe) var result: Result<CVPixelBuffer, DecodeError> = .failure(
            DecodeError(status: kVTVideoDecoderBadDataErr))
        let status = VTDecompressionSessionDecodeFrame(
            session, sampleBuffer: sample, flags: [], infoFlagsOut: nil
        ) { status, _, image, _, _ in
            if let image {
                result = .success(image)
            } else {
                result = .failure(.init(status: status))
            }
        }
        guard status == noErr else { throw DecodeError(status: status) }
        let image = try result.get()
        return Picture(
            sample: try Self.displayable(image), change: activity.change(to: Self.cells(of: image)))
    }

    private func adopt(_ sets: [Data]) throws {
        var next: CMFormatDescription?
        let pointers = sets.map { set in
            let copy = UnsafeMutablePointer<UInt8>.allocate(capacity: set.count)
            set.copyBytes(to: copy, count: set.count)
            return UnsafePointer(copy)
        }
        defer { for pointer in pointers { pointer.deallocate() } }
        let status = CMVideoFormatDescriptionCreateFromH264ParameterSets(
            allocator: nil, parameterSetCount: sets.count, parameterSetPointers: pointers,
            parameterSetSizes: sets.map(\.count), nalUnitHeaderLength: 4,
            formatDescriptionOut: &next)
        guard status == noErr, let next else { throw DecodeError(status: status) }
        if let session,
            VTDecompressionSessionCanAcceptFormatDescription(session, formatDescription: next)
        {
            format = next
            return
        }
        session.map(VTDecompressionSessionInvalidate)
        var created: VTDecompressionSession?
        let output: [CFString: Any] = [
            kCVPixelBufferPixelFormatTypeKey: kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
            kCVPixelBufferIOSurfacePropertiesKey: [:] as CFDictionary,
        ]
        let opened = VTDecompressionSessionCreate(
            allocator: nil, formatDescription: next, decoderSpecification: nil,
            imageBufferAttributes: output as CFDictionary, outputCallback: nil,
            decompressionSessionOut: &created)
        guard opened == noErr, let created else { throw DecodeError(status: opened) }
        VTSessionSetProperty(
            created, key: kVTDecompressionPropertyKey_RealTime, value: kCFBooleanTrue)
        (session, format) = (created, next)
    }

    private static func compressed(
        _ data: Data, _ format: CMVideoFormatDescription
    ) throws -> CMSampleBuffer {
        let block = try CMBlockBuffer(length: data.count, flags: .assureMemoryNow)
        try data.withUnsafeBytes { try block.replaceDataBytes(with: $0) }
        return try CMSampleBuffer(
            dataBuffer: block, formatDescription: format, numSamples: 1, sampleTimings: [],
            sampleSizes: [data.count])
    }

    private static func displayable(_ image: CVPixelBuffer) throws -> CMSampleBuffer {
        for (key, value) in [
            (kCVImageBufferYCbCrMatrixKey, kCVImageBufferYCbCrMatrix_ITU_R_601_4),
            (kCVImageBufferTransferFunctionKey, kCVImageBufferTransferFunction_sRGB),
            (kCVImageBufferColorPrimariesKey, kCVImageBufferColorPrimaries_ITU_R_709_2),
        ] {
            CVBufferSetAttachment(image, key, value, .shouldPropagate)
        }
        let sample = try CMSampleBuffer(
            imageBuffer: image, formatDescription: CMVideoFormatDescription(imageBuffer: image),
            sampleTiming: CMSampleTimingInfo(
                duration: .invalid, presentationTimeStamp: .zero, decodeTimeStamp: .invalid))
        sample.sampleAttachments[0][.displayImmediately] = true
        return sample
    }

    private static func cells(of image: CVPixelBuffer) -> [UInt8] {
        CVPixelBufferLockBaseAddress(image, .readOnly)
        defer { CVPixelBufferUnlockBaseAddress(image, .readOnly) }
        guard let base = CVPixelBufferGetBaseAddressOfPlane(image, 0) else { return [] }
        let luma = base.assumingMemoryBound(to: UInt8.self)
        let stride = CVPixelBufferGetBytesPerRowOfPlane(image, 0)
        let (width, height) = (CVPixelBufferGetWidth(image), CVPixelBufferGetHeight(image))
        let (cellWidth, cellHeight) = (width / ActivityMap.columns, height / ActivityMap.rows)
        guard cellWidth > 3, cellHeight > 3 else { return [] }
        return (0..<ActivityMap.rows * ActivityMap.columns).map { index in
            let x = index % ActivityMap.columns * cellWidth
            let y = index / ActivityMap.columns * cellHeight
            var (sum, count) = (0, 0)
            for row in Swift.stride(from: y, to: y + cellHeight, by: 4) {
                for column in Swift.stride(from: x, to: x + cellWidth, by: 4) {
                    sum += Int(luma[row * stride + column])
                    count += 1
                }
            }
            return UInt8(sum / count)
        }
    }
}
