use std::ffi::c_void;
use std::ptr::{self, NonNull};

use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained};
use objc2_core_media::{
    CMBlockBuffer, CMFormatDescription, CMSampleBuffer, CMTime,
    CMVideoFormatDescriptionCreateFromH264ParameterSets, kCMBlockBufferAssureMemoryNowFlag,
};
use objc2_core_video::{
    CVImageBuffer, CVPixelBuffer, CVPixelBufferGetBaseAddressOfPlane,
    CVPixelBufferGetBytesPerRowOfPlane, CVPixelBufferGetHeight, CVPixelBufferGetWidth,
    CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress,
    kCVPixelBufferPixelFormatTypeKey, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
};
use objc2_video_toolbox::{
    VTDecodeFrameFlags, VTDecodeInfoFlags, VTDecompressionOutputCallbackRecord,
    VTDecompressionSession,
};

use super::{DecodeError, annexb};
use crate::Frame;

const SPS: u8 = 7;
const PPS: u8 = 8;
const SLICES: std::ops::RangeInclusive<u8> = 1..=5;
const LENGTH_PREFIX: i32 = 4;

type Output = Option<Result<Frame, DecodeError>>;

#[derive(Default)]
pub struct Decoder(Option<Session>);

struct Session {
    sps: Vec<u8>,
    pps: Vec<u8>,
    format: CFRetained<CMFormatDescription>,
    decompression: CFRetained<VTDecompressionSession>,
}

unsafe impl Send for Session {}

impl Drop for Session {
    fn drop(&mut self) {
        unsafe { self.decompression.invalidate() }
    }
}

fn check(call: &str, status: i32) -> Result<(), DecodeError> {
    if status == 0 {
        Ok(())
    } else {
        Err(DecodeError(format!("{call} failed with {status}")))
    }
}

fn created<T: objc2_core_foundation::Type>(
    call: &str,
    status: i32,
    object: *mut T,
) -> Result<CFRetained<T>, DecodeError> {
    check(call, status)?;
    let object = NonNull::new(object).ok_or_else(|| DecodeError(format!("{call} gave nothing")))?;
    Ok(unsafe { CFRetained::from_raw(object) })
}

impl Decoder {
    pub fn new() -> Result<Self, DecodeError> {
        Ok(Self::default())
    }

    pub fn decode(&mut self, packet: &[u8]) -> Result<Option<Frame>, DecodeError> {
        let (mut sps, mut pps) = (None, None);
        let mut sample = Vec::with_capacity(packet.len() + 16);
        for unit in annexb::units(packet) {
            match annexb::kind(unit) {
                SPS => sps = Some(unit),
                PPS => pps = Some(unit),
                kind if SLICES.contains(&kind) => {
                    let length = u32::try_from(unit.len())
                        .map_err(|_| DecodeError("a slice is too long".into()))?;
                    sample.extend(length.to_be_bytes());
                    sample.extend(unit);
                }
                _ => {}
            }
        }
        if let (Some(sps), Some(pps)) = (sps, pps)
            && !self
                .0
                .as_ref()
                .is_some_and(|s| s.sps == sps && s.pps == pps)
        {
            self.0 = Some(Session::new(sps, pps)?);
        }
        let Some(session) = &self.0 else {
            return Err(DecodeError("no keyframe yet".into()));
        };
        if sample.is_empty() {
            return Ok(None);
        }
        session.decode(&sample)
    }
}

impl Session {
    fn new(sps: &[u8], pps: &[u8]) -> Result<Self, DecodeError> {
        let mut pointers = [sps, pps].map(|set| NonNull::from(&set[0]));
        let mut sizes = [sps.len(), pps.len()];
        let mut format = ptr::null();
        let status = unsafe {
            CMVideoFormatDescriptionCreateFromH264ParameterSets(
                None,
                pointers.len(),
                NonNull::from(&mut pointers).cast(),
                NonNull::from(&mut sizes).cast(),
                LENGTH_PREFIX,
                NonNull::from(&mut format),
            )
        };
        let format: CFRetained<CMFormatDescription> =
            created("the format description", status, format.cast_mut())?;

        let nv12 = CFNumber::new_i32(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange as i32);
        let attributes =
            CFDictionary::from_slices(&[unsafe { kCVPixelBufferPixelFormatTypeKey }], &[&*nv12]);
        let callback = VTDecompressionOutputCallbackRecord {
            decompressionOutputCallback: Some(receive),
            decompressionOutputRefCon: ptr::null_mut(),
        };
        let mut decompression = ptr::null_mut();
        let status = unsafe {
            VTDecompressionSession::create(
                None,
                &format,
                None,
                Some(attributes.as_opaque()),
                &callback,
                NonNull::from(&mut decompression),
            )
        };
        Ok(Self {
            sps: sps.to_vec(),
            pps: pps.to_vec(),
            format,
            decompression: created("the decompression session", status, decompression)?,
        })
    }

    fn decode(&self, sample: &[u8]) -> Result<Option<Frame>, DecodeError> {
        let mut block = ptr::null_mut();
        let status = unsafe {
            CMBlockBuffer::create_with_memory_block(
                None,
                ptr::null_mut(),
                sample.len(),
                None,
                ptr::null(),
                0,
                sample.len(),
                kCMBlockBufferAssureMemoryNowFlag,
                NonNull::from(&mut block),
            )
        };
        let block = created("the block buffer", status, block)?;
        let status = unsafe {
            CMBlockBuffer::replace_data_bytes(
                NonNull::from(&sample[0]).cast(),
                &block,
                0,
                sample.len(),
            )
        };
        check("filling the block buffer", status)?;

        let size = sample.len();
        let mut buffer = ptr::null_mut();
        let status = unsafe {
            CMSampleBuffer::create_ready(
                None,
                Some(&block),
                Some(&self.format),
                1,
                0,
                ptr::null(),
                1,
                &size,
                NonNull::from(&mut buffer),
            )
        };
        let buffer = created("the sample buffer", status, buffer)?;

        let mut output: Output = None;
        let status = unsafe {
            self.decompression.decode_frame(
                &buffer,
                VTDecodeFrameFlags::empty(),
                (&raw mut output).cast(),
                ptr::null_mut(),
            )
        };
        check("decoding", status)?;
        output.transpose()
    }
}

unsafe extern "C-unwind" fn receive(
    _: *mut c_void,
    output: *mut c_void,
    status: i32,
    _: VTDecodeInfoFlags,
    image: *mut CVImageBuffer,
    _: CMTime,
    _: CMTime,
) {
    let output = unsafe { &mut *output.cast::<Output>() };
    *output = match check("decoding", status) {
        Err(error) => Some(Err(error)),
        Ok(()) => unsafe { image.as_ref() }.map(copy),
    };
}

fn copy(image: &CVPixelBuffer) -> Result<Frame, DecodeError> {
    let read_only = CVPixelBufferLockFlags::ReadOnly;
    let status = unsafe { CVPixelBufferLockBaseAddress(image, read_only) };
    check("locking the picture", status)?;
    let (width, height) = (CVPixelBufferGetWidth(image), CVPixelBufferGetHeight(image));
    let plane = |index: usize, rows: usize| {
        let base = CVPixelBufferGetBaseAddressOfPlane(image, index).cast::<u8>();
        let stride = CVPixelBufferGetBytesPerRowOfPlane(image, index);
        let mut bytes = Vec::with_capacity(width * rows);
        if !base.is_null() {
            for row in 0..rows {
                let row = unsafe { std::slice::from_raw_parts(base.add(row * stride), width) };
                bytes.extend_from_slice(row);
            }
        }
        bytes
    };
    let (y, uv) = (plane(0, height), plane(1, height / 2));
    let status = unsafe { CVPixelBufferUnlockBaseAddress(image, read_only) };
    check("unlocking the picture", status)?;
    if y.is_empty() || uv.is_empty() {
        return Err(DecodeError("the picture has no planes".into()));
    }
    Ok(Frame {
        width: width as u32,
        height: height as u32,
        y,
        uv,
    })
}
