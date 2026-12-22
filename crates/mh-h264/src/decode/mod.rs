#[cfg(any(target_os = "macos", test))]
mod annexb;
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod videotoolbox;
#[cfg(target_os = "macos")]
pub use videotoolbox::Decoder;

#[cfg(not(target_os = "macos"))]
mod software;
#[cfg(not(target_os = "macos"))]
pub use software::Decoder;

#[derive(Debug, thiserror::Error)]
#[error("h264 decoder: {0}")]
pub struct DecodeError(pub(crate) String);

#[cfg(test)]
mod tests {
    use super::Decoder;

    const KEY: &[u8] = include_bytes!("../../fixtures/key.h264");
    const DELTA: &[u8] = include_bytes!("../../fixtures/delta.h264");

    fn near(actual: [u8; 3], expected: [u8; 3]) -> bool {
        actual.iter().zip(expected).all(|(a, e)| a.abs_diff(e) <= 6)
    }

    #[test]
    fn decodes_a_keyframe_and_the_frame_after_it() {
        let mut decoder = Decoder::new().unwrap();
        let key = decoder.decode(KEY).unwrap().unwrap();
        assert_eq!((key.width, key.height), (64, 48));
        assert_eq!(key.y.len(), 64 * 48);
        assert_eq!(key.uv.len(), 64 * 24);
        assert!(near(key.rgb(8, 24), [255, 0, 0]), "{:?}", key.rgb(8, 24));
        assert!(near(key.rgb(56, 24), [0, 0, 255]), "{:?}", key.rgb(56, 24));

        let delta = decoder.decode(DELTA).unwrap().unwrap();
        assert!(
            near(delta.rgb(8, 24), [0, 255, 0]),
            "{:?}",
            delta.rgb(8, 24)
        );
        assert!(
            near(delta.rgb(56, 24), [0, 0, 255]),
            "{:?}",
            delta.rgb(56, 24)
        );
    }

    #[test]
    fn a_delta_without_its_keyframe_yields_no_frame() {
        let mut decoder = Decoder::new().unwrap();
        assert!(!matches!(decoder.decode(DELTA), Ok(Some(_))));
    }
}
