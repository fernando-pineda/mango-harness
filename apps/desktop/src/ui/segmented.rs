use rune::{Cursor, El, GridTrack, Icon, el, icon, row, text};

use super::button::SLIDE;
use super::{body_medium, body_regular, shadowed};
use crate::theme::Tokens;

pub fn segmented_control(
    t: &Tokens,
    key: &str,
    label: impl Into<String>,
    selected: impl Into<Option<usize>>,
    segments: Vec<El>,
) -> El {
    let thumb = shadowed(
        el().key(format!("{key}-thumb"))
            .radius(6.0)
            .fill(t.board.segmented_control_selected_background)
            .frame_motion(SLIDE)
            .a11y_hidden(),
        &t.board.shadow_2xs,
    );
    let tracks = vec![GridTrack::max_content(); segments.len()];
    el().key(key.to_string())
        .role("radiogroup")
        .label(label.into())
        .focus_group()
        .no_focus_follows()
        .grid_columns(&tracks)
        .gap(2.0)
        .padding(4.0)
        .radius(10.0)
        .fill(t.board.segmented_control_background)
        .children(selected.into().map(|at| thumb.grid_place(at, 1, 0, 1)))
        .children(
            segments
                .into_iter()
                .enumerate()
                .map(|(at, segment)| segment.grid_place(at, 1, 0, 1)),
        )
}

pub fn segment(
    t: &Tokens,
    key: impl Into<String>,
    label: impl Into<String>,
    glyph: impl Into<Option<&'static Icon>>,
    selected: bool,
) -> El {
    let b = t.board;
    let label = label.into();
    let (font, ink) = if selected {
        (body_medium(), b.text_primary)
    } else {
        (body_regular(), b.text_secondary)
    };
    row()
        .key(key.into())
        .role("radio")
        .label(label.clone())
        .checked(selected)
        .px(10.0)
        .py(4.0)
        .gap(6.0)
        .center()
        .radius(6.0)
        .hover_group_pointer()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_selected(selected)
        .focus_ring(2.0, 0.0, b.border_focus_ring)
        .children(glyph.into().map(|glyph| {
            icon(glyph, 16.0)
                .color(ink)
                .group_color(b.text_primary)
                .group_motion(SLIDE, SLIDE)
                .a11y_hidden()
        }))
        .child(
            text(label)
                .font(font)
                .color(ink)
                .group_color(b.text_primary)
                .group_motion(SLIDE, SLIDE)
                .a11y_hidden(),
        )
}
