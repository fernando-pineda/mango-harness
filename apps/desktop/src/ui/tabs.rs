use rune::{Cursor, El, GridTrack, col, el, text};

use super::button::SLIDE;
use super::{body_medium, body_regular};
use crate::theme::Tokens;

pub fn tab_list(
    t: &Tokens,
    key: &str,
    label: impl Into<String>,
    selected: usize,
    tabs: Vec<El>,
) -> El {
    let b = t.board;
    let tracks = vec![GridTrack::max_content(); tabs.len()];
    let underline = el()
        .key(format!("{key}-underline"))
        .h(2.0)
        .self_end()
        .mb(-1.0)
        .fill(b.accent_600)
        .frame_motion(SLIDE)
        .a11y_hidden();
    col()
        .key(key.to_string())
        .role("tablist")
        .w_full()
        .label(label.into())
        .focus_group()
        .grid_columns(&tracks)
        .gap(4.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], b.separator_border)
        .border_layout()
        .children(
            tabs.into_iter()
                .enumerate()
                .map(|(at, tab)| tab.grid_place(at, 1, 0, 1)),
        )
        .child(underline.grid_place(selected, 1, 0, 1))
}

pub fn underline_tab(
    t: &Tokens,
    key: impl Into<String>,
    label: impl Into<String>,
    selected: bool,
) -> El {
    let b = t.board;
    let label = label.into();
    let (font, ink) = if selected {
        (body_medium(), b.accent_600)
    } else {
        (body_regular(), b.text_primary)
    };
    el().key(key.into())
        .role("tab")
        .label(label.clone())
        .checked(selected)
        .px(10.0)
        .py(8.0)
        .center()
        .radius(4.0)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_selected(selected)
        .press_on_down()
        .focus_ring(2.0, 0.0, b.border_focus_ring)
        .child(text(label).font(font).color(ink).a11y_hidden())
}
