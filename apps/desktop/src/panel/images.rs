use std::hash::{DefaultHasher, Hash, Hasher};

use rune::{El, Image, ImageError, ImageId, SurfaceFit, el, text};

use super::{demo, texts};
use crate::app::AppState;
use crate::ui::{self, sans};

const DENSITY: f32 = 2.0;
const SMALLEST_PX: f32 = 256.0;
const WHOLE: u32 = 0;
const PENDING: [u32; 2] = [720, 450];

pub struct Held {
    image: Image,
    drawn: bool,
    settled: bool,
}

fn id(path: &str) -> ImageId {
    let mut hasher = DefaultHasher::new();
    path.hash(&mut hasher);
    let mut id = ImageId::default();
    id[..8].copy_from_slice(&hasher.finish().to_le_bytes());
    id
}

fn bucket(longest_side: f32) -> u32 {
    (longest_side * DENSITY)
        .max(SMALLEST_PX)
        .log2()
        .ceil()
        .exp2() as u32
}

fn load(s: &AppState, path: &str, longest_side: f32) -> Image {
    hold(s, path, bucket(longest_side))
}

fn remember_size(s: &AppState, path: &str, image: &Image) {
    if let Some(size) = image.size() {
        s.panel
            .image_sizes
            .borrow_mut()
            .insert(path.to_string(), size);
    }
}

fn hold(s: &AppState, path: &str, pixels: u32) -> Image {
    let image = {
        let mut images = s.panel.images.borrow_mut();
        let held = images
            .entry((path.to_string(), pixels))
            .or_insert_with(|| Held {
                image: open(s, path, pixels),
                drawn: true,
                settled: false,
            });
        held.drawn = true;
        held.settled = held.image.is_ready();
        held.image.clone()
    };
    remember_size(s, path, &image);
    image
}

fn best_ready_fallback(s: &AppState, path: &str, exclude_pixels: u32) -> Option<Image> {
    let mut images = s.panel.images.borrow_mut();
    let best_key = images
        .iter()
        .filter(|((p, px), held)| p == path && *px != exclude_pixels && held.image.is_ready())
        .max_by_key(|((_, px), _)| if *px == WHOLE { u32::MAX } else { *px })
        .map(|(k, _)| k.clone())?;
    let held = images.get_mut(&best_key)?;
    held.drawn = true;
    Some(held.image.clone())
}

pub fn poll(s: &AppState) -> bool {
    let mut changed = false;
    let mut sizes = Vec::new();
    {
        let mut images = s.panel.images.borrow_mut();
        for ((path, _), held) in images.iter_mut() {
            if !held.settled && held.image.is_ready() {
                held.settled = true;
                changed = true;
                if let Some(size) = held.image.size() {
                    sizes.push((path.clone(), size));
                }
            }
        }
    }
    if !sizes.is_empty() {
        let mut cache = s.panel.image_sizes.borrow_mut();
        for (path, size) in sizes {
            cache.insert(path, size);
        }
    }
    changed
}

fn open(s: &AppState, path: &str, pixels: u32) -> Image {
    if let Some(bytes) = demo::capture(path) {
        let image = s.images.load(bytes);
        image.wait().ok();
        return image;
    }
    let download = s.client.fetcher(path);
    let fetch = move |max_bytes| {
        download(max_bytes)
            .map(Into::into)
            .map_err(|error| ImageError(error.to_string()))
    };
    if pixels == WHOLE {
        s.images.fetch_keyed(id(path), fetch)
    } else {
        s.images
            .fetch_keyed_scaled(id(path), pixels as f32, 1.0, fetch)
    }
}

pub fn release_undrawn(s: &AppState) {
    s.panel
        .images
        .borrow_mut()
        .retain(|_, held| std::mem::take(&mut held.drawn));
}

pub fn known_size(s: &AppState, path: &str) -> Option<[u32; 2]> {
    if let Some(size) = s.panel.image_sizes.borrow().get(path).copied() {
        return Some(size);
    }
    let found = s
        .panel
        .images
        .borrow()
        .iter()
        .find_map(|((p, _), held)| (p == path).then(|| held.image.size()).flatten());
    if let Some(size) = found {
        s.panel
            .image_sizes
            .borrow_mut()
            .insert(path.to_string(), size);
    }
    found
}

pub fn aspect(s: &AppState, path: &str, width: f32, height: f32) -> Option<f32> {
    let [w, h] = load(s, path, width.max(height))
        .size()
        .or_else(|| known_size(s, path))?;
    Some(h as f32 / w.max(1) as f32)
}

pub fn image(s: &AppState, path: &str, width: f32, height: f32) -> El {
    let pixels = bucket(width.max(height));
    let target = hold(s, path, pixels);
    if target.is_ready() || target.error().is_some() {
        return drawn(s, &target, width, height);
    }
    if let Some(fallback) = best_ready_fallback(s, path, pixels) {
        return drawn(s, &fallback, width, height);
    }
    drawn(s, &target, width, height)
}

pub fn whole(s: &AppState, path: &str) -> El {
    let image = hold(s, path, WHOLE);
    let [width, height] = image.size().unwrap_or(PENDING);
    drawn(s, &image, width as f32, height as f32)
}

pub fn whole_fitted(
    s: &AppState,
    path: &str,
    hint_size: Option<[u32; 2]>,
    max_w: f32,
    max_h: f32,
    zoom: f32,
) -> (El, [f32; 2]) {
    let image = hold(s, path, WHOLE);
    let shown = if image.is_ready() || image.error().is_some() {
        image
    } else {
        best_ready_fallback(s, path, WHOLE).unwrap_or(image)
    };
    let [nat_w, nat_h] = shown
        .size()
        .or_else(|| known_size(s, path))
        .or(hint_size)
        .unwrap_or(PENDING);
    let (nw, nh) = (nat_w.max(1) as f32, nat_h.max(1) as f32);
    let fit = (max_w.max(64.0) / nw).min(max_h.max(64.0) / nh).min(1.0);
    let w = (nw * fit * zoom).round();
    let h = (nh * fit * zoom).round();
    (drawn(s, &shown, w, h), [w, h])
}

fn drawn(s: &AppState, image: &Image, width: f32, height: f32) -> El {
    let frame = el().size(width, height);
    if image.error().is_some() {
        return frame.center().child(
            text(texts::NO_IMAGE.get(s.lang()))
                .font(sans(10.0, 400.0, 14.0, 0.0))
                .color(s.tokens().muted),
        );
    }
    if !image.is_ready() {
        return frame.child(ui::skeleton(&s.tokens()).size(width, height));
    }
    frame
        .pixels_fit(image.pixels(), SurfaceFit::Fill)
        .a11y_hidden()
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use rune::Env;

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
    fn the_view_is_drawn_again_when_a_download_ends() {
        let env = Env::new(true, 1.0);
        let mut state = AppState::demo();
        state.edit_offline(|w| {
            if let Some(tito) = w.agents.agents.iter_mut().find(|a| a.id == "tito") {
                tito.archived = false;
                tito.recovered = true;
            }
        });
        state.nav.bots_v2 = false;
        state.nav.panel_open = true;
        let mut rt = crate::app_with(state).headless_runtime((1440.0, 900.0), env);
        rt.frame(0.0);
        rt.click("agent-row-tito");
        rt.frame(1.0);
        let (finish, finished) = channel::<()>();
        let slow = rt.state.images.fetch_keyed(id("slow"), move |_| {
            finished.recv().ok();
            Ok(vec![0u8].into())
        });
        rt.state.panel.images.borrow_mut().insert(
            ("slow".into(), 256),
            Held {
                image: slow.clone(),
                drawn: true,
                settled: false,
            },
        );
        rt.frame(0.0);
        assert!(!poll(&rt.state));
        finish.send(()).unwrap();
        let _ = slow.wait();
        assert!(poll(&rt.state) || slow.error().is_some());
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
