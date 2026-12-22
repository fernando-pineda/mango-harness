use mh_protocol::{Command, Event};
use rune::{AudioInputFeeder, AudioInputStream, Env, Key, KeyEvent, Mods, Runtime};

use super::{drawer, voice};
use crate::app::{self, AppState};

pub const WINDOW: (f32, f32) = (1440.0, 900.0);

pub struct Harness(pub Runtime<AppState>);

impl Harness {
    pub fn new(prepare: impl FnOnce(&mut AppState)) -> Self {
        let mut state = AppState::demo();
        state.nav.panel_open = true;
        prepare(&mut state);
        let mut rt = Runtime::new(state, app::view, WINDOW, Env::new(true, 1.0));
        rt.frame(0.0);
        Self(rt)
    }

    pub fn state(&self) -> &AppState {
        &self.0.state
    }

    pub fn sent(&self) -> &[Command] {
        self.state().client.sent()
    }

    pub fn click(&mut self, key: &str) {
        self.0.click(key);
        self.0.frame(1.0);
    }

    pub fn click_at(&mut self, x: f32, y: f32) {
        self.0.pointer_down(x, y);
        self.0.pointer_up(x, y);
        self.0.frame(1.0);
    }

    pub fn drag_left(&mut self, x: f32, y: f32, distance: f32) {
        self.0.pointer_down(x, y);
        self.0.pointer_move(x - distance / 2.0, y);
        self.0.pointer_move(x - distance, y);
        self.0.pointer_up(x - distance, y);
        self.0.frame(1.0);
    }

    pub fn scrolled(&self, key: &str) -> f64 {
        self.0.scroll_offset_f64(key).unwrap().0
    }

    pub fn press(&mut self, key: Key) {
        self.0.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        self.0.frame(1.0);
    }

    pub fn type_text(&mut self, text: &str) {
        self.press(Key::Text(text.into()));
    }

    pub fn record(&mut self, seconds: usize) -> AudioInputFeeder {
        let mut feeder = None;
        self.0.update(|s, tx| {
            let agent = drawer::agent(s).unwrap().id.clone();
            voice::start_with(s, agent, tx, |config, opened| {
                let (stream, feed) = AudioInputStream::open_synthetic(config).unwrap();
                feeder = Some(feed);
                opened.send(Ok(stream)).unwrap();
            });
        });
        self.0.frame(0.0);
        let feeder = feeder.unwrap();
        feeder.push_sine(440.0, 0.5, seconds * 16_000);
        self.0.frame(0.0);
        feeder
    }

    pub fn escape(&mut self) {
        self.press(Key::Escape);
    }

    pub fn shows(&self, key: &str) -> bool {
        self.0
            .elements()
            .iter()
            .any(|e| e.key.as_deref() == Some(key) && !e.exiting)
    }

    pub fn focused(&self) -> Option<String> {
        self.0
            .elements()
            .into_iter()
            .find(|e| e.focused)
            .and_then(|e| e.key)
    }

    pub fn labels(&self) -> String {
        self.0.accessibility_json().to_string()
    }

    pub fn update(&mut self, change: impl FnOnce(&mut AppState)) {
        self.0.update(|s, _| change(s));
        self.0.frame(1.0);
    }

    pub fn receive(&mut self, event: &Event) {
        self.update(|s| s.edit_offline(|state| state.apply(event)));
    }
}
