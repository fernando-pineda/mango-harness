use std::hash::{DefaultHasher, Hash, Hasher};

use rune::{El, Image, ImageError, ImageId, SurfaceFit, el, text};

use super::{demo, texts};
use crate::app::AppState;
use crate::ui::sans;

const DENSITY: f32 = 2.0;
const SMALLEST_PX: f32 = 256.0;

pub struct Held {
    image: Image,
    drawn: bool,
}

fn id(path: &str) -> ImageId {
    let mut hasher = DefaultHasher::new();
    path.hash(&mut hasher);
    let mut id = ImageId::default();
    id[..8].copy_from_slice(&hasher.finish().to_le_bytes());
    id
}

fn load(s: &AppState, path: &str, longest_side: f32) -> Image {
    let pixels = (longest_side * DENSITY)
        .max(SMALLEST_PX)
        .log2()
        .ceil()
        .exp2();
    let mut images = s.panel.images.borrow_mut();
    let held = images
        .entry((path.to_string(), pixels as u32))
        .or_insert_with(|| Held {
            image: open(s, path, pixels),
            drawn: true,
        });
    held.drawn = true;
    held.image.clone()
}

fn open(s: &AppState, path: &str, pixels: f32) -> Image {
    if let Some(bytes) = demo::capture(path) {
        let image = s.images.load(bytes);
        image.wait().ok();
        return image;
    }
    let fetch = s.client.fetcher(path);
    s.images
        .fetch_keyed_scaled(id(path), pixels, 1.0, move |max_bytes| {
            fetch(max_bytes)
                .map(Into::into)
                .map_err(|error| ImageError(error.to_string()))
        })
}

pub fn release_undrawn(s: &AppState) {
    s.panel
        .images
        .borrow_mut()
        .retain(|_, held| std::mem::take(&mut held.drawn));
}

pub fn aspect(s: &AppState, path: &str, width: f32, height: f32) -> Option<f32> {
    let [w, h] = load(s, path, width.max(height)).size()?;
    Some(h as f32 / w.max(1) as f32)
}

pub fn image(s: &AppState, path: &str, width: f32, height: f32) -> El {
    let image = load(s, path, width.max(height));
    let frame = el().size(width, height);
    if image.error().is_some() {
        return frame.center().child(
            text(texts::NO_IMAGE.get(s.lang()))
                .font(sans(10.0, 400.0, 14.0, 0.0))
                .color(s.tokens().muted),
        );
    }
    frame
        .pixels_fit(image.pixels(), SurfaceFit::Fill)
        .a11y_hidden()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEMO: &str = "demo:rls-dark";

    fn held(s: &AppState) -> usize {
        s.panel.images.borrow().len()
    }

    #[test]
    fn a_capture_is_released_one_view_after_it_was_last_drawn() {
        let s = AppState::demo();
        load(&s, DEMO, 100.0);
        release_undrawn(&s);
        assert_eq!(held(&s), 1);
        release_undrawn(&s);
        assert_eq!(held(&s), 0);
    }

    #[test]
    fn a_failed_download_starts_over_when_it_is_drawn_again() {
        let s = AppState::demo();
        let path = "/v1/agents/tito/evidence/after.png";
        assert!(load(&s, path, 100.0).wait().is_err());
        assert!(load(&s, path, 100.0).error().is_some());
        release_undrawn(&s);
        release_undrawn(&s);
        assert_eq!(held(&s), 0);
    }

    #[test]
    fn one_path_shares_a_download_until_it_needs_more_pixels() {
        let s = AppState::demo();
        for side in [106.0, 128.0, 129.0, 256.0] {
            load(&s, DEMO, side);
        }
        assert_eq!(held(&s), 2);
    }
}
