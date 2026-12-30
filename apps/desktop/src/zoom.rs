use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use rune::{Key, KeyEvent, PhysicalKeyCode, Tx};
use serde::{Deserialize, Serialize};

pub const DEFAULT_PCT: u16 = 100;
pub const MIN_PCT: u16 = 80;
pub const MAX_PCT: u16 = 200;
pub const STEPS: &[u16] = &[80, 90, 100, 110, 120, 130, 140, 150, 175, 200];

const FLASH_SECS: f64 = 1.8;
const PREFS_FILE: &str = "prefs.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoomAction {
    In,
    Out,
    Reset,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct DesktopPrefs {
    font_zoom_pct: Option<u16>,
}

#[derive(Clone, Debug)]
pub struct ZoomState {
    pub pct: u16,
    pub popover_open: bool,
    pub flash_until: Option<f64>,
    prefs_path: Option<PathBuf>,
    last_clock: f64,
}

impl Default for ZoomState {
    fn default() -> Self {
        Self {
            pct: DEFAULT_PCT,
            popover_open: false,
            flash_until: None,
            prefs_path: None,
            last_clock: 0.0,
        }
    }
}

impl ZoomState {
    pub fn live() -> Self {
        match default_prefs_path() {
            Some(path) => Self::from_path(path),
            None => Self::default(),
        }
    }

    pub fn from_path(path: PathBuf) -> Self {
        let pct = load_pct(&path);
        Self {
            pct,
            prefs_path: Some(path),
            ..Self::default()
        }
    }

    #[cfg(test)]
    pub fn set_prefs_path(&mut self, path: Option<PathBuf>) {
        self.prefs_path = path;
    }

    pub fn scale(&self) -> f32 {
        scale_for_pct(self.pct)
    }

    pub fn can_zoom_in(&self) -> bool {
        self.pct < MAX_PCT
    }

    pub fn can_zoom_out(&self) -> bool {
        self.pct > MIN_PCT
    }

    pub fn chip_visible(&self) -> bool {
        self.pct != DEFAULT_PCT || self.popover_open || self.flash_until.is_some()
    }

    pub fn set_pct(&mut self, pct: u16, flash: bool, tx: Option<&mut Tx>) -> bool {
        let next = clamp_pct(pct);
        if flash && let Some(tx) = tx {
            let until = self.last_clock + FLASH_SECS;
            self.flash_until = Some(until);
            tx.wake_at(until);
        }
        if self.pct == next {
            return false;
        }
        self.pct = next;
        if let Some(path) = &self.prefs_path {
            let _ = save_pct(path, next);
        }
        true
    }

    pub fn zoom_in(&mut self, flash: bool, tx: Option<&mut Tx>) -> bool {
        let next = step_in(self.pct);
        self.set_pct(next, flash, tx)
    }

    pub fn zoom_out(&mut self, flash: bool, tx: Option<&mut Tx>) -> bool {
        let next = step_out(self.pct);
        self.set_pct(next, flash, tx)
    }

    pub fn reset(&mut self, flash: bool, tx: Option<&mut Tx>) -> bool {
        self.set_pct(DEFAULT_PCT, flash, tx)
    }

    pub fn poll(&mut self, clock: f64, tx: &mut Tx) -> bool {
        self.last_clock = clock;
        let Some(until) = self.flash_until else {
            return false;
        };
        if clock >= until {
            self.flash_until = None;
            true
        } else {
            tx.wake_at(until);
            false
        }
    }
}

pub fn scale_for_pct(pct: u16) -> f32 {
    if pct == DEFAULT_PCT {
        1.0
    } else {
        pct as f32 / 100.0
    }
}

pub fn clamp_pct(pct: u16) -> u16 {
    let bounded = pct.clamp(MIN_PCT, MAX_PCT);
    *STEPS
        .iter()
        .min_by_key(|&&step| step.abs_diff(bounded))
        .unwrap_or(&DEFAULT_PCT)
}

pub fn step_in(pct: u16) -> u16 {
    let current = clamp_pct(pct);
    STEPS
        .iter()
        .copied()
        .find(|&step| step > current)
        .unwrap_or(MAX_PCT)
}

pub fn step_out(pct: u16) -> u16 {
    let current = clamp_pct(pct);
    STEPS
        .iter()
        .rev()
        .copied()
        .find(|&step| step < current)
        .unwrap_or(MIN_PCT)
}

pub fn default_prefs_path() -> Option<PathBuf> {
    std::env::home_dir().map(|home| home.join(".config/mango-harness").join(PREFS_FILE))
}

pub fn load_pct(path: &Path) -> u16 {
    let Ok(raw) = fs::read_to_string(path) else {
        return DEFAULT_PCT;
    };
    let Ok(prefs) = serde_json::from_str::<DesktopPrefs>(&raw) else {
        return DEFAULT_PCT;
    };
    prefs.font_zoom_pct.map_or(DEFAULT_PCT, clamp_pct)
}

pub fn save_pct(path: &Path, pct: u16) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let staged = path.with_extension("staged");
    let body = serde_json::to_vec(&DesktopPrefs {
        font_zoom_pct: Some(clamp_pct(pct)),
    })
    .map_err(io::Error::other)?;
    let mut opts = OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(&staged)?;
    file.write_all(&body)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&staged, path)
}

pub fn match_shortcut(ev: &KeyEvent, tx: &Tx) -> Option<ZoomAction> {
    if !ev.mods.cmd || ev.mods.alt {
        return None;
    }
    let ext = tx.key_modifier_state();
    if ext.hyper() || ext.xkb_meta() {
        return None;
    }
    if tx.key_platform().mac() {
        if ev.mods.ctrl {
            return None;
        }
    } else if ev.mods.logo {
        return None;
    }

    let phys = tx.physical_key();
    let is_in = matches!(ev.key, Key::Command('+' | '='))
        || matches!(&ev.key, Key::Text(s) if s == "+" || s == "=")
        || matches!(
            phys,
            Some(PhysicalKeyCode::NumpadAdd | PhysicalKeyCode::NumpadEqual)
        );
    if is_in {
        return Some(ZoomAction::In);
    }

    let is_out = matches!(ev.key, Key::Command('-' | '_'))
        || matches!(&ev.key, Key::Text(s) if s == "-" || s == "_")
        || matches!(phys, Some(PhysicalKeyCode::NumpadSubtract));
    if is_out {
        return Some(ZoomAction::Out);
    }

    let is_reset_char = !ev.mods.shift
        && (matches!(ev.key, Key::Command('0')) || matches!(&ev.key, Key::Text(s) if s == "0"));
    let is_reset_numpad = matches!(phys, Some(PhysicalKeyCode::Numpad0)) && ev.key != Key::Insert;
    if (is_reset_char || is_reset_numpad) && !tx.key_repeat() {
        return Some(ZoomAction::Reset);
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_and_step_stay_within_bounds_without_drift() {
        assert_eq!(clamp_pct(0), MIN_PCT);
        assert_eq!(clamp_pct(80), 80);
        assert_eq!(clamp_pct(100), 100);
        assert_eq!(clamp_pct(124), 120);
        assert_eq!(clamp_pct(126), 130);
        assert_eq!(clamp_pct(999), MAX_PCT);

        let mut pct = DEFAULT_PCT;
        for &expected in &[110, 120, 130, 140, 150, 175, 200, 200] {
            pct = step_in(pct);
            assert_eq!(pct, expected);
        }
        for &expected in &[175, 150, 140, 130, 120, 110, 100, 90, 80, 80] {
            pct = step_out(pct);
            assert_eq!(pct, expected);
        }
        assert_eq!(scale_for_pct(100), 1.0);
        assert!((scale_for_pct(130) - 1.3).abs() < 1e-6);
    }

    #[test]
    fn persistence_round_trips_clamps_and_handles_missing_or_corrupt_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("prefs.json");
        assert_eq!(load_pct(&path), DEFAULT_PCT);

        save_pct(&path, 130).unwrap();
        assert_eq!(load_pct(&path), 130);

        let mut state = ZoomState::from_path(path.clone());
        assert_eq!(state.pct, 130);
        assert!(state.zoom_in(false, None));
        assert_eq!(state.pct, 140);
        assert_eq!(load_pct(&path), 140);

        assert!(state.reset(false, None));
        assert_eq!(load_pct(&path), 100);

        fs::write(&path, "{not valid json").unwrap();
        assert_eq!(load_pct(&path), DEFAULT_PCT);

        fs::write(&path, r#"{"font_zoom_pct": 999, "future": true}"#).unwrap();
        assert_eq!(load_pct(&path), MAX_PCT);

        fs::write(&path, r#"{"font_zoom_pct": 10}"#).unwrap();
        assert_eq!(load_pct(&path), MIN_PCT);
    }

    fn cmd_key(ch: char) -> KeyEvent {
        KeyEvent {
            key: Key::Command(ch),
            mods: rune::Mods {
                cmd: true,
                ..rune::Mods::default()
            },
        }
    }

    fn element_by_key(
        rt: &rune::Runtime<crate::app::AppState>,
        key: &str,
    ) -> Option<rune::ElementInfo> {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
    }

    #[test]
    fn shortcuts_chip_popover_and_flash_work_in_en_and_es() {
        for (lang, expected_110, expected_out, expected_in, expected_reset) in [
            (
                mh_i18n::Lang::En,
                "Text size: 110%",
                "Smaller text",
                "Larger text",
                "Reset to 100%",
            ),
            (
                mh_i18n::Lang::Es,
                "Tamaño de texto: 110%",
                "Texto más pequeño",
                "Texto más grande",
                "Restablecer al 100%",
            ),
        ] {
            let mut state = crate::app::AppState::demo_in(lang);
            state.nav.bots_v2 = true;
            state.demo_fullscreen = Some(false);
            let mut rt =
                crate::app_with(state).headless_runtime((1440.0, 900.0), rune::Env::new(true, 1.0));
            rt.frame(0.0);

            // Hidden at resting 100%, zero duplicate keys.
            assert!(rt.find("topbar-zoom").is_none(), "lang={lang:?}");
            assert!(rt.duplicate_keys().is_empty(), "lang={lang:?}");

            // Cmd/Ctrl + '=' zooms in to 110% and displays localized chip inside the 36px topbar.
            rt.key(cmd_key('='));
            rt.frame(0.0);
            assert_eq!(rt.state.font_zoom_pct(), 110);
            let chip = element_by_key(&rt, "topbar-zoom").expect("zoom chip visible at 110%");
            assert_eq!(chip.label.as_deref(), Some(expected_110));
            assert!(chip.rect[1] >= 0.0 && chip.rect[1] + chip.rect[3] <= crate::theme::CHROME_H);

            // Open popover via click and check localized controls.
            rt.click("topbar-zoom");
            rt.frame(0.0);
            assert!(rt.state.zoom.popover_open);
            assert_eq!(
                element_by_key(&rt, "zoom-out").and_then(|e| e.label),
                Some(expected_out.into())
            );
            assert_eq!(
                element_by_key(&rt, "zoom-in").and_then(|e| e.label),
                Some(expected_in.into())
            );
            assert_eq!(
                element_by_key(&rt, "zoom-reset").and_then(|e| e.label),
                Some(expected_reset.into())
            );
            assert!(rt.duplicate_keys().is_empty());

            // Click + to 120%, then - back to 110%, then reset to 100%.
            rt.click("zoom-in");
            rt.frame(0.0);
            assert_eq!(rt.state.font_zoom_pct(), 120);

            rt.click("zoom-out");
            rt.frame(0.0);
            assert_eq!(rt.state.font_zoom_pct(), 110);

            rt.click("zoom-reset");
            rt.frame(0.0);
            assert_eq!(rt.state.font_zoom_pct(), 100);

            // Close popover via toggle click; chip stays visible briefly for flash, then hides cleanly.
            rt.click("topbar-zoom");
            rt.frame(0.0);
            assert!(!rt.state.zoom.popover_open);
            assert!(rt.find("topbar-zoom").is_some());

            rt.frame(FLASH_SECS + 0.2);
            assert!(rt.state.zoom.flash_until.is_none());
            assert!(rt.find("topbar-zoom").is_none());
        }
    }

    #[test]
    fn zoom_scales_only_fonts_not_icons_or_chrome_geometry() {
        let mut state = crate::app::AppState::demo();
        state.nav.bots_v2 = true;
        state.demo_fullscreen = Some(false);
        let mut rt =
            crate::app_with(state).headless_runtime((1440.0, 900.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);

        let icon_100 = element_by_key(&rt, "topbar-app-icon")
            .expect("app icon")
            .rect;
        let sidebar_100 = element_by_key(&rt, "bots-v2-sidebar")
            .expect("sidebar")
            .rect;
        let topbar_100 = element_by_key(&rt, "topbar").expect("topbar").rect;
        let prose_100 = element_by_key(&rt, "agent-msg-sol-m1")
            .expect("bot prose message row")
            .rect;

        rt.update(|s, _| {
            s.zoom.set_pct(150, false, None);
        });
        rt.frame(0.0);

        let icon_150 = element_by_key(&rt, "topbar-app-icon")
            .expect("app icon")
            .rect;
        let sidebar_150 = element_by_key(&rt, "bots-v2-sidebar")
            .expect("sidebar")
            .rect;
        let topbar_150 = element_by_key(&rt, "topbar").expect("topbar").rect;
        let prose_150 = element_by_key(&rt, "agent-msg-sol-m1")
            .expect("bot prose message row")
            .rect;

        // Icons, sidebar card width, and 36px topbar stay unscaled.
        assert_eq!(icon_100[2], icon_150[2]);
        assert_eq!(icon_100[3], icon_150[3]);
        assert_eq!(sidebar_100[2], sidebar_150[2]);
        assert_eq!(topbar_100[3], topbar_150[3]);
        // Prose markdown message row height grows when font size increases to 150%.
        assert!(
            prose_150[3] > prose_100[3],
            "expected zoomed message row height {} > {}",
            prose_150[3],
            prose_100[3]
        );
        assert!(rt.duplicate_keys().is_empty());
    }

    #[test]
    fn zoom_works_with_composer_focused_and_respects_journeys_preview() {
        let mut state = crate::app::AppState::demo();
        state.nav.bots_v2 = true;
        let mut rt =
            crate::app_with(state).headless_runtime((1440.0, 900.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);

        // Focus bot composer and trigger zoom shortcut: zoom changes and composer stays clean.
        rt.click(crate::panel::drawer::COMPOSER_KEY);
        rt.frame(0.0);
        rt.key(cmd_key('+'));
        rt.frame(0.0);
        assert_eq!(rt.state.font_zoom_pct(), 110);
        assert!(rt.state.panel.agent_composer("bot-sol").text.is_empty());

        // With Journeys screen preview open, Cmd/Ctrl +/+/- zooms preview, not desktop fonts.
        rt.update(|s, _| {
            s.journeys.open_preview_for_test("screen-1");
        });
        rt.frame(0.0);
        rt.key(cmd_key('='));
        rt.frame(0.0);
        assert_eq!(rt.state.font_zoom_pct(), 110);
        assert!(rt.state.journeys.preview_zoom_for_test() > 1.0);

        rt.key(cmd_key('0'));
        rt.frame(0.0);
        assert_eq!(rt.state.font_zoom_pct(), 110);
        assert!((rt.state.journeys.preview_zoom_for_test() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn fullscreen_and_legacy_zoom_chip_never_overlap_chrome() {
        // Fullscreen bots_v2: chip sits in header left slot and keeps center pill centered.
        let mut state = crate::app::AppState::demo();
        state.nav.bots_v2 = true;
        state.demo_fullscreen = Some(true);
        state.zoom.set_pct(130, false, None);
        let mut rt =
            crate::app_with(state).headless_runtime((1440.0, 900.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);

        let chip = element_by_key(&rt, "topbar-zoom").expect("fullscreen zoom chip");
        let pill = element_by_key(&rt, "bots-v2-head-pill").expect("center pill");
        let header = element_by_key(&rt, "bots-v2-header").expect("header");
        let header_center = header.rect[0] + header.rect[2] * 0.5;
        let pill_center = pill.rect[0] + pill.rect[2] * 0.5;
        assert!(
            (pill_center - header_center).abs() <= 1.5,
            "pill center {pill_center} drifted from header center {header_center}"
        );
        assert!(chip.rect[0] + chip.rect[2] <= pill.rect[0]);
        assert!(rt.duplicate_keys().is_empty());

        // Legacy mode: chip sits to the left of usage-halos without breaking topbar order.
        let mut legacy = crate::app::AppState::demo();
        legacy.nav.bots_v2 = false;
        legacy.demo_fullscreen = Some(false);
        legacy.zoom.set_pct(120, false, None);
        let mut rt =
            crate::app_with(legacy).headless_runtime((1440.0, 900.0), rune::Env::new(true, 1.0));
        rt.frame(0.0);
        let chip = element_by_key(&rt, "topbar-zoom").expect("legacy zoom chip");
        let halos = element_by_key(&rt, "usage-halos").expect("usage halos");
        assert!(chip.rect[0] + chip.rect[2] <= halos.rect[0]);
        assert!(rt.duplicate_keys().is_empty());
    }
}
