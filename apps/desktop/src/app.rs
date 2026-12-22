use std::cell::Cell;
use std::sync::Arc;

use mh_client::{Client, Config, ConfigError, Failure};
use mh_i18n::Lang;
use mh_protocol::envelope::ClientKind;
use mh_protocol::settings::Theme;
use mh_protocol::{AgentId, UnixMs};
use rune::{Cx, El, ImageCache, LocalTime, Tx, Waker, col, el, row};

use crate::{journeys, live, panel, settings, shell, theme, ui};

const TOAST_SECS: f64 = 2.4;
const MINUTE_MS: i64 = 60_000;
const CONNECT_GRACE_SECS: f64 = 1.0;
const CONFIG_RETRY_SECS: f64 = 2.0;
const MAX_TOAST_CHARS: usize = 200;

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

type LoadConfig = fn() -> Result<Config, ConfigError>;

pub struct AppState {
    pub client: Client,
    load_config: Option<LoadConfig>,
    waker: Option<Waker>,
    retry_at: f64,
    focused: bool,
    visible: bool,
    pub ready: bool,
    pub startup_notice: Option<String>,
    pub images: ImageCache,
    pub frozen_now: Option<UnixMs>,
    pub toast: Option<Toast>,
    pub gallery: ui::gallery::Gallery,
    system_dark: Cell<bool>,
    pub nav: Nav,
    pub live: live::LiveState,
    pub shell: shell::ShellState,
    pub panel: panel::PanelState,
    pub journeys: journeys::JourneysState,
    pub settings: settings::SettingsState,
}

impl AppState {
    pub fn demo() -> Self {
        Self::demo_in(Lang::default())
    }

    pub fn demo_in(lang: Lang) -> Self {
        Self::with(mh_fixtures::demo_in(lang))
    }

    pub fn live() -> Self {
        Self::loading(|| Config::load(ClientKind::Desktop))
    }

    pub fn loading(load: LoadConfig) -> Self {
        Self {
            load_config: Some(load),
            ready: false,
            frozen_now: None,
            ..Self::with(mh_protocol::WorkspaceState::default())
        }
    }

    pub fn with(state: mh_protocol::WorkspaceState) -> Self {
        Self {
            client: Client::offline(state),
            load_config: None,
            waker: None,
            retry_at: 0.0,
            focused: false,
            visible: true,
            ready: true,
            startup_notice: None,
            images: ImageCache::new(Arc::new(|| {})),
            frozen_now: Some(mh_fixtures::NOW_MS),
            toast: None,
            gallery: ui::gallery::Gallery::default(),
            system_dark: Cell::new(true),
            nav: Nav::default(),
            live: live::LiveState::default(),
            shell: shell::ShellState::default(),
            panel: panel::PanelState::default(),
            journeys: journeys::JourneysState::default(),
            settings: settings::SettingsState::default(),
        }
    }

    pub fn tokens(&self) -> theme::Tokens {
        theme::Tokens {
            lang: self.lang(),
            ..theme::tokens(self.dark())
        }
    }

    pub fn look(&self) -> shell::Look {
        if self.ready {
            shell::Look::from(&self.client.state().settings.general)
        } else {
            self.shell.last_look.look
        }
    }

    pub fn lang(&self) -> Lang {
        self.look().lang
    }

    pub fn dark(&self) -> bool {
        match self.look().theme {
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

    fn in_use(&self) -> bool {
        self.focused && self.visible
    }

    pub fn accepts_commands(&self) -> bool {
        self.ready || self.client.endpoint().is_some()
    }

    pub fn disconnected(&self) -> bool {
        self.ready && self.client.endpoint().is_some() && !self.client.online()
    }

    pub fn edit_offline(&mut self, edit: impl FnOnce(&mut mh_protocol::WorkspaceState)) {
        let mut state = self.client.state().clone();
        edit(&mut state);
        self.client = Client::offline(state);
    }

    pub fn notify(&mut self, text: impl Into<String>, tx: &mut Tx) {
        let until = tx.clock() + TOAST_SECS;
        let text: String = text.into();
        self.toast = Some(Toast {
            text: text
                .lines()
                .next()
                .unwrap_or_default()
                .chars()
                .take(MAX_TOAST_CHARS)
                .collect(),
            until,
        });
        tx.wake_at(until);
    }
}

pub fn setup(s: &mut AppState, waker: Waker) {
    s.live.set_waker(waker.clone());
    settings::setup(s, waker.clone());
    s.images = ImageCache::new(waker.clone());
    s.waker = Some(waker);
}

pub fn focus_changed(s: &mut AppState, focused: bool, _: &mut Tx) {
    s.focused = focused;
    s.client.set_active(s.in_use());
}

pub fn visibility_changed(s: &mut AppState, visible: bool, _: &mut Tx) {
    s.visible = visible;
    s.client.set_active(s.in_use());
}

fn connect(s: &mut AppState, load: LoadConfig, clock: f64, tx: &mut Tx) -> bool {
    let Some(waker) = s.waker.clone().filter(|_| clock >= s.retry_at) else {
        return false;
    };
    match load() {
        Ok(config) => {
            let folder = config.outbox.clone();
            s.client = Client::connect(config, waker);
            s.client.set_active(s.in_use());
            if let Some(folder) = folder {
                shell::open(s, &folder, tx);
            }
            s.startup_notice = None;
            true
        }
        Err(error) => {
            s.retry_at = clock + CONFIG_RETRY_SECS;
            tx.wake_at(s.retry_at);
            let notice = Some(shell::texts::unreadable_config(
                s.lang(),
                &error.to_string(),
            ));
            let changed = s.startup_notice != notice;
            s.startup_notice = notice;
            changed
        }
    }
}

fn follow_startup(s: &mut AppState, clock: f64, tx: &mut Tx) -> bool {
    if s.ready {
        return false;
    }
    if s.client.online() {
        s.ready = true;
        s.startup_notice = None;
        return true;
    }
    if let Some(load) = s.load_config.filter(|_| s.client.endpoint().is_none()) {
        return connect(s, load, clock, tx);
    }
    if s.startup_notice.is_some() {
        return false;
    }
    if clock < CONNECT_GRACE_SECS {
        tx.wake_at(CONNECT_GRACE_SECS);
        return false;
    }
    s.startup_notice = Some(shell::texts::CONNECTING.get(s.lang()).into());
    true
}

pub fn report_failure(s: &mut AppState, failure: Failure, tx: &mut Tx) {
    s.notify(shell::texts::failed(s.lang(), &failure.error), tx);
    settings::restore(s, &failure.command);
    panel::restore(s, &failure.command);
    journeys::restore(s, &failure.command);
    shell::restore(s, failure.command);
}

pub fn poll(s: &mut AppState, clock: f64, tx: &mut Tx) -> bool {
    let revision = s.client.revision();
    let events = s.client.poll();
    settings::poll(s, &events);
    let mut changed = s.client.revision() != revision;
    for failure in s.client.take_failures() {
        report_failure(s, failure, tx);
        changed = true;
    }
    changed |= follow_startup(s, clock, tx);
    changed |= shell::poll(s, tx);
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
    if let Some(page) = s.gallery.page {
        return ui::gallery::view(s, &t, page);
    }
    let mut body = row().w_full().grow(1.0).min_h(0.0).child(
        col()
            .grow(64.0)
            .min_w(0.0)
            .h_full()
            .child(panel::behind_journeys(s, shell::chat_column(s, cx))),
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
    fn a_missing_config_is_shown_and_retried() {
        thread_local!(static TRIES: Cell<u32> = const { Cell::new(0) });
        let mut state = AppState::demo();
        state.ready = false;
        state.load_config = Some(|| {
            TRIES.set(TRIES.get() + 1);
            Err(ConfigError::NoHome)
        });
        let mut rt = crate::app_with(state).headless_runtime((400.0, 300.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let notice = "The configuration could not be read: HOME is not set";
        assert_eq!(rt.state.startup_notice.as_deref(), Some(notice));
        rt.frame(1.0);
        assert_eq!(TRIES.get(), 1);
        rt.frame(1.0);
        assert_eq!(TRIES.get(), 2);
    }

    #[test]
    fn the_client_is_in_use_only_while_focused_and_visible() {
        let mut rt =
            crate::app_with(AppState::demo()).headless_runtime((400.0, 300.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.window_focus(true);
        rt.frame(0.0);
        assert!(rt.state.in_use());
        rt.update(|s, tx| visibility_changed(s, false, tx));
        assert!(!rt.state.in_use());
        rt.update(|s, tx| visibility_changed(s, true, tx));
        rt.window_focus(false);
        rt.frame(0.0);
        assert!(!rt.state.in_use());
    }

    #[test]
    fn a_long_error_fits_one_toast_line() {
        let mut rt = runtime(Some(5));
        rt.update(|s, tx| s.notify("a".repeat(500) + "\nb", tx));
        let shown = rt.state.toast.as_ref().map(|t| t.text.len());
        assert_eq!(shown, Some(MAX_TOAST_CHARS));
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
