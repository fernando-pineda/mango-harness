use openh264::decoder::{Decoder as OpenH264, DecoderConfig, Flush};
use openh264::formats::YUVSource;
use openh264::{Error, OpenH264API};

use super::DecodeError;
use crate::Frame;

pub struct Decoder(OpenH264);

impl From<Error> for DecodeError {
    fn from(error: Error) -> Self {
        Self(error.to_string())
    }
}

impl Decoder {
    pub fn new() -> Result<Self, DecodeError> {
        let config = DecoderConfig::new().flush_after_decode(Flush::NoFlush);
        Ok(Self(OpenH264::with_api_config(
            OpenH264API::from_source(),
            config,
        )?))
    }

    pub fn decode(&mut self, packet: &[u8]) -> Result<Option<Frame>, DecodeError> {
        Ok(self.0.decode(packet)?.map(|picture| {
            let (width, height) = picture.dimensions();
            let (stride_y, stride_u, stride_v) = picture.strides();
            let mut y = Vec::with_capacity(width * height);
            for row in picture.y().chunks(stride_y).take(height) {
                y.extend_from_slice(&row[..width]);
            }
            let mut uv = Vec::with_capacity(width * height / 2);
            let rows = picture
                .u()
                .chunks(stride_u)
                .zip(picture.v().chunks(stride_v));
            for (u, v) in rows.take(height / 2) {
                uv.extend(u[..width / 2].iter().zip(v).flat_map(|(&u, &v)| [u, v]));
            }
            Frame {
                width: width as u32,
                height: height as u32,
                y,
                uv,
            }
        }))
    }
}
