mod keyboard;
#[cfg(test)]
mod tests;
mod texts;

use std::collections::HashMap;

use mh_h264::{Button, Frame, Input, Stream};
use mh_protocol::AgentId;
use mh_protocol::browser::{Controller, Session};
use rune::native_surface::{ByteFrame, ColorGamut, ColorInfo, Format, Matrix, Transfer};
use rune::{
    Cx, Drag, El, NativeSurface, Phase, PhysicalInput, PointerButton, SurfaceFit, Tx, Waker, el,
};

use crate::app::AppState;
use keyboard::Keyboard;

const INPUT: &str = "live-input";
const FULL_MIN_WIDTH: f32 = 480.0;

const VIDEO: ColorInfo = ColorInfo {
    matrix: Matrix::Bt601,
    transfer: Transfer::Srgb,
    gamut: ColorGamut::Srgb,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Thumbnail,
    Full,
}

impl Place {
    fn of(width: f32) -> Self {
        if width < FULL_MIN_WIDTH {
            Self::Thumbnail
        } else {
            Self::Full
        }
    }

    fn fit(self) -> SurfaceFit {
        match self {
            Self::Thumbnail => SurfaceFit::Fill,
            Self::Full => SurfaceFit::Fit,
        }
    }
}

#[derive(Default)]
pub struct LiveState {
    waker: Option<Waker>,
    viewers: HashMap<AgentId, Viewer>,
}

#[derive(Default)]
struct Viewer {
    surface: NativeSurface,
    stream: Option<Stream>,
    keyboard: Keyboard,
    mounted: Vec<Place>,
    shown: Vec<Place>,
}

impl LiveState {
    pub fn set_waker(&mut self, waker: Waker) {
        self.waker = Some(waker);
    }
}

impl Viewer {
    fn send(&self, inputs: impl IntoIterator<Item = Input>) {
        if let Some(stream) = &self.stream {
            inputs.into_iter().for_each(|input| stream.send(input));
        }
    }
}

pub fn view(s: &AppState, agent: &str, width: f32, height: f32, _cx: &mut Cx<AppState>) -> El {
    let place = Place::of(width);
    let frame = el().size(width, height);
    let Some(session) = s.client.state().browser.session(agent) else {
        return frame;
    };
    let [mounted, unmounted, seen] = [(); 3].map(|()| agent.to_owned());
    let mut frame = frame
        .key(format!("live-{agent}"))
        .on_mount(move |s: &mut AppState, _| mount(s, &mounted, place))
        .on_unmount(move |s: &mut AppState, tx| unmount(s, &unmounted, place, tx))
        .on_visible(move |s: &mut AppState, on, tx| show(s, &seen, place, on, tx));
    if let Some(viewer) = s.live.viewers.get(agent) {
        frame = frame.native_surface(&viewer.surface, place.fit());
    }
    if place == Place::Full && session.controller == Controller::Owner {
        frame.child(controls(session))
    } else {
        frame
    }
}

fn mount(s: &mut AppState, agent: &str, place: Place) {
    let viewer = s.live.viewers.entry(agent.to_owned()).or_default();
    viewer.mounted.push(place);
    if let Some(waker) = &s.live.waker {
        viewer.surface.set_waker(waker.clone());
    }
}

fn unmount(s: &mut AppState, agent: &str, place: Place, tx: &mut Tx) {
    show(s, agent, place, false, tx);
    if let Some(viewer) = s.live.viewers.get_mut(agent) {
        viewer.mounted.retain(|p| *p != place);
        if viewer.mounted.is_empty() {
            s.live.viewers.remove(agent);
        }
    }
}

fn show(s: &mut AppState, agent: &str, place: Place, on: bool, tx: &mut Tx) {
    tx.live_only();
    let Some(viewer) = s.live.viewers.get_mut(agent) else {
        return;
    };
    viewer.shown.retain(|p| *p != place);
    if on {
        viewer.shown.push(place);
    }
    if viewer.shown.is_empty() {
        viewer.stream = None;
    } else if viewer.stream.is_none()
        && let Some(endpoint) = s.client.endpoint()
        && let Some(session) = s.client.state().browser.session(agent)
    {
        let url = endpoint.ws(&session.stream_path);
        let surface = viewer.surface.clone();
        let mut id = 0;
        let stream = Stream::open(url, move |frame| {
            id += 1;
            paint(&surface, frame, id);
        });
        match stream {
            Ok(stream) => viewer.stream = Some(stream),
            Err(error) => s.notify(texts::not_shown(s.lang(), &error), tx),
        }
    }
}

fn paint(surface: &NativeSurface, frame: Frame, id: u64) {
    let bytes = ByteFrame::new(
        frame.width,
        frame.height,
        Format::Nv12Video,
        VIDEO,
        [frame.y, frame.uv],
    );
    surface.push_bytes(bytes, id).unwrap();
}

fn page_point(session: &Session, x: f32, y: f32, w: f32, h: f32) -> Input {
    let (page_w, page_h) = (session.width as f32, session.height as f32);
    let scale = (w / page_w).min(h / page_h);
    let at = |point: f32, view: f32, page: f32| {
        ((point - (view - page * scale) / 2.0) / scale).clamp(0.0, page - 1.0) as i32
    };
    Input::Move {
        x: at(x, w, page_w),
        y: at(y, h, page_h),
    }
}

fn button(button: PointerButton) -> Option<Button> {
    Some(match button {
        PointerButton::Primary => Button::Left,
        PointerButton::Secondary => Button::Right,
        PointerButton::Middle => Button::Middle,
        PointerButton::Back => Button::Back,
        PointerButton::Forward => Button::Forward,
        _ => return None,
    })
}

fn controls(session: &Session) -> El {
    let [moving, dragging, turning, typing, leaving] = [(); 5].map(|()| session.clone());
    el().key(INPUT)
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .focusable(true)
        .on_mount(|_: &mut AppState, tx| tx.focus(INPUT, false))
        .on_pointer_move_local(move |s: &mut AppState, at, tx| {
            send(
                s,
                &moving,
                [page_point(&moving, at.x, at.y, at.w, at.h)],
                tx,
            );
        })
        .pointer_buttons([
            PointerButton::Secondary,
            PointerButton::Middle,
            PointerButton::Back,
            PointerButton::Forward,
        ])
        .on_drag(move |s: &mut AppState, drag: &mut Drag, tx| {
            let point = page_point(&dragging, drag.x, drag.y, drag.w, drag.h);
            let click = match drag.phase {
                Phase::Move => None,
                phase => button(tx.button()).map(|button| Input::Button {
                    button,
                    down: phase == Phase::Down,
                }),
            };
            send(s, &dragging, std::iter::once(point).chain(click), tx);
        })
        .on_wheel(move |s: &mut AppState, wheel, tx| {
            let scroll = Input::Scroll {
                dx: -wheel.dx,
                dy: -wheel.dy,
            };
            send(s, &turning, [scroll], tx);
            true
        })
        .on_physical_input(move |s: &mut AppState, event, tx| {
            tx.key_fallback().is_none() && key(s, &typing, event, tx)
        })
        .on_unmount(move |s: &mut AppState, tx| release(s, &leaving, tx))
}

fn send(s: &AppState, session: &Session, inputs: impl IntoIterator<Item = Input>, tx: &mut Tx) {
    if let Some(viewer) = s.live.viewers.get(&session.agent) {
        viewer.send(inputs);
    }
    tx.live_only();
}

fn release(s: &mut AppState, session: &Session, tx: &mut Tx) {
    if let Some(viewer) = s.live.viewers.get_mut(&session.agent) {
        viewer.keyboard = Keyboard::default();
    }
    send(s, session, [Input::ReleaseAll], tx);
}

fn key(s: &mut AppState, session: &Session, event: &PhysicalInput, tx: &mut Tx) -> bool {
    if matches!(event, PhysicalInput::FocusLost) {
        release(s, session, tx);
        return false;
    }
    let Some(viewer) = s.live.viewers.get_mut(&session.agent) else {
        return false;
    };
    let inputs = viewer.keyboard.translate(event);
    if keyboard::is_paste(event) {
        let agent = session.agent.clone();
        tx.read_clipboard(move |s: &mut AppState, content, tx| {
            if let Some(viewer) = s.live.viewers.get(&agent) {
                viewer.send([Input::Paste(content.text().to_owned())]);
                viewer.send(viewer.keyboard.paste());
            }
            tx.live_only();
        });
        tx.live_only();
    } else {
        send(s, session, inputs, tx);
    }
    true
}
