use std::cell::Cell;

use rune::TextStyle;

thread_local! {
    static FONT_SCALE: Cell<f32> = const { Cell::new(1.0) };
}

pub fn font_scale() -> f32 {
    FONT_SCALE.get()
}

pub fn set_font_scale(scale: f32) {
    let clean = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    FONT_SCALE.set(clean);
}

struct ScaleGuard(f32);

impl Drop for ScaleGuard {
    fn drop(&mut self) {
        FONT_SCALE.set(self.0);
    }
}

pub fn with_font_scale<R>(scale: f32, f: impl FnOnce() -> R) -> R {
    let prev = font_scale();
    set_font_scale(scale);
    let _guard = ScaleGuard(prev);
    f()
}

pub fn scale_pt(points: f32) -> f32 {
    let scale = font_scale();
    if scale == 1.0 { points } else { points * scale }
}

pub fn sans(size: f32, weight: f32, line_height: f32, tracking_em: f32) -> TextStyle {
    let scale = font_scale();
    let (size, line_height) = if scale == 1.0 {
        (size, line_height)
    } else {
        (size * scale, line_height * scale)
    };
    TextStyle::new(size, weight)
        .lh(line_height)
        .tracking(size * tracking_em)
}

pub fn mono(size: f32, weight: f32, line_height: f32, tracking_em: f32) -> TextStyle {
    sans(size, weight, line_height, tracking_em).mono()
}

macro_rules! type_scale {
    ($($name:ident = $size:literal / $line_height:literal, $tracking:literal, $weight:literal;)*) => {
        $(pub fn $name() -> TextStyle {
            let scale = font_scale();
            if scale == 1.0 {
                TextStyle::new($size, $weight)
                    .lh($line_height)
                    .tracking($tracking)
            } else {
                TextStyle::new($size * scale, $weight)
                    .lh($line_height * scale)
                    .tracking($tracking * scale)
            }
        })*
    };
}

type_scale! {
    title_1_medium = 24.0 / 34.0, 0.0, 500.0;
    title_2_medium = 20.0 / 26.0, 0.0, 500.0;
    title_3_medium = 18.0 / 26.0, 0.0, 500.0;
    headline_medium = 16.0 / 22.0, 0.0, 500.0;
    body_regular = 14.0 / 20.0, 0.0, 400.0;
    body_medium = 14.0 / 20.0, 0.0, 500.0;
    body_2_regular = 13.0 / 18.0, 0.0, 400.0;
    body_2_medium = 13.0 / 18.0, 0.0, 500.0;
    caption_1_regular = 12.0 / 16.0, 0.15, 400.0;
    caption_1_medium = 12.0 / 16.0, 0.15, 500.0;
    caption_1_semibold = 12.0 / 16.0, 0.15, 600.0;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_scale_scales_only_typography_metrics_and_restores_on_exit() {
        let base_body = with_font_scale(1.0, body_regular);
        let scaled_body = with_font_scale(1.5, body_regular);
        assert_eq!(base_body.size, 14.0);
        assert_eq!(base_body.line_height, 20.0);
        assert_eq!(scaled_body.size, 21.0);
        assert_eq!(scaled_body.line_height, 30.0);
        assert_eq!(scaled_body.weight, base_body.weight);
        assert_eq!(font_scale(), 1.0);

        let base_cap = with_font_scale(1.0, caption_1_medium);
        let scaled_cap = with_font_scale(1.5, caption_1_medium);
        assert!((scaled_cap.tracking - base_cap.tracking * 1.5).abs() < 1e-6);

        let scaled_mono = with_font_scale(1.2, || mono(12.5, 400.0, 20.0, 0.02));
        assert!((scaled_mono.size - 15.0).abs() < 1e-5);
        assert!((scaled_mono.line_height - 24.0).abs() < 1e-5);
        assert!((scaled_mono.tracking - 15.0 * 0.02).abs() < 1e-5);
    }
}
