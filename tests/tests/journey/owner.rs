use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use mh_client::{Client, Config, Endpoint};
use mh_h264::{Button, Frame, Input, Stream, keysym};
use mh_protocol::envelope::ClientKind;
use mh_protocol::{Command, Event, WorkspaceState, settings};

const PATIENCE: Duration = Duration::from_secs(20);
const RETURN: u32 = 0xff0d;
const COLOR_ERROR: u8 = 12;

fn wait<T, U>(
    what: &str,
    events: &mpsc::Receiver<T>,
    mut find: impl FnMut(Option<T>) -> Option<U>,
) -> U {
    let deadline = Instant::now() + PATIENCE;
    let mut event = None;
    loop {
        if let Some(found) = find(event) {
            return found;
        }
        let left = deadline.saturating_duration_since(Instant::now());
        let next = events.recv_timeout(left);
        event = Some(next.unwrap_or_else(|_| panic!("timed out waiting until {what}")));
    }
}

pub struct Owner {
    client: Client,
    woken: mpsc::Receiver<()>,
}

impl Owner {
    pub fn connect(endpoint: &Endpoint) -> Self {
        let (wake, woken) = mpsc::channel();
        let waker = Arc::new(move || {
            let _ = wake.send(());
        });
        let config = Config::new(endpoint.clone(), ClientKind::Desktop);
        Self {
            client: Client::connect(config, waker),
            woken,
        }
    }

    pub fn send(&mut self, command: Command) {
        self.client.send(command);
    }

    pub fn sets(&mut self, command: settings::Command) {
        let saved = Event::Settings(command.event());
        self.send(Command::Settings(command));
        self.waits("the daemon saves a setting", |events, _| {
            events.contains(&saved).then_some(())
        });
    }

    pub fn sees<T>(&mut self, what: &str, find: impl Fn(&WorkspaceState) -> Option<T>) -> T {
        self.waits(what, |_, state| find(state))
    }

    fn waits<T>(&mut self, what: &str, find: impl Fn(&[Event], &WorkspaceState) -> Option<T>) -> T {
        let client = &mut self.client;
        wait(what, &self.woken, |_| {
            let events = client.poll();
            assert_eq!(client.take_failures(), [], "until {what}");
            find(&events, client.state())
        })
    }

    pub fn watches(&mut self, agent: &str) -> Screen {
        let path = self.sees("the agent's row has a live browser", |state| {
            let mut rows = state.agents.agents.iter();
            let row = rows.find(|row| row.id == agent)?;
            Some(state.browser.session(&row.id)?.stream_path.clone())
        });
        Screen::open(self.client.endpoint().unwrap(), &path)
    }
}

pub struct Screen {
    stream: Stream,
    frames: mpsc::Receiver<Frame>,
}

impl Screen {
    fn open(endpoint: &Endpoint, path: &str) -> Self {
        let (shown, frames) = mpsc::channel();
        let stream = Stream::open(endpoint.ws(path), move |frame| {
            let _ = shown.send(frame);
        });
        Self {
            stream: stream.unwrap(),
            frames,
        }
    }

    pub fn shows(&self, what: &str, color: [u8; 3]) {
        wait(what, &self.frames, |frame| {
            let shown = frame?.rgb(20, 20);
            let mut pairs = shown.into_iter().zip(color);
            pairs
                .all(|(shown, wanted)| shown.abs_diff(wanted) <= COLOR_ERROR)
                .then_some(())
        });
    }

    pub fn click(&self, (x, y): (i32, i32)) {
        self.stream.send(Input::Move { x, y });
        for down in [true, false] {
            let button = Button::Left;
            self.stream.send(Input::Button { button, down });
        }
    }

    pub fn enter(&self, text: &str) {
        for keysym in text.chars().map(keysym::from_char).chain([RETURN]) {
            for down in [true, false] {
                self.stream.send(Input::Key { keysym, down });
            }
        }
    }
}
