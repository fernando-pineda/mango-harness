use std::cell::Cell;
use std::sync::Arc;

use mh_client::Client;
use mh_protocol::settings::Theme;
use mh_protocol::{AgentId, UnixMs};
use rune::{Cx, El, ImageCache, LocalTime, Tx, Waker, col, el, row};

use crate::{journeys, panel, settings, shell, theme, ui};

const TOAST_SECS: f64 = 2.4;
const MINUTE_MS: i64 = 60_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsSection {
    #[default]
    General,
    Chief,
    Projects,
    Rules,
    Providers,
    Connectors,
    BrowserSession,
    Shortcuts,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Drawer {
    Inspector(AgentId),
    RequestChanges(AgentId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JourneysView {
    List,
    Viewer(String),
}

#[derive(Clone, Debug)]
pub struct Nav {
    pub panel_open: bool,
    pub settings: Option<SettingsSection>,
    pub drawer: Option<Drawer>,
    pub browser: Option<AgentId>,
    pub journeys: Option<JourneysView>,
}

impl Default for Nav {
    fn default() -> Self {
        Self {
            panel_open: true,
            settings: None,
            drawer: None,
            browser: None,
            journeys: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub text: String,
    until: f64,
}

pub struct AppState {
    pub client: Client,
    pub images: ImageCache,
    pub frozen_now: Option<UnixMs>,
    pub toast: Option<Toast>,
    system_dark: Cell<bool>,
    pub nav: Nav,
    pub shell: shell::ShellState,
    pub panel: panel::PanelState,
    pub journeys: journeys::JourneysState,
    pub settings: settings::SettingsState,
}

impl AppState {
    pub fn demo() -> Self {
        Self::with(mh_fixtures::demo())
    }

    pub fn with(state: mh_protocol::WorkspaceState) -> Self {
        Self {
            client: Client::offline(state),
            images: ImageCache::new(Arc::new(|| {})),
            frozen_now: Some(mh_fixtures::NOW_MS),
            toast: None,
            system_dark: Cell::new(true),
            nav: Nav::default(),
            shell: shell::ShellState::default(),
            panel: panel::PanelState::default(),
            journeys: journeys::JourneysState::default(),
            settings: settings::SettingsState::default(),
        }
    }

    pub fn tokens(&self) -> theme::Tokens {
        theme::tokens(self.dark())
    }

    pub fn dark(&self) -> bool {
        match self.client.state().settings.general.theme {
            Theme::Dark => true,
            Theme::Light => false,
            Theme::System => self.system_dark.get(),
        }
    }

    pub fn now_ms(&self, cx: &Cx<AppState>) -> UnixMs {
        self.frozen_now.unwrap_or_else(|| {
            let now = cx.unix_ms();
            cx.wake_at_unix((now.div_euclid(MINUTE_MS) + 1) * MINUTE_MS);
            now
        })
    }

    pub fn local_time(&self, at: UnixMs) -> LocalTime {
        match self.frozen_now {
            Some(_) => LocalTime::at_offset(at, 0),
            None => LocalTime::at(at),
        }
    }

    pub fn notify(&mut self, text: impl Into<String>, tx: &mut Tx) {
        let until = tx.clock() + TOAST_SECS;
        self.toast = Some(Toast {
            text: text.into(),
            until,
        });
        tx.wake_at(until);
    }
}

pub fn setup(s: &mut AppState, waker: Waker) {
    s.images = ImageCache::new(waker);
}

pub fn poll(s: &mut AppState, clock: f64, tx: &mut Tx) -> bool {
    let before = s.client.revision();
    s.client.poll();
    settings::report_failures(s, tx);
    let mut changed = s.client.revision() != before;
    if s.toast.as_ref().is_some_and(|t| clock >= t.until) {
        s.toast = None;
        changed = true;
    }
    changed
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    s.system_dark.set(cx.system_dark());
    let t = s.tokens();
    cx.help_look(ui::tooltip_look(&t, s.dark()));
    cx.press_on_return();
    let mut body = row().w_full().grow(1.0).min_h(0.0).child(
        col()
            .grow(64.0)
            .min_w(0.0)
            .h_full()
            .child(shell::chat_column(s, cx)),
    );
    if s.nav.panel_open {
        body = body.child(
            col()
                .grow(36.0)
                .min_w(0.0)
                .h_full()
                .child(panel::view(s, cx)),
        );
    }
    let mut root = col()
        .w_full()
        .h_full()
        .fill(t.canvas)
        .pt(theme::TOPBAR_H)
        .child(shell::topbar(s, cx).paint_order(1))
        .child(body)
        .child(panel::overlays(s, cx))
        .child(journeys::view(s, cx))
        .child(settings::view(s, cx))
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .overlay_target(ui::POPOVERS)
                .paint_order(1),
        );
    if let Some(toast) = &s.toast {
        root = root.child(
            el().pin(Some(0.0), Some(theme::TOPBAR_H + 16.0), Some(0.0), None)
                .justify_center()
                .paint_order(1)
                .child(ui::toast(&t, toast.text.clone())),
        );
    }
    root
}
#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use rune::{Env, Runtime};

    use super::*;

    fn clock(s: &AppState, cx: &mut Cx<AppState>) -> El {
        el().role("status").label(s.now_ms(cx).to_string())
    }

    fn runtime(frozen_now: Option<UnixMs>) -> Runtime<AppState> {
        let state = AppState {
            frozen_now,
            ..AppState::demo()
        };
        let mut rt = Runtime::new(state, clock, (100.0, 100.0), Env::new(true, 1.0));
        rt.set_wall_time(SystemTime::UNIX_EPOCH + Duration::from_secs(90));
        rt.frame(0.0);
        rt
    }

    #[test]
    fn scenes_freeze_the_time() {
        let mut rt = runtime(Some(5));
        rt.frame(60.0);
        assert!(rt.find_by_role("status", "5").is_ok());
    }

    #[test]
    fn a_live_client_follows_the_wall_clock_every_minute() {
        let mut rt = runtime(None);
        assert!(rt.find_by_role("status", "90000").is_ok());
        rt.frame(30.0);
        assert!(rt.find_by_role("status", "120000").is_ok());
    }
}
