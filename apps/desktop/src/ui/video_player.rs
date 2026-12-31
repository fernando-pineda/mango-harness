use std::cell::Cell;
use std::f32::consts::TAU;
use std::rc::Rc;

use rune::{
    Color, Cursor, Drag, El, Image, Key, KeyEvent, LineCap, LiveRev, Path, Phase, Player,
    PlayerState, PointerButton, Shape, SurfaceFit, Tx, canvas_with_live, col, el, icon, row, text,
};

use super::{
    Button, ButtonKind, ButtonSize, body_2_medium, caption_1_medium, caption_1_regular, icons,
    mono, sans,
};
use crate::theme::Tokens;

pub const DEFAULT_INLINE_W: f32 = 340.0;
pub const DEFAULT_INLINE_H: f32 = 192.0;
pub const MIN_INLINE_W: f32 = 260.0;
pub const MIN_INLINE_H: f32 = 136.0;
pub const MAX_INLINE_H: f32 = 260.0;
pub const CONTROLS_BAR_H: f32 = 40.0;
const PLAYER_RADIUS: f32 = 12.0;
const KEY_SEEK_STEP: f64 = 0.05;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoPhase {
    Loading { playing: bool },
    Playing,
    Paused,
    Ended,
}

impl VideoPhase {
    pub fn is_loading(self) -> bool {
        matches!(self, Self::Loading { .. })
    }

    pub fn is_playing_intent(self) -> bool {
        matches!(self, Self::Playing | Self::Loading { playing: true })
    }
}

pub fn classify_player_phase(state: &PlayerState, is_playing: bool) -> Result<VideoPhase, String> {
    match state {
        PlayerState::Failed(message) => Err(message.clone()),
        PlayerState::Loading => Ok(VideoPhase::Loading {
            playing: is_playing,
        }),
        PlayerState::Playing => Ok(VideoPhase::Playing),
        PlayerState::Ended => Ok(VideoPhase::Ended),
        PlayerState::Ready => Ok(if is_playing {
            VideoPhase::Playing
        } else {
            VideoPhase::Paused
        }),
        _ => Ok(if is_playing {
            VideoPhase::Playing
        } else {
            VideoPhase::Paused
        }),
    }
}

/// Computes the video viewport `(width, height)` constrained to `(max_w, max_h)` while keeping
/// the clip's natural aspect ratio and preventing collapse on extreme aspect ratios or narrow panes.
pub fn video_frame_size(
    natural: Option<(u32, u32)>,
    max_w: f32,
    max_h: f32,
    min_w: f32,
    min_h: f32,
    fallback: (f32, f32),
) -> (f32, f32) {
    let clamped_max_w = max_w.max(min_w);
    let clamped_max_h = max_h.max(min_h);
    let Some((nw, nh)) = natural.filter(|&(w, h)| w > 0 && h > 0) else {
        return (
            fallback.0.clamp(min_w, clamped_max_w).round(),
            fallback.1.clamp(min_h, clamped_max_h).round(),
        );
    };
    let (nw, nh) = (nw as f32, nh as f32);
    let aspect = nw / nh;
    let width_by_h = clamped_max_h * aspect;
    let (w, h) = if width_by_h <= clamped_max_w {
        let target_w = width_by_h.max(min_w).min(clamped_max_w);
        let target_h = (target_w / aspect).clamp(min_h, clamped_max_h);
        (target_w, target_h)
    } else {
        let target_w = clamped_max_w;
        let target_h = (target_w / aspect).clamp(min_h, clamped_max_h);
        (target_w, target_h)
    };
    (w.round(), h.round())
}

pub fn format_video_time(seconds: f64) -> String {
    if !seconds.is_finite() || seconds <= 0.0 {
        return "0:00".to_owned();
    }
    let total = seconds.round() as u64;
    let hours = total / 3600;
    let mins = (total % 3600) / 60;
    let secs = total % 60;
    if hours > 0 {
        format!("{hours}:{mins:02}:{secs:02}")
    } else {
        format!("{mins}:{secs:02}")
    }
}

pub fn scrub_fraction(pointer_x: f32, track_width: f32) -> f64 {
    if !pointer_x.is_finite() || !track_width.is_finite() || track_width <= 0.0 {
        return 0.0;
    }
    (pointer_x / track_width).clamp(0.0, 1.0) as f64
}

pub struct VideoPlayerLabels<'a> {
    pub badge: &'a str,
    pub play: &'a str,
    pub pause: &'a str,
    pub replay: &'a str,
    pub seek: &'a str,
    pub mute: &'a str,
    pub unmute: &'a str,
    pub no_audio: &'a str,
    pub expand: &'a str,
    pub loading: &'a str,
    pub error_title: &'a str,
    pub retry: &'a str,
    pub open_externally: &'a str,
}

pub enum VideoPlayerState<'a> {
    Idle,
    Loading {
        spinner_rev: &'a LiveRev,
        spinner_step: &'a Rc<Cell<u64>>,
    },
    Active {
        player: &'a Player,
        phase: VideoPhase,
        elapsed: f64,
        duration: Option<f64>,
        muted: bool,
        has_sound: Option<bool>,
        spinner_rev: &'a LiveRev,
        spinner_step: &'a Rc<Cell<u64>>,
    },
    Failed {
        message: String,
    },
}

type VoidAction<S> = Rc<dyn Fn(&mut S, &mut Tx)>;
type SeekAction<S> = Rc<dyn Fn(&mut S, f64, &mut Tx)>;

pub struct VideoPlayerActions<S: 'static> {
    pub on_toggle_play: VoidAction<S>,
    pub on_seek: SeekAction<S>,
    pub on_seek_fast: SeekAction<S>,
    pub on_toggle_mute: VoidAction<S>,
    pub on_expand: Option<VoidAction<S>>,
    pub on_retry: VoidAction<S>,
    pub on_open_externally: VoidAction<S>,
}

pub struct VideoPlayer<'a, S: 'static> {
    key: String,
    title: String,
    size_label: Option<String>,
    width: f32,
    height: f32,
    poster: Option<&'a Image>,
    poster_fit: SurfaceFit,
    show_border: bool,
    show_footer: bool,
    state: VideoPlayerState<'a>,
    labels: VideoPlayerLabels<'a>,
    actions: VideoPlayerActions<S>,
}

impl<'a, S: 'static> VideoPlayer<'a, S> {
    pub fn new(
        key: impl Into<String>,
        title: impl Into<String>,
        width: f32,
        height: f32,
        state: VideoPlayerState<'a>,
        labels: VideoPlayerLabels<'a>,
        actions: VideoPlayerActions<S>,
    ) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            size_label: None,
            width,
            height,
            poster: None,
            poster_fit: SurfaceFit::Fill,
            show_border: true,
            show_footer: true,
            state,
            labels,
            actions,
        }
    }

    pub fn size_label(mut self, label: Option<String>) -> Self {
        self.size_label = label;
        self
    }

    pub fn poster(mut self, poster: Option<&'a Image>, fit: SurfaceFit) -> Self {
        self.poster = poster;
        self.poster_fit = fit;
        self
    }

    pub fn border(mut self, show: bool) -> Self {
        self.show_border = show;
        self
    }

    pub fn footer(mut self, show: bool) -> Self {
        self.show_footer = show;
        self
    }

    pub fn build(self, t: &Tokens) -> El {
        match self.state {
            VideoPlayerState::Idle => self.build_idle(t),
            VideoPlayerState::Loading {
                spinner_rev,
                spinner_step,
            } => self.build_loading(t, spinner_rev, spinner_step),
            VideoPlayerState::Active {
                player,
                phase,
                elapsed,
                duration,
                muted,
                has_sound,
                spinner_rev,
                spinner_step,
            } => self.build_active(
                t,
                player,
                phase,
                elapsed,
                duration,
                muted,
                has_sound,
                spinner_rev,
                spinner_step,
            ),
            VideoPlayerState::Failed { ref message } => self.build_failed(t, message),
        }
    }

    fn build_loading(
        &self,
        t: &Tokens,
        spinner_rev: &'a LiveRev,
        spinner_step: &'a Rc<Cell<u64>>,
    ) -> El {
        let b = t.board;
        let on_surface_toggle = Rc::clone(&self.actions.on_toggle_play);
        let mut stage = el()
            .key(format!("{}-stage", self.key))
            .size(self.width, self.height)
            .fill(Color::BLACK)
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut S, tx: &mut Tx| on_surface_toggle(s, tx));
        if let Some(img) = self.poster.filter(|img| img.is_ready()) {
            stage = stage.child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .pixels_fit(img.pixels(), self.poster_fit)
                    .a11y_hidden(),
            );
        }
        stage = stage.child(
            el().key(format!("{}-loading", self.key))
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .fill(Color::BLACK.alpha(0.42))
                .center()
                .child(
                    row()
                        .px(10.0)
                        .py(6.0)
                        .radius(999.0)
                        .fill(Color::BLACK.alpha(0.72))
                        .center_y()
                        .gap(7.0)
                        .child(board_spinner_live(
                            Color::WHITE,
                            16.0,
                            spinner_rev,
                            spinner_step,
                        ))
                        .child(
                            text(self.labels.loading)
                                .font(caption_1_medium())
                                .color(Color::WHITE),
                        ),
                ),
        );
        let controls = self.build_controls(
            t,
            VideoPhase::Loading { playing: true },
            self.labels.pause,
            0.0,
            None,
            false,
            None,
        );
        let mut container = col()
            .key(self.key.clone())
            .w(self.width)
            .radius(PLAYER_RADIUS)
            .clip_rounded(PLAYER_RADIUS)
            .fill(Color::BLACK)
            .child(stage)
            .child(controls);
        if self.show_border {
            container = container.border(1.0, b.separator_border);
        }
        container
    }

    fn build_idle(&self, t: &Tokens) -> El {
        let b = t.board;
        let on_play = Rc::clone(&self.actions.on_toggle_play);
        let a11y_label = match &self.size_label {
            Some(sz) => format!("{} · {sz}", self.title),
            None => self.title.clone(),
        };

        let mut poster_btn = el()
            .key(format!("{}-poster", self.key))
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .role("button")
            .label(a11y_label)
            .help(self.labels.play)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(2.0, 0.0, b.border_focus_ring)
            .on_press(move |s: &mut S, tx: &mut Tx| on_play(s, tx));

        if let Some(img) = self.poster.filter(|img| img.is_ready()) {
            poster_btn = poster_btn.child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .pixels_fit(img.pixels(), self.poster_fit)
                    .a11y_hidden(),
            );
        }

        poster_btn = poster_btn.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .fill(Color::BLACK.alpha(0.28))
                .center()
                .child(
                    el().size(44.0, 44.0)
                        .radius(22.0)
                        .fill(Color::BLACK.alpha(0.66))
                        .border(1.0, Color::WHITE.alpha(0.18))
                        .center()
                        .child(icon(&icons::PLAY_FILL, 18.0).color(Color::WHITE)),
                )
                .a11y_hidden(),
        );

        let expand_btn = self.actions.on_expand.as_ref().map(|expand| {
            let on_expand = Rc::clone(expand);
            el().key(format!("{}-expand", self.key))
                .role("button")
                .label(self.labels.expand)
                .help(self.labels.expand)
                .size(22.0, 22.0)
                .radius(6.0)
                .center()
                .hover_fill(Color::WHITE.alpha(0.16))
                .cursor(Cursor::Pointer)
                .focusable(true)
                .focus_ring(2.0, 0.0, b.border_focus_ring)
                .child(icon(&icons::EXPAND, 12.0).color(Color::WHITE).a11y_hidden())
                .on_press(move |s: &mut S, tx: &mut Tx| on_expand(s, tx))
        });

        let footer = self.show_footer.then(|| {
            row()
                .pin(Some(8.0), None, Some(8.0), Some(8.0))
                .px(8.0)
                .py(5.0)
                .radius(8.0)
                .fill(Color::BLACK.alpha(0.64))
                .center_y()
                .justify_between()
                .gap(6.0)
                .child(
                    row()
                        .min_w(0.0)
                        .shrink()
                        .center_y()
                        .gap(6.0)
                        .child(
                            text(self.labels.badge)
                                .font(mono(9.5, 600.0, 12.0, 0.04))
                                .color(Color::WHITE.alpha(0.92))
                                .px(4.0)
                                .py(1.0)
                                .radius(4.0)
                                .fill(Color::WHITE.alpha(0.16)),
                        )
                        .child(
                            text(self.title.clone())
                                .font(sans(11.0, 500.0, 15.0, 0.0))
                                .color(Color::WHITE)
                                .truncate()
                                .shrink(),
                        ),
                )
                .child(
                    row()
                        .center_y()
                        .gap(6.0)
                        .children(self.size_label.as_ref().map(|size| {
                            text(size.clone())
                                .font(sans(10.5, 400.0, 14.0, 0.0))
                                .color(Color::WHITE.alpha(0.8))
                        }))
                        .children(expand_btn),
                )
        });

        let stage_fill =
            if self.poster_fit == SurfaceFit::Fit && self.poster.is_some_and(Image::is_ready) {
                Color::BLACK
            } else {
                b.background_tertiary_default
            };
        let mut frame = el()
            .key(self.key.clone())
            .size(self.width, self.height)
            .radius(PLAYER_RADIUS)
            .clip_rounded(PLAYER_RADIUS)
            .fill(stage_fill)
            .child(poster_btn)
            .children(footer);
        if self.show_border {
            frame = frame.border(1.0, b.separator_border);
        }
        frame
    }

    #[allow(clippy::too_many_arguments)]
    fn build_active(
        &self,
        t: &Tokens,
        player: &'a Player,
        phase: VideoPhase,
        elapsed: f64,
        duration: Option<f64>,
        muted: bool,
        has_sound: Option<bool>,
        spinner_rev: &'a LiveRev,
        spinner_step: &'a Rc<Cell<u64>>,
    ) -> El {
        let b = t.board;
        let on_surface_toggle = Rc::clone(&self.actions.on_toggle_play);
        let toggle_label = if phase.is_playing_intent() {
            self.labels.pause
        } else if matches!(phase, VideoPhase::Ended) {
            self.labels.replay
        } else {
            self.labels.play
        };

        // Keep `El::video` mounted while active (including Loading) so Rune pulls frames
        // and drives the native playback pipeline.
        let mut stage = el()
            .key(format!("{}-stage", self.key))
            .size(self.width, self.height)
            .fill(Color::BLACK)
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut S, tx: &mut Tx| on_surface_toggle(s, tx))
            .child(
                el().key(format!("{}-surface", self.key))
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .video(player, SurfaceFit::Fit)
                    .a11y_hidden(),
            );

        match phase {
            VideoPhase::Loading { .. } => {
                if let Some(img) = self.poster.filter(|img| img.is_ready()) {
                    stage = stage.child(
                        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                            .pixels_fit(img.pixels(), self.poster_fit)
                            .a11y_hidden(),
                    );
                }
                stage = stage.child(
                    el().key(format!("{}-loading", self.key))
                        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                        .fill(Color::BLACK.alpha(0.42))
                        .center()
                        .child(
                            row()
                                .px(10.0)
                                .py(6.0)
                                .radius(999.0)
                                .fill(Color::BLACK.alpha(0.72))
                                .center_y()
                                .gap(7.0)
                                .child(board_spinner_live(
                                    Color::WHITE,
                                    16.0,
                                    spinner_rev,
                                    spinner_step,
                                ))
                                .child(
                                    text(self.labels.loading)
                                        .font(caption_1_medium())
                                        .color(Color::WHITE),
                                ),
                        ),
                );
            }
            VideoPhase::Paused | VideoPhase::Ended => {
                let glyph = if matches!(phase, VideoPhase::Ended) {
                    &icons::RELOAD
                } else {
                    &icons::PLAY_FILL
                };
                stage = stage.child(
                    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                        .fill(Color::BLACK.alpha(0.22))
                        .center()
                        .child(
                            el().size(44.0, 44.0)
                                .radius(22.0)
                                .fill(Color::BLACK.alpha(0.66))
                                .border(1.0, Color::WHITE.alpha(0.18))
                                .center()
                                .child(icon(glyph, 18.0).color(Color::WHITE)),
                        )
                        .a11y_hidden(),
                );
            }
            VideoPhase::Playing => {}
        }

        let controls =
            self.build_controls(t, phase, toggle_label, elapsed, duration, muted, has_sound);

        let mut container = col()
            .key(self.key.clone())
            .w(self.width)
            .radius(PLAYER_RADIUS)
            .clip_rounded(PLAYER_RADIUS)
            .fill(Color::BLACK)
            .child(stage)
            .child(controls);
        if self.show_border {
            container = container.border(1.0, b.separator_border);
        }
        container
    }

    #[allow(clippy::too_many_arguments)]
    fn build_controls(
        &self,
        t: &Tokens,
        phase: VideoPhase,
        toggle_label: &str,
        elapsed: f64,
        duration: Option<f64>,
        muted: bool,
        has_sound: Option<bool>,
    ) -> El {
        let b = t.board;
        let playing = phase.is_playing_intent();
        let fraction = duration
            .filter(|&d| d.is_finite() && d > 0.0)
            .map_or(0.0, |d| (elapsed.max(0.0) / d).clamp(0.0, 1.0) as f32);
        let compact = self.width < 290.0;
        let time_text = match duration {
            Some(d) if d.is_finite() && d > 0.0 && !compact => {
                format!("{} / {}", format_video_time(elapsed), format_video_time(d))
            }
            _ => format_video_time(elapsed),
        };
        let fg = Color::WHITE;
        let fg_muted = Color::WHITE.alpha(0.76);
        let track_bg = Color::WHITE.alpha(0.24);
        let on_toggle = Rc::clone(&self.actions.on_toggle_play);
        let on_seek_ptr = Rc::clone(&self.actions.on_seek);
        let on_seek_drag_fast = Rc::clone(&self.actions.on_seek_fast);
        let on_seek_drag_exact = Rc::clone(&self.actions.on_seek);
        let on_seek_key = Rc::clone(&self.actions.on_seek);
        let on_mute = Rc::clone(&self.actions.on_toggle_mute);

        let play_glyph = if playing {
            &icons::PAUSE_FILL
        } else if matches!(phase, VideoPhase::Ended) {
            &icons::RELOAD
        } else {
            &icons::PLAY_FILL
        };

        let sound_disabled = has_sound == Some(false);
        let mute_label = if sound_disabled {
            self.labels.no_audio
        } else if muted {
            self.labels.unmute
        } else {
            self.labels.mute
        };
        let mute_btn = {
            let mut btn = el()
                .key(format!("{}-mute", self.key))
                .role(if sound_disabled { "img" } else { "button" })
                .label(mute_label)
                .help(mute_label)
                .size(26.0, 26.0)
                .radius(6.0)
                .center()
                .focusable(!sound_disabled)
                .focus_ring(2.0, 0.0, b.border_focus_ring)
                .child(
                    icon(
                        if muted || sound_disabled {
                            &icons::VOLUME_MUTE
                        } else {
                            &icons::VOLUME_UP
                        },
                        14.0,
                    )
                    .color(if sound_disabled { fg.alpha(0.35) } else { fg })
                    .a11y_hidden(),
                );
            if !sound_disabled {
                btn = btn
                    .cursor(Cursor::Pointer)
                    .hover_fill(fg.alpha(0.14))
                    .on_press(move |s: &mut S, tx: &mut Tx| on_mute(s, tx));
            }
            btn
        };

        let expand_btn = self.actions.on_expand.as_ref().map(|expand| {
            let on_expand = Rc::clone(expand);
            el().key(format!("{}-expand", self.key))
                .role("button")
                .label(self.labels.expand)
                .help(self.labels.expand)
                .size(26.0, 26.0)
                .radius(6.0)
                .center()
                .cursor(Cursor::Pointer)
                .hover_fill(fg.alpha(0.14))
                .focusable(true)
                .focus_ring(2.0, 0.0, b.border_focus_ring)
                .child(icon(&icons::EXPAND, 13.0).color(fg).a11y_hidden())
                .on_press(move |s: &mut S, tx: &mut Tx| on_expand(s, tx))
        });

        let bar_px = if compact { 8.0 } else { 10.0 };
        let bar_gap = if compact { 6.0 } else { 8.0 };
        let current_frac = fraction as f64;

        row()
            .key(format!("{}-controls", self.key))
            .w_full()
            .h(CONTROLS_BAR_H)
            .px(bar_px)
            .center_y()
            .gap(bar_gap)
            .fill(Color::BLACK.alpha(0.84))
            .child(
                el().key(format!("{}-play-toggle", self.key))
                    .role("button")
                    .label(toggle_label)
                    .help(toggle_label)
                    .size(26.0, 26.0)
                    .radius(6.0)
                    .center()
                    .cursor(Cursor::Pointer)
                    .hover_fill(fg.alpha(0.14))
                    .focusable(true)
                    .focus_ring(2.0, 0.0, b.border_focus_ring)
                    .child(icon(play_glyph, 14.0).color(fg).a11y_hidden())
                    .on_press(move |s: &mut S, tx: &mut Tx| on_toggle(s, tx)),
            )
            .child(
                el().key(format!("{}-scrub", self.key))
                    .role("slider")
                    .label(self.labels.seek)
                    .a11y_value(time_text.clone())
                    .grow(1.0)
                    .min_w(44.0)
                    .h(20.0)
                    .radius(4.0)
                    .center_y()
                    .cursor(Cursor::Pointer)
                    .focusable(true)
                    .focus_ring(2.0, 0.0, b.border_focus_ring)
                    .child(
                        el().w_full()
                            .h(5.0)
                            .radius(2.5)
                            .fill(track_bg)
                            .child(el().w_frac(fraction).h(5.0).radius(2.5).fill(b.accent_500)),
                    )
                    .on_any_press(move |s: &mut S, button, p, tx| {
                        if button == PointerButton::Primary {
                            on_seek_ptr(s, scrub_fraction(p.x, p.w), tx);
                        }
                    })
                    .on_drag(move |s: &mut S, drag: &mut Drag, tx| match drag.phase {
                        Phase::Move => {
                            on_seek_drag_fast(s, scrub_fraction(drag.x, drag.w), tx);
                        }
                        Phase::Down | Phase::Up => {
                            on_seek_drag_exact(s, scrub_fraction(drag.x, drag.w), tx);
                        }
                    })
                    .on_key(move |s: &mut S, event: &KeyEvent, tx| match event.key {
                        Key::Left => {
                            on_seek_key(s, (current_frac - KEY_SEEK_STEP).clamp(0.0, 1.0), tx);
                            true
                        }
                        Key::Right => {
                            on_seek_key(s, (current_frac + KEY_SEEK_STEP).clamp(0.0, 1.0), tx);
                            true
                        }
                        Key::Home => {
                            on_seek_key(s, 0.0, tx);
                            true
                        }
                        Key::End => {
                            on_seek_key(s, 1.0, tx);
                            true
                        }
                        _ => false,
                    }),
            )
            .child(
                text(time_text)
                    .font(mono(10.0, 400.0, 14.0, -0.02))
                    .color(fg_muted),
            )
            .child(mute_btn)
            .children(expand_btn)
    }

    fn build_failed(&self, t: &Tokens, detail: &str) -> El {
        let b = t.board;
        let on_retry = Rc::clone(&self.actions.on_retry);
        let on_open = Rc::clone(&self.actions.on_open_externally);
        let detail_text = detail.trim();

        let mut frame = col()
            .key(self.key.clone())
            .w(self.width)
            .min_h(self.height.min(176.0))
            .px(16.0)
            .py(16.0)
            .radius(PLAYER_RADIUS)
            .clip_rounded(PLAYER_RADIUS)
            .fill(b.background_secondary_default)
            .center()
            .gap(10.0)
            .child(
                col()
                    .items_center()
                    .gap(4.0)
                    .child(
                        icon(&icons::ERROR, 22.0)
                            .color(b.foreground_icon_error)
                            .a11y_hidden(),
                    )
                    .child(
                        text(self.labels.error_title)
                            .font(body_2_medium())
                            .color(b.text_primary),
                    )
                    .children((!detail_text.is_empty()).then(|| {
                        text(detail_text.to_owned())
                            .font(caption_1_regular())
                            .color(b.text_secondary)
                            .max_w((self.width - 32.0).max(140.0))
                            .wrap()
                    }))
                    .child(
                        text(self.title.clone())
                            .font(mono(10.5, 400.0, 14.0, -0.01))
                            .color(b.text_tertiary)
                            .max_w((self.width - 32.0).max(140.0))
                            .truncate(),
                    ),
            )
            .child(
                row()
                    .key(format!("{}-error-actions", self.key))
                    .center_y()
                    .gap(8.0)
                    .flex_wrap()
                    .justify_center()
                    .child(
                        Button::new(format!("{}-retry", self.key), self.labels.retry)
                            .kind(ButtonKind::Secondary)
                            .size(ButtonSize::Xs)
                            .leading_icon(&icons::RELOAD)
                            .build(t)
                            .on_press(move |s: &mut S, tx: &mut Tx| on_retry(s, tx)),
                    )
                    .child(
                        Button::new(
                            format!("{}-open-ext", self.key),
                            self.labels.open_externally,
                        )
                        .kind(ButtonKind::Secondary)
                        .size(ButtonSize::Xs)
                        .leading_icon(&icons::EXTERNAL)
                        .build(t)
                        .on_press(move |s: &mut S, tx: &mut Tx| on_open(s, tx)),
                    ),
            );
        if self.show_border {
            frame = frame.border(1.0, b.separator_border);
        }
        frame
    }
}

/// BoardUI-styled 3-layer orbiting spinner (faint full track + soft trailing glow + crisp leading
/// arc), updated via `LiveRev` so loading animation causes zero chat-row memo rebuilds.
pub(crate) fn board_spinner_live(
    color: Color,
    size: f32,
    rev: &LiveRev,
    step: &Rc<Cell<u64>>,
) -> El {
    let stroke = 2.0;
    let step = Rc::clone(step);
    canvas_with_live(rev, move |_, _, _| {
        let c = [size * 0.5, size * 0.5];
        let r = (size - stroke) * 0.5;
        let phase = (step.get() as f32) * 0.55;
        let full = Path::arc(c, r, 0.0, TAU);
        let tail = Path::arc(c, r, phase - TAU * 0.16, phase + TAU * 0.02);
        let head = Path::arc(c, r, phase, phase + TAU * 0.64);
        Shape::new()
            .stroke_path(&full, stroke, LineCap::Butt, color.alpha(0.15))
            .stroke_path(&tail, stroke * 1.6, LineCap::Round, color.alpha(0.32))
            .stroke_path(&head, stroke, LineCap::Round, color)
    })
    .size(size, size)
    .shrink()
    .a11y_hidden()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_short_and_long_durations_safely() {
        assert_eq!(format_video_time(0.0), "0:00");
        assert_eq!(format_video_time(-4.0), "0:00");
        assert_eq!(format_video_time(f64::NAN), "0:00");
        assert_eq!(format_video_time(f64::INFINITY), "0:00");
        assert_eq!(format_video_time(9.4), "0:09");
        assert_eq!(format_video_time(65.0), "1:05");
        assert_eq!(format_video_time(3661.0), "1:01:01");
    }

    #[test]
    fn scrub_fraction_clamps_and_guards_invalid_widths() {
        assert_eq!(scrub_fraction(50.0, 200.0), 0.25);
        assert_eq!(scrub_fraction(-10.0, 200.0), 0.0);
        assert_eq!(scrub_fraction(250.0, 200.0), 1.0);
        assert_eq!(scrub_fraction(10.0, 0.0), 0.0);
        assert_eq!(scrub_fraction(f32::NAN, 100.0), 0.0);
    }

    #[test]
    fn classifies_all_player_states() {
        assert_eq!(
            classify_player_phase(&PlayerState::Loading, true),
            Ok(VideoPhase::Loading { playing: true })
        );
        assert!(VideoPhase::Loading { playing: true }.is_playing_intent());
        assert!(!VideoPhase::Loading { playing: false }.is_playing_intent());
        assert_eq!(
            classify_player_phase(&PlayerState::Playing, true),
            Ok(VideoPhase::Playing)
        );
        assert_eq!(
            classify_player_phase(&PlayerState::Ready, false),
            Ok(VideoPhase::Paused)
        );
        assert_eq!(
            classify_player_phase(&PlayerState::Ready, true),
            Ok(VideoPhase::Playing)
        );
        assert_eq!(
            classify_player_phase(&PlayerState::Ended, false),
            Ok(VideoPhase::Ended)
        );
        assert_eq!(
            classify_player_phase(&PlayerState::Failed("codec missing".into()), false),
            Err("codec missing".into())
        );
    }

    #[test]
    fn video_frame_size_handles_landscape_portrait_and_zero_dimensions() {
        assert_eq!(
            video_frame_size(
                None,
                340.0,
                260.0,
                MIN_INLINE_W,
                MIN_INLINE_H,
                (DEFAULT_INLINE_W, DEFAULT_INLINE_H),
            ),
            (340.0, 192.0)
        );
        assert_eq!(
            video_frame_size(
                Some((1920, 1080)),
                340.0,
                260.0,
                MIN_INLINE_W,
                MIN_INLINE_H,
                (DEFAULT_INLINE_W, DEFAULT_INLINE_H),
            ),
            (340.0, 191.0)
        );
        let (pw, ph) = video_frame_size(
            Some((1080, 1920)),
            340.0,
            260.0,
            MIN_INLINE_W,
            MIN_INLINE_H,
            (DEFAULT_INLINE_W, DEFAULT_INLINE_H),
        );
        assert!((MIN_INLINE_W..=340.0).contains(&pw), "portrait w={pw}");
        assert!((MIN_INLINE_H..=260.0).contains(&ph), "portrait h={ph}");
        assert_eq!(
            video_frame_size(
                Some((0, 0)),
                340.0,
                260.0,
                MIN_INLINE_W,
                MIN_INLINE_H,
                (340.0, 192.0)
            ),
            (340.0, 192.0)
        );
    }
}
