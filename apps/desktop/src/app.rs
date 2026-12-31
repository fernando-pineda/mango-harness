use std::cell::{Cell, RefCell};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};

use mh_client::local_daemon::BootstrapOutcome;
use mh_client::{Client, Config, ConfigError, Failure};
use mh_i18n::Lang;
use mh_protocol::envelope::ClientKind;
use mh_protocol::settings::Theme;
use mh_protocol::{AgentId, UnixMs};
use rune::{Cx, El, ImageCache, KeyEvent, LocalTime, Tx, WakeKey, Waker, col, el, row};

use crate::keep_awake::Controller;
use crate::{journeys, live, panel, settings, shell, theme, ui, zoom};

pub const BELOW_TOPBAR: &str = "below-topbar";
const MINUTE_MS: i64 = 60_000;
const CONNECT_GRACE_SECS: f64 = 1.0;
const RECONNECT_GRACE_SECS: f64 = 5.0;
const CONFIG_RETRY_SECS: f64 = 2.0;
pub(crate) const ANIM_TICK_SECS: f64 = 0.08;

pub(crate) const WAKE_AVATAR: WakeKey = WakeKey::new(1);
pub(crate) const WAKE_WORKING_CHIEF: WakeKey = WakeKey::new(2);
pub(crate) const WAKE_WORKING_AGENT: WakeKey = WakeKey::new(3);
pub(crate) const WAKE_AVATAR_CREATOR: WakeKey = WakeKey::new(4);
pub(crate) const WAKE_DRAFT: WakeKey = WakeKey::new(5);
const WAKE_STARTUP: WakeKey = WakeKey::new(6);
const WAKE_RECONNECT: WakeKey = WakeKey::new(7);
const WAKE_CONFIG_RETRY: WakeKey = WakeKey::new(8);
pub(crate) const WAKE_TOAST: WakeKey = WakeKey::new(9);
pub(crate) const WAKE_MEDIA: WakeKey = WakeKey::new(10);

#[inline]
pub(crate) fn next_aligned_tick(clock: f64, period: f64) -> f64 {
    if !clock.is_finite() || period <= 0.0 {
        return period;
    }
    (((clock + 1e-6) / period).floor() + 1.0) * period
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsSection {
    #[default]
    General,
    Projects,
    Providers,
    Connectors,
    Machines,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Drawer {
    Inspector(AgentId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JourneysView {
    List,
    Viewer(String),
}

#[derive(Clone, Debug)]
pub struct Nav {
    pub bots_v2: bool,
    pub panel_open: bool,
    pub settings: Option<SettingsSection>,
    pub drawer: Option<Drawer>,
    pub browser: Option<AgentId>,
    pub journeys: Option<JourneysView>,
}

impl Default for Nav {
    fn default() -> Self {
        Self {
            bots_v2: true,
            panel_open: false,
            settings: None,
            drawer: None,
            browser: None,
            journeys: None,
        }
    }
}

type LoadConfig = fn() -> Result<Config, ConfigError>;
type BootstrapRx = Receiver<Result<BootstrapOutcome, String>>;

pub struct AppState {
    pub client: Client,
    client_epoch: u64,
    load_config: Option<LoadConfig>,
    needs_local_bootstrap: bool,
    local_bootstrap: Option<BootstrapRx>,
    bootstrap_error: Option<String>,
    waker: Option<Waker>,
    retry_at: f64,
    focused: bool,
    pub(crate) visible: bool,
    told_in_use: bool,
    pub ready: bool,
    pub startup_notice: Option<String>,
    lost_at: Option<f64>,
    pub link_lost: bool,
    pub images: ImageCache,
    pub app_icon: RefCell<Option<rune::Image>>,
    pub demo_fullscreen: Option<bool>,
    pub frozen_now: Option<UnixMs>,
    pub avatar_live: crate::avatar::AvatarLive,
    avatar_next_tick: f64,
    pub toasts: ui::Toasts,
    pub context_menu: Option<ui::ContextMenuState>,
    pub gallery: ui::gallery::Gallery,
    system_dark: Cell<bool>,
    pub nav: Nav,
    pub live: live::LiveState,
    pub shell: shell::ShellState,
    pub mentions: shell::mentions::MentionCache,
    pub(crate) index: RefCell<panel::index::WorkspaceIndex>,
    pub panel: panel::PanelState,
    pub journeys: journeys::JourneysState,
    pub settings: settings::SettingsState,
    pub keep_awake: Controller,
    pub zoom: zoom::ZoomState,
}

impl AppState {
    pub fn demo() -> Self {
        Self::demo_in(Lang::default())
    }

    pub fn demo_in(lang: Lang) -> Self {
        Self::with(mh_fixtures::demo_in(lang))
    }

    pub fn live() -> Self {
        Self {
            keep_awake: Controller::native(),
            needs_local_bootstrap: cfg!(target_os = "macos"),
            zoom: zoom::ZoomState::live(),
            ..Self::loading(|| Config::load(ClientKind::Desktop))
        }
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
            client_epoch: 1,
            load_config: None,
            needs_local_bootstrap: false,
            local_bootstrap: None,
            bootstrap_error: None,
            waker: None,
            retry_at: 0.0,
            focused: false,
            visible: true,
            told_in_use: false,
            ready: true,
            startup_notice: None,
            lost_at: Some(f64::NEG_INFINITY),
            link_lost: true,
            images: ImageCache::new(Arc::new(|| {})),
            app_icon: RefCell::new(None),
            demo_fullscreen: None,
            frozen_now: Some(mh_fixtures::NOW_MS),
            avatar_live: crate::avatar::AvatarLive::default(),
            avatar_next_tick: 0.0,
            toasts: ui::Toasts::default(),
            context_menu: None,
            gallery: ui::gallery::Gallery::default(),
            system_dark: Cell::new(true),
            nav: Nav::default(),
            live: live::LiveState::default(),
            shell: shell::ShellState::default(),
            mentions: shell::mentions::MentionCache::default(),
            index: RefCell::new(panel::index::WorkspaceIndex::default()),
            panel: panel::PanelState::default(),
            journeys: journeys::JourneysState::default(),
            settings: settings::SettingsState::default(),
            keep_awake: Controller::demo(),
            zoom: zoom::ZoomState::default(),
        }
    }

    pub fn font_zoom_pct(&self) -> u16 {
        self.zoom.pct
    }

    pub fn font_scale(&self) -> f32 {
        self.zoom.scale()
    }

    pub(crate) fn client_epoch(&self) -> u64 {
        self.client_epoch
    }

    pub(crate) fn workspace_index(&self) -> std::cell::Ref<'_, panel::index::WorkspaceIndex> {
        let revs = self.client.revs();
        self.index.borrow_mut().ensure(
            self.client_epoch,
            revs.roster,
            revs.schedules,
            &self.client.state().agents,
        );
        self.index.borrow()
    }

    pub fn tokens(&self) -> theme::Tokens {
        theme::Tokens {
            lang: self.lang(),
            font_zoom_pct: self.font_zoom_pct(),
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
            if self.visible {
                cx.wake_at_unix((now.div_euclid(MINUTE_MS) + 1) * MINUTE_MS);
            }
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
        let in_front = self.focused && self.visible;
        in_front || shell::is_recording(self)
    }

    pub fn accepts_commands(&self) -> bool {
        self.ready || self.client.endpoint().is_some()
    }

    pub fn disconnected(&self) -> bool {
        self.ready && self.client.endpoint().is_some() && !self.client.online()
    }

    fn updating(&self) -> bool {
        self.client.installing() && self.client.outdated().is_none()
    }

    pub fn edit_offline(&mut self, edit: impl FnOnce(&mut mh_protocol::WorkspaceState)) {
        let pairing = self.client.pairing().clone();
        let mut state = self.client.state().clone();
        edit(&mut state);
        self.client = Client::offline(state);
        if pairing != mh_client::Pairing::None {
            self.client.set_offline_pairing(pairing);
        }
        self.panel.bots.invalidate_order_cache();
        self.client_epoch = self.client_epoch.wrapping_add(1);
    }

    pub fn waker_clone(&self) -> Option<Waker> {
        self.waker.clone()
    }

    pub fn notify(&mut self, text: impl Into<String>, tx: &mut Tx) {
        self.toasts.show(ui::ToastStatus::Neutral, text, tx);
    }

    pub fn notify_error(&mut self, text: impl Into<String>, tx: &mut Tx) {
        self.toasts.show(ui::ToastStatus::Error, text, tx);
    }
}

pub fn setup(s: &mut AppState, waker: Waker) {
    s.live.set_waker(waker.clone());
    s.keep_awake.set_waker(waker.clone());
    s.keep_awake.restore_stale();
    settings::setup(s, waker.clone());
    s.images = ImageCache::new(waker.clone());
    if s.needs_local_bootstrap && s.local_bootstrap.is_none() {
        let (tx, rx) = mpsc::channel();
        s.local_bootstrap = Some(rx);
        let wake = waker.clone();
        let _ = std::thread::Builder::new()
            .name("mh-local-daemon".into())
            .spawn(move || {
                let outcome =
                    mh_client::local_daemon::ensure_running().map_err(|error| error.to_string());
                let _ = tx.send(outcome);
                wake();
            });
    }
    s.waker = Some(waker);
}

fn tell_use(s: &mut AppState) {
    let in_use = s.in_use();
    if std::mem::replace(&mut s.told_in_use, in_use) != in_use {
        s.client.set_active(in_use);
    }
}

pub fn focus_changed(s: &mut AppState, focused: bool, _: &mut Tx) {
    s.focused = focused;
    tell_use(s);
}

pub fn visibility_changed(s: &mut AppState, visible: bool, _: &mut Tx) {
    s.visible = visible;
    tell_use(s);
}

fn connect(s: &mut AppState, load: LoadConfig, clock: f64, tx: &mut Tx) -> bool {
    let Some(waker) = s.waker.clone().filter(|_| clock >= s.retry_at) else {
        return false;
    };
    match load() {
        Ok(config) => {
            let folder = config.outbox.clone();
            s.client = Client::connect(config, waker);
            s.client_epoch = s.client_epoch.wrapping_add(1);
            tx.cancel_wake(WAKE_CONFIG_RETRY);
            s.told_in_use = s.in_use();
            s.client.set_active(s.told_in_use);
            if let Some(folder) = folder {
                shell::open(s, &folder, tx);
            }
            if s.bootstrap_error.is_none() {
                s.startup_notice = None;
            }
            true
        }
        Err(error) => {
            s.retry_at = clock + CONFIG_RETRY_SECS;
            tx.wake_at_key(WAKE_CONFIG_RETRY, s.retry_at);
            let notice = Some(match &s.bootstrap_error {
                Some(boot_err) => shell::texts::local_daemon_failed(s.lang(), boot_err),
                None => shell::texts::unreadable_config(s.lang(), &error.to_string()),
            });
            let changed = s.startup_notice != notice;
            s.startup_notice = notice;
            changed
        }
    }
}

fn poll_local_bootstrap(s: &mut AppState, clock: f64, tx: &mut Tx) -> Option<bool> {
    let rx = s.local_bootstrap.as_ref()?;
    match rx.try_recv() {
        Ok(Ok(_)) => {
            s.local_bootstrap = None;
            s.needs_local_bootstrap = false;
            s.bootstrap_error = None;
            None
        }
        Ok(Err(error)) => {
            s.local_bootstrap = None;
            s.needs_local_bootstrap = false;
            s.bootstrap_error = Some(error.clone());
            let notice = Some(shell::texts::local_daemon_failed(s.lang(), &error));
            let changed = s.startup_notice != notice;
            s.startup_notice = notice;
            Some(changed)
        }
        Err(mpsc::TryRecvError::Disconnected) => {
            s.local_bootstrap = None;
            s.needs_local_bootstrap = false;
            None
        }
        Err(mpsc::TryRecvError::Empty) => {
            if clock < CONNECT_GRACE_SECS {
                tx.wake_at_key(WAKE_STARTUP, CONNECT_GRACE_SECS);
                return Some(false);
            }
            let notice = shell::texts::CONNECTING.get(s.lang());
            let changed = s.startup_notice.as_deref() != Some(notice);
            s.startup_notice = Some(notice.into());
            Some(changed)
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
        s.bootstrap_error = None;
        tx.cancel_wake(WAKE_STARTUP);
        return true;
    }
    if let Some(changed) = poll_local_bootstrap(s, clock, tx) {
        return changed;
    }
    if let Some(load) = s.load_config.filter(|_| s.client.endpoint().is_none()) {
        return connect(s, load, clock, tx);
    }
    let notice = match s.client.outdated() {
        Some(outdated) => outdated.text(s.lang()),
        None if s.bootstrap_error.is_some() => {
            shell::texts::local_daemon_failed(s.lang(), s.bootstrap_error.as_deref().unwrap_or(""))
        }
        None if clock < CONNECT_GRACE_SECS => {
            tx.wake_at_key(WAKE_STARTUP, CONNECT_GRACE_SECS);
            return false;
        }
        None => shell::texts::CONNECTING.get(s.lang()).into(),
    };
    let changed = s.startup_notice.as_deref() != Some(notice.as_str());
    s.startup_notice = Some(notice);
    changed
}

fn follow_link(s: &mut AppState, clock: f64, tx: &mut Tx) -> bool {
    let lost = s.link_lost;
    if s.client.online() || s.updating() {
        if s.lost_at.take().is_some() {
            tx.cancel_wake(WAKE_RECONNECT);
        }
        s.link_lost = false;
    } else {
        let due = *s.lost_at.get_or_insert(clock) + RECONNECT_GRACE_SECS;
        s.link_lost = clock >= due || s.client.outdated().is_some();
        if !s.link_lost {
            tx.wake_at_key(WAKE_RECONNECT, due);
        }
    }
    s.link_lost != lost
}

pub fn report_failure(s: &mut AppState, failure: Failure, tx: &mut Tx) {
    let lang = s.lang();
    let reason = failure.problem.text(lang);
    s.notify_error(shell::texts::failed(lang, &reason), tx);
    settings::restore(s, &failure.command);
    panel::restore(s, &failure);
    journeys::restore(s, &failure.command);
    shell::restore(s, failure.command);
}

fn has_visible_learning(s: &AppState) -> bool {
    let state = s.client.state();
    if state.learning.active_tasks.is_empty() {
        return false;
    }
    if !s.nav.bots_v2 {
        return true;
    }
    match panel::bots::workspace::active_selection(s) {
        Some(panel::bots::workspace::ActiveTarget::Bot(bot)) => state
            .learning
            .is_bot_learning(&bot.id, &state.agents.agents),
        Some(panel::bots::workspace::ActiveTarget::Group(group)) => {
            let idx = s.workspace_index();
            idx.group_members.get(&group.id).is_some_and(|members| {
                members.iter().any(|&i| {
                    state.agents.agents.get(i).is_some_and(|b| {
                        state.learning.is_bot_learning(&b.id, &state.agents.agents)
                    })
                })
            })
        }
        None => false,
    }
}

fn needs_workspace_live_animation(s: &AppState) -> bool {
    if s.frozen_now.is_some()
        || !s.visible
        || !s.ready
        || s.nav.journeys.is_some()
        || s.nav.settings.is_some()
        || s.disconnected()
    {
        return false;
    }
    let state = s.client.state();
    if !s.nav.bots_v2 && state.chat.chief_busy {
        return true;
    }
    if has_visible_learning(s) {
        return true;
    }
    if shell::working::has_visible_running_watcher(s) {
        return true;
    }
    shell::working::has_visible_working_agent(s)
}

fn needs_live_animation(s: &AppState) -> bool {
    settings::avatar_creator::is_avatar_creator_visible(s) || needs_workspace_live_animation(s)
}

pub fn poll(s: &mut AppState, clock: f64, tx: &mut Tx) -> bool {
    let revision = s.client.revision();
    let snap_rev = s.client.snapshot_revision();
    let events = s.client.poll();
    let mut changed = settings::poll(s, &events, clock, tx);
    let rev_changed = s.client.revision() != revision;
    if rev_changed {
        let saw_snapshot = s.client.snapshot_revision() != snap_rev;
        s.panel
            .bots
            .note_poll_events(&events, s.client.revision(), saw_snapshot);
    }
    changed |= rev_changed;
    changed |= follow_startup(s, clock, tx);
    changed |= follow_link(s, clock, tx);
    for failure in s.client.take_failures() {
        report_failure(s, failure, tx);
        changed = true;
    }
    changed |= shell::poll(s, tx);
    changed |= panel::poll(s, tx);
    changed |= s.keep_awake.poll();
    tell_use(s);
    changed |= s.toasts.poll(clock, tx);
    if needs_workspace_live_animation(s) {
        if s.avatar_next_tick == 0.0 || clock >= s.avatar_next_tick - 1e-6 {
            s.avatar_live.set(clock);
            s.avatar_next_tick = next_aligned_tick(clock, ANIM_TICK_SECS);
        }
        tx.wake_at_key(WAKE_AVATAR, s.avatar_next_tick);
    } else if s.avatar_next_tick > 0.0 {
        s.avatar_next_tick = 0.0;
        tx.cancel_wake(WAKE_AVATAR);
    }
    changed
}

pub fn key_capture(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(action) = zoom::match_shortcut(ev, tx) else {
        return false;
    };
    if shell::attachments::handle_zoom_shortcut(s, action, tx) {
        return true;
    }
    if journeys::handle_zoom_shortcut(s, action) {
        return true;
    }
    match action {
        zoom::ZoomAction::In => {
            s.zoom.zoom_in();
        }
        zoom::ZoomAction::Out => {
            s.zoom.zoom_out();
        }
        zoom::ZoomAction::Reset => {
            s.zoom.reset();
        }
    }
    true
}

pub fn top_inset(s: &AppState, cx: &Cx<AppState>) -> f32 {
    if s.nav.bots_v2 {
        let fullscreen = s.demo_fullscreen.unwrap_or_else(|| cx.is_full_screen());
        if fullscreen { 0.0 } else { theme::CHROME_H }
    } else {
        theme::TOPBAR_H
    }
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    ui::set_font_scale(s.font_scale());
    s.system_dark.set(cx.system_dark());
    let t = s.tokens();
    cx.help_look(ui::tooltip_look(&t, s.dark()));
    cx.press_on_return();
    if let Some(page) = s.gallery.page {
        return ui::gallery::view(s, &t, page);
    }
    let top_h = top_inset(s, cx);
    let body = if s.nav.bots_v2 {
        panel::behind_journeys(s, panel::bots::workspace::view(s, cx))
    } else {
        legacy_body(s, cx)
    };
    let toasts = s.toasts.view(&t, |s: &mut AppState| &mut s.toasts);
    col()
        .w_full()
        .h_full()
        .fill(if s.nav.bots_v2 {
            t.board.background_full
        } else {
            t.canvas
        })
        .child(shell::topbar(s, cx).paint_order(1))
        .child(
            col()
                .key(BELOW_TOPBAR)
                .w_full()
                .h_full()
                .pt(top_h)
                .child(body)
                .child(panel::overlays(s, cx))
                .child(journeys::view(s, cx))
                .child(settings::view(s, cx)),
        )
        .children(shell::overlays(s, cx))
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .overlay_target(ui::POPOVERS)
                .paint_order(1),
        )
        .children(ui::context_menu::overlay(s, cx, &t))
        .child(
            el().pin(None, Some(top_h + 12.0), Some(24.0), None)
                .paint_order(1)
                .modal_exempt(true)
                .child(toasts),
        )
}

fn legacy_body(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let has_joined_drawer =
        s.nav.panel_open && (panel::drawer::agent(s).is_some() || panel::bots::has_joined_pane(s));
    let mut chief_col = col()
        .key("chief-column")
        .grow(if has_joined_drawer { 34.0 } else { 64.0 })
        .min_w(0.0)
        .h_full()
        .child(panel::behind_journeys(s, shell::chat_column(s, cx)));
    if has_joined_drawer {
        chief_col = chief_col.on_any_press(|_: &mut AppState, button, p, tx: &mut Tx| {
            if button != rune::PointerButton::Primary {
                return;
            }
            if p.x < 0.0 || p.y < 0.0 || p.x > p.w || p.y > p.h {
                return;
            }
            tx.element_at_with(
                p.window_x,
                p.window_y,
                rune::Pick::new().interactive(true),
                |s: &mut AppState, top, tx| {
                    let dismisses = top.is_none_or(|e| {
                        let path = e.path();
                        let mut inside_chief = false;
                        let mut keep_open = false;
                        for seg in path.split('/') {
                            if seg == "chief-column" {
                                inside_chief = true;
                            } else if seg == shell::composer::COMPOSER_AREA
                                || seg == "actions"
                                || seg.starts_with("route-")
                                || seg.starts_with("msg-edit-")
                            {
                                keep_open = true;
                            }
                        }
                        inside_chief && !keep_open
                    });
                    if dismisses {
                        if s.nav.drawer.is_some() {
                            panel::actions::close_drawer(s, tx);
                        }
                        if s.panel.bots.joined.is_some() {
                            s.panel.bots.close_joined();
                        }
                    } else {
                        tx.live_only();
                    }
                },
            );
        });
    }
    let mut body = row().w_full().grow(1.0).min_h(0.0).child(chief_col);
    if s.nav.panel_open {
        body = body.child(
            col()
                .key("panel-slot")
                .grow(if has_joined_drawer { 66.0 } else { 36.0 })
                .min_w(0.0)
                .h_full()
                .pr(12.0)
                .pb(12.0)
                .child(panel::joined_surface(s, cx)),
        );
    }
    body
}
#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::thread;
    use std::time::{Duration, SystemTime};

    use mh_client::update::Updater;
    use mh_client::{Endpoint, Problem};
    use mh_protocol::envelope::BUILD;
    use mh_protocol::{Command, PROTOCOL_VERSION, ServerMsg, chat, providers};
    use rune::{AudioInputFeeder, AudioInputStream, Env, Runtime};
    use tungstenite::Message;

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

    enum Answer {
        Refuse,
        Welcome,
        Close,
        CutInstall,
    }

    fn answer(listener: &TcpListener, answers: &Receiver<Answer>) -> Option<()> {
        let mut open = None;
        loop {
            let answer = answers.recv().ok()?;
            drop(open.take());
            let messages = match answer {
                Answer::Close => continue,
                Answer::CutInstall => {
                    listener.accept().ok()?;
                    continue;
                }
                Answer::Refuse => vec![ServerMsg::UpdateRequired {
                    build: "9.9.9".into(),
                }],
                Answer::Welcome => vec![
                    ServerMsg::Welcome {
                        protocol: PROTOCOL_VERSION,
                        build: BUILD.into(),
                    },
                    ServerMsg::Snapshot {
                        seq: 1,
                        state: Box::new(mh_fixtures::empty()),
                    },
                ],
            };
            let mut socket = tungstenite::accept(listener.accept().ok()?.0).ok()?;
            socket.read().ok()?;
            for message in messages {
                let text = serde_json::to_string(&message).unwrap();
                socket.send(Message::text(text)).ok()?;
            }
            open = Some(socket);
        }
    }

    fn daemon() -> (Endpoint, Sender<Answer>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = Endpoint {
            url: format!("http://{}", listener.local_addr().unwrap()),
            token: "token".into(),
        };
        let (says, answers) = channel();
        thread::spawn(move || answer(&listener, &answers));
        (endpoint, says)
    }

    type Until = Box<dyn Fn(&mut Runtime<AppState>, fn(&AppState) -> bool)>;

    fn linked(updater: Option<Updater>) -> (Runtime<AppState>, Sender<Answer>, Until) {
        let (endpoint, says) = daemon();
        let (wake, wakes) = channel();
        let waker = Arc::new(move || {
            wake.send(()).ok();
        });
        let mut state = AppState::with(mh_fixtures::empty());
        state.ready = false;
        let config = Config {
            updater,
            ..Config::new(endpoint, ClientKind::Desktop)
        };
        state.client = Client::connect(config, waker);
        let rt = crate::app_with(state).headless_runtime((1440.0, 900.0), Env::new(true, 1.0));
        let until = move |rt: &mut Runtime<AppState>, done: fn(&AppState) -> bool| {
            rt.frame(0.0);
            while !done(&rt.state) {
                wakes.recv_timeout(Duration::from_secs(20)).unwrap();
                rt.frame(0.0);
            }
        };
        (rt, says, Box::new(until))
    }

    fn updater() -> Option<Updater> {
        Some(Updater {
            key: format!("58{}", "66".repeat(31)).parse().unwrap(),
            exe: "/no/program/in/tests".into(),
            relaunch: |_, _, _| unreachable!(),
        })
    }

    fn offline(rt: &Runtime<AppState>) -> bool {
        let notice = shell::texts::OFFLINE.get(Lang::En);
        rt.find_by_role("status", notice).is_ok()
    }

    fn comes_after_the_grace(rt: &mut Runtime<AppState>) {
        rt.frame(RECONNECT_GRACE_SECS - 0.1);
        assert!(!offline(rt));
        assert!(rt.next_wake().unwrap() < Duration::from_millis(200));
        rt.frame(0.2);
        assert!(offline(rt));
    }

    #[test]
    fn a_short_break_of_the_link_is_not_announced() {
        let (mut rt, says, until) = linked(None);
        says.send(Answer::Welcome).unwrap();
        until(&mut rt, |s| s.ready);

        says.send(Answer::Close).unwrap();
        until(&mut rt, AppState::disconnected);
        rt.frame(RECONNECT_GRACE_SECS - 0.1);
        assert!(!offline(&rt));
        says.send(Answer::Welcome).unwrap();
        until(&mut rt, |s| s.client.online());

        drop(says);
        until(&mut rt, AppState::disconnected);
        comes_after_the_grace(&mut rt);
    }

    #[test]
    fn an_update_is_not_announced_however_long_it_takes() {
        for starting in [false, true] {
            let (mut rt, says, until) = linked(updater());
            if !starting {
                says.send(Answer::Welcome).unwrap();
                until(&mut rt, |s| s.ready);
            }
            says.send(Answer::Refuse).unwrap();
            until(&mut rt, |s| s.client.installing());
            rt.update(|s, _| {
                s.client.send(Command::Chat(chat::Command::Send {
                    text: "hola".into(),
                    reply_to: None,
                    attachments: Vec::new(),
                }));
            });
            rt.frame(60.0);
            assert!(!offline(&rt), "starting: {starting}");

            drop(says);
            until(&mut rt, |s| !s.client.installing());
            comes_after_the_grace(&mut rt);
        }
    }

    #[test]
    fn a_reason_stays_while_the_update_is_tried_again() {
        let (mut rt, says, until) = linked(updater());
        says.send(Answer::Welcome).unwrap();
        until(&mut rt, |s| s.ready);
        for _ in 0..2 {
            says.send(Answer::Refuse).unwrap();
            until(&mut rt, |s| s.client.installing());
            says.send(Answer::CutInstall).unwrap();
            until(&mut rt, |s| !s.client.installing());
        }
        until(&mut rt, |s| s.client.outdated().is_some());
        let reason = rt.state.client.outdated().unwrap().text(Lang::En);

        says.send(Answer::Refuse).unwrap();
        until(&mut rt, |s| s.client.installing());
        rt.frame(60.0);
        let line = reason.replace('\n', " ");
        assert!(rt.find_by_role("status", &line).is_ok());
    }

    #[test]
    fn versions_that_cannot_match_are_explained_until_they_do() {
        let (mut rt, says, until) = linked(None);
        rt.frame(1.0);
        let connecting = "Connecting to the daemon...";
        assert!(rt.find_by_role("status", connecting).is_ok());

        says.send(Answer::Refuse).unwrap();
        until(&mut rt, |s| s.client.outdated().is_some());
        let reason = rt.state.client.outdated().unwrap().text(Lang::En);
        assert!(reason.contains("9.9.9"));
        assert!(rt.find_by_role("status", &reason).is_ok());
        assert!(rt.find_by_role("status", connecting).is_err());

        says.send(Answer::Welcome).unwrap();
        until(&mut rt, |s| s.ready);
        assert_eq!(rt.state.startup_notice, None);

        says.send(Answer::Refuse).unwrap();
        until(&mut rt, |s| s.client.outdated().is_some());
        let offline = shell::texts::OFFLINE.get(Lang::En);
        assert!(
            rt.find_by_role("status", &reason.replace('\n', " "))
                .is_ok()
        );
        assert!(rt.find_by_role("status", offline).is_err());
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
    fn a_recording_counts_as_use_until_it_ends_by_any_path() {
        type Ending = fn(&mut Runtime<AppState>, AudioInputFeeder);
        let endings: [(&str, Ending); 4] = [
            ("cancelled", |rt, _| {
                rt.click("rec-cancel");
            }),
            ("sent", |rt, _| {
                rt.click("rec-send");
            }),
            ("unplugged", |_, microphone| microphone.disconnect("gone")),
            ("five minutes", |_, microphone| {
                microphone.push_sine(440.0, 0.5, 300 * 16_000);
            }),
        ];
        for (name, end) in endings {
            let mut state = AppState::demo();
            state.nav.bots_v2 = false;
            let mut rt =
                crate::app_with(state).headless_runtime((1440.0, 900.0), Env::new(true, 1.0));
            rt.frame(0.0);
            assert!(!rt.state.told_in_use, "{name}");
            let mut microphone = None;
            rt.update(|s, tx| {
                shell::recording::start_with(s, tx, |config, opened| {
                    let (stream, feeder) = AudioInputStream::open_synthetic(config).unwrap();
                    microphone = Some(feeder);
                    opened.send(Ok(stream)).unwrap();
                });
            });
            rt.frame(1.0);
            assert!(rt.state.told_in_use, "{name}");
            end(&mut rt, microphone.unwrap());
            rt.frame(0.0);
            assert!(!rt.state.told_in_use, "{name}");
        }
    }

    #[test]
    fn an_error_before_the_first_snapshot_is_in_the_last_language() {
        let mut rt = runtime(Some(5));
        rt.state.ready = false;
        rt.state.shell.last_look.look.lang = Lang::Es;
        let command = Command::Providers(providers::Command::RefreshUsage);
        let failure = Failure {
            command,
            problem: Problem::Offline,
        };
        rt.update(|s, tx| report_failure(s, failure, tx));
        let shown = &rt.state.toasts.last().unwrap().text;
        assert!(shown.ends_with("no hubo conexión con el daemon"), "{shown}");
    }

    #[test]
    fn a_long_error_fits_one_toast_line() {
        let mut rt = runtime(Some(5));
        rt.update(|s, tx| s.notify_error("a".repeat(500) + "\nb", tx));
        let shown = rt.state.toasts.last().map(|t| t.text.len());
        assert_eq!(shown, Some(200));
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

    #[test]
    fn idle_workspace_schedules_no_avatar_animation_ticks() {
        let mut state = AppState::demo();
        state.nav.bots_v2 = false;
        state.frozen_now = None;
        state.nav.panel_open = false;
        state.nav.drawer = None;
        state.edit_offline(|w| {
            w.chat.chief_busy = false;
            w.learning.active_tasks.clear();
            for agent in &mut w.agents.agents {
                agent.status = mh_protocol::agents::Status::Done;
                agent.archived = true;
            }
        });
        assert!(!needs_live_animation(&state));
        let mut rt = crate::app_with(state).headless_runtime((1440.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let clock_before = rt.state.avatar_live.clock();
        rt.frame(1.0);
        assert_eq!(rt.state.avatar_live.clock(), clock_before);

        rt.state.edit_offline(|w| w.chat.chief_busy = true);
        assert!(needs_live_animation(&rt.state));
        rt.frame(0.1);
        assert!(rt.state.avatar_live.clock() > clock_before);

        let clock_after_chief = rt.state.avatar_live.clock();
        rt.state.edit_offline(|w| {
            w.chat.chief_busy = false;
            w.agents.agents.push(mh_protocol::agents::Agent {
                id: "a1".into(),
                name: "Architect".into(),
                folder: "medstone".into(),
                provider: "anthropic".into(),
                model: None,
                effort: None,
                task: "Plan".into(),
                status: mh_protocol::agents::Status::Running,
                started_at: 0,
                finished_at: None,
                progress: None,
                output: String::new(),
                answer: String::new(),
                approved: false,
                parent: None,
                avatar: mh_protocol::agents::AgentAvatar {
                    shape: "star".into(),
                    color: "#b494f0".into(),
                    expression: None,
                },
                inspector: None,
                profile_id: Some("architect".into()),
                group: None,
                activity: None,
                plan: Vec::new(),
                archived: false,
                recovered: false,
                messages: Vec::new(),
                total_messages: 0,
                has_more_messages: false,
                tool_count: 0,
                thinking_count: 0,
                activity_rev: 0,
                bot: None,
            });
        });

        rt.state.nav.panel_open = false;
        assert!(!needs_live_animation(&rt.state));
        rt.state.nav.panel_open = true;
        rt.state.panel.bots.tab = crate::panel::bots::PanelTab::Deployed;
        assert!(needs_live_animation(&rt.state));
        rt.frame(0.1);
        assert!(rt.state.avatar_live.clock() > clock_after_chief);

        let clock_after_panel = rt.state.avatar_live.clock();
        rt.state.nav.panel_open = false;
        rt.state.nav.drawer = Some(Drawer::Inspector("a1".into()));
        assert!(needs_live_animation(&rt.state));
        rt.frame(0.1);
        assert!(rt.state.avatar_live.clock() > clock_after_panel);
    }

    fn idle_bots_v2_runtime() -> Runtime<AppState> {
        let mut state = AppState::demo();
        state.frozen_now = None;
        state.nav.bots_v2 = true;
        state.nav.panel_open = false;
        state.nav.drawer = None;
        state.nav.settings = None;
        state.panel.bots.bot_modal = None;
        state.panel.bots.bot_editor.open = false;
        state.edit_offline(|w| {
            w.chat.chief_busy = false;
            w.chat.chief_subagents.clear();
            w.learning.active_tasks.clear();
            for agent in &mut w.agents.agents {
                agent.status = mh_protocol::agents::Status::Done;
                if !agent.is_bot() {
                    agent.archived = true;
                }
            }
            for watcher in &mut w.connectors.watchers {
                watcher.status = mh_protocol::connectors::WatcherStatus::Idle;
            }
        });
        let mut rt = crate::app_with(state).headless_runtime((1440.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    }

    #[test]
    fn bots_v2_idle_schedules_no_avatar_animation_ticks() {
        let mut rt = idle_bots_v2_runtime();
        assert!(!needs_live_animation(&rt.state));
        assert!(!shell::working::has_visible_working_agent(&rt.state));
        let workspace_clock = rt.state.avatar_live.clock();
        let creator_clock = settings::avatar_creator::creator_live_clock(&rt.state);
        let orbit_deg = settings::avatar_creator::creator_orbit_deg(&rt.state);
        rt.frame(1.0);
        assert_eq!(rt.state.avatar_live.clock(), workspace_clock);
        assert_eq!(
            settings::avatar_creator::creator_live_clock(&rt.state),
            creator_clock
        );
        assert_eq!(
            settings::avatar_creator::creator_orbit_deg(&rt.state),
            orbit_deg
        );
    }

    #[test]
    fn bots_v2_working_bot_and_subagent_animate_without_legacy_panel() {
        let mut rt = idle_bots_v2_runtime();
        let bot_id = rt
            .state
            .client
            .state()
            .agents
            .bots()
            .next()
            .expect("demo workspace should contain a bot")
            .id
            .clone();

        rt.state.edit_offline(|w| {
            let bot = w.agents.agents.iter_mut().find(|a| a.id == bot_id).unwrap();
            bot.status = mh_protocol::agents::Status::Running;
        });
        assert!(!rt.state.nav.panel_open);
        assert!(shell::working::has_visible_working_agent(&rt.state));
        assert!(needs_live_animation(&rt.state));
        let before = rt.state.avatar_live.clock();
        rt.frame(0.1);
        assert!(rt.state.avatar_live.clock() > before);

        // Mark all bots idle, then attach an active deployed subagent to the selected bot.
        rt.state.panel.bots.joined = Some(panel::bots::JoinedSelection::Bot(bot_id.clone()));
        rt.state.edit_offline(|w| {
            for agent in &mut w.agents.agents {
                agent.status = mh_protocol::agents::Status::Done;
            }
            w.agents.agents.push(mh_protocol::agents::Agent {
                id: "sub-v2".into(),
                name: "Builder".into(),
                folder: "mango-harness".into(),
                provider: "google".into(),
                model: None,
                effort: None,
                task: "Verify animations".into(),
                status: mh_protocol::agents::Status::Running,
                started_at: 0,
                finished_at: None,
                progress: None,
                output: String::new(),
                answer: String::new(),
                approved: false,
                parent: Some(bot_id.clone()),
                avatar: mh_protocol::agents::AgentAvatar {
                    shape: "star".into(),
                    color: "#b494f0".into(),

                    expression: None,
                },
                inspector: None,
                profile_id: None,
                group: None,
                activity: None,
                plan: Vec::new(),
                archived: false,
                recovered: false,
                messages: Vec::new(),
                total_messages: 0,
                has_more_messages: false,
                bot: None,

                activity_rev: 0,
                thinking_count: 0,
                tool_count: 0,
            });
        });
        assert!(shell::working::has_visible_working_agent(&rt.state));
        assert!(needs_live_animation(&rt.state));
        let before_sub = rt.state.avatar_live.clock();
        rt.frame(0.1);
        assert!(rt.state.avatar_live.clock() > before_sub);

        // Archiving the subagent returns the workspace to idle.
        rt.state.edit_offline(|w| {
            if let Some(sub) = w.agents.agents.iter_mut().find(|a| a.id == "sub-v2") {
                sub.archived = true;
            }
        });
        assert!(!shell::working::has_visible_working_agent(&rt.state));
        assert!(!needs_live_animation(&rt.state));
    }

    #[test]
    fn identity_modal_animates_avatar_preview_and_stops_when_closed() {
        let mut rt = idle_bots_v2_runtime();
        let bot_id = rt
            .state
            .client
            .state()
            .agents
            .bots()
            .next()
            .expect("demo workspace should contain a bot")
            .id
            .clone();

        panel::bots::workspace::open_bot_modal(
            &mut rt.state,
            &bot_id,
            panel::bots::BotModalSection::Identity,
        );
        assert!(!rt.state.panel.bots.bot_editor.open);
        assert_eq!(
            rt.state.panel.bots.bot_modal,
            Some(panel::bots::BotModalSection::Identity)
        );
        assert!(needs_live_animation(&rt.state));

        let clock0 = settings::avatar_creator::creator_live_clock(&rt.state);
        let orbit0 = settings::avatar_creator::creator_orbit_deg(&rt.state);
        rt.frame(0.05);
        rt.frame(0.05);
        let clock1 = settings::avatar_creator::creator_live_clock(&rt.state);
        let orbit1 = settings::avatar_creator::creator_orbit_deg(&rt.state);
        assert!(clock1 > clock0, "Identity modal avatar preview must tick");
        assert!(
            orbit1 > orbit0,
            "Identity modal expression orbit must rotate"
        );

        // Hovering pauses orbit rotation, but the center avatar preview keeps animating.
        settings::avatar_creator::set_creator_orbit_hovered(&mut rt.state, true);
        rt.frame(0.1);
        assert_eq!(
            settings::avatar_creator::creator_orbit_deg(&rt.state),
            orbit1,
            "hovered orbit must stay stationary for easy selection"
        );
        assert!(
            settings::avatar_creator::creator_live_clock(&rt.state) > clock1,
            "hovered center avatar preview must stay alive"
        );

        // Switching to a non-identity bot modal section stops avatar animation ticks.
        panel::bots::workspace::open_bot_modal(
            &mut rt.state,
            &bot_id,
            panel::bots::BotModalSection::Tasks,
        );
        assert!(!needs_live_animation(&rt.state));
        let clock_tasks = settings::avatar_creator::creator_live_clock(&rt.state);
        rt.frame(0.2);
        assert_eq!(
            settings::avatar_creator::creator_live_clock(&rt.state),
            clock_tasks
        );

        panel::bots::workspace::close_bot_modal(&mut rt.state);
        assert!(!needs_live_animation(&rt.state));
    }

    #[test]
    fn settings_animates_only_on_avatar_picker_pages() {
        let mut rt = idle_bots_v2_runtime();
        let ws_before = rt.state.avatar_live.clock();
        let bot_id = rt
            .state
            .client
            .state()
            .agents
            .bots()
            .next()
            .unwrap()
            .id
            .clone();
        panel::bots::workspace::open_bot_modal(
            &mut rt.state,
            &bot_id,
            panel::bots::BotModalSection::Identity,
        );
        rt.state.edit_offline(|w| {
            if let Some(bot) = w.agents.agents.iter_mut().find(|a| a.is_bot()) {
                bot.status = mh_protocol::agents::Status::Running;
            }
        });
        settings::open(&mut rt.state, SettingsSection::General);
        assert!(!needs_live_animation(&rt.state));
        let creator_general = settings::avatar_creator::creator_live_clock(&rt.state);
        rt.frame(0.2);
        assert_eq!(
            settings::avatar_creator::creator_live_clock(&rt.state),
            creator_general
        );
        assert_eq!(rt.state.avatar_live.clock(), ws_before);

        // Fullscreen Journeys or frozen snapshots suppress all animation ticks.
        settings::close(&mut rt.state);
        assert!(needs_live_animation(&rt.state));
        rt.state.nav.journeys = Some(JourneysView::List);
        assert!(!needs_live_animation(&rt.state));
        rt.state.nav.journeys = None;
        rt.state.frozen_now = Some(mh_fixtures::NOW_MS);
        assert!(!needs_live_animation(&rt.state));
        rt.state.frozen_now = None;
        panel::bots::workspace::close_bot_modal(&mut rt.state);

        // Standalone new-bot modal also animates the shared avatar creator.
        rt.state.edit_offline(|w| {
            for agent in &mut w.agents.agents {
                agent.status = mh_protocol::agents::Status::Done;
            }
        });
        assert!(!needs_live_animation(&rt.state));
        panel::bots::open_new_bot_modal(&mut rt.state);
        assert!(needs_live_animation(&rt.state));
        rt.state.panel.bots.bot_editor.close();
        assert!(!needs_live_animation(&rt.state));
    }

    #[test]
    fn running_watchers_animate_only_when_popover_is_open() {
        let mut rt = idle_bots_v2_runtime();
        rt.state.edit_offline(|w| {
            if let Some(watcher) = w.connectors.watchers.first_mut() {
                watcher.enabled = true;
                watcher.status = mh_protocol::connectors::WatcherStatus::Evaluating;
            }
        });
        // Watchers popover is legacy-only, so bots_v2 stays idle even if flagged open.
        shell::working::set_watchers_open(&mut rt.state, true);
        assert!(!needs_live_animation(&rt.state));

        rt.state.nav.bots_v2 = false;
        assert!(needs_live_animation(&rt.state));
        let before = rt.state.avatar_live.clock();
        rt.frame(0.1);
        assert!(rt.state.avatar_live.clock() > before);

        shell::working::set_watchers_open(&mut rt.state, false);
        assert!(!needs_live_animation(&rt.state));
    }

    #[test]
    fn startup_waits_for_local_daemon_bootstrap_before_loading_config() {
        let (tx_boot, rx_boot) = mpsc::channel();
        let mut state = AppState::loading(|| Err(ConfigError::NoHome));
        state.local_bootstrap = Some(rx_boot);
        let mut rt = crate::app_with(state).headless_runtime((1440.0, 900.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(rt.state.startup_notice.is_none());
        rt.frame(CONNECT_GRACE_SECS + 0.1);
        assert_eq!(
            rt.state.startup_notice.as_deref(),
            Some(shell::texts::CONNECTING.get(Lang::En))
        );
        tx_boot
            .send(Ok(BootstrapOutcome::Remote {
                url: "http://100.64.0.7:4870".into(),
            }))
            .unwrap();
        rt.frame(CONNECT_GRACE_SECS + 0.2);
        assert!(rt.state.local_bootstrap.is_none());
        assert!(
            rt.state
                .startup_notice
                .as_deref()
                .is_some_and(|notice| notice.contains("HOME is not set"))
        );

        let (tx_err, rx_err) = mpsc::channel();
        let mut err_state = AppState::loading(|| Err(ConfigError::NoHome));
        err_state.local_bootstrap = Some(rx_err);
        let mut rt_err =
            crate::app_with(err_state).headless_runtime((1440.0, 900.0), Env::new(true, 1.0));
        tx_err.send(Err("port 4870 busy".into())).unwrap();
        rt_err.frame(0.1);
        assert_eq!(
            rt_err.state.startup_notice.as_deref(),
            Some(shell::texts::local_daemon_failed(Lang::En, "port 4870 busy").as_str())
        );
        rt_err.frame(0.2);
        assert_eq!(
            rt_err.state.startup_notice.as_deref(),
            Some(shell::texts::local_daemon_failed(Lang::En, "port 4870 busy").as_str())
        );
    }
}
