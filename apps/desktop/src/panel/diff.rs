use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;

use mh_protocol::agents::{DiffLine, FileDiff, LineKind};
use rune::{Align, Color, El, col, el, icon, memo, row, text};

use crate::theme::Tokens;
use crate::ui::{icons, mono};

pub fn stat(t: &Tokens, additions: u32, deletions: u32, size: f32, gap: f32) -> El {
    let style = mono(size, 400.0, size * 1.45, -0.02);
    row()
        .gap(gap)
        .child(text(format!("+{additions}")).font(style).color(t.green))
        .child(text(format!("-{deletions}")).font(style).color(t.red))
}

fn version(file: &FileDiff, dark: bool) -> u64 {
    let mut hasher = DefaultHasher::new();
    (dark, file.additions, file.deletions).hash(&mut hasher);
    for line in &file.lines {
        (line.old_no, line.new_no, &line.text).hash(&mut hasher);
    }
    hasher.finish()
}

pub fn hidden_lines(file: &FileDiff) -> u32 {
    let shown = file
        .lines
        .iter()
        .filter(|line| matches!(line.kind, LineKind::Add | LineKind::Del))
        .count() as u32;
    (file.additions + file.deletions).saturating_sub(shown)
}

pub fn lines_key(path: &str) -> String {
    format!("diff-lines-{path}")
}

pub fn file(t: &Tokens, file: &FileDiff, dark: bool) -> El {
    memo(format!("diff-{}", file.path), version(file, dark), || {
        build(t, file, dark)
    })
}

fn build(t: &Tokens, file: &FileDiff, dark: bool) -> El {
    let head = if dark {
        Color::WHITE.alpha(0.022)
    } else {
        Color::srgb(0x171717).alpha(0.02)
    };
    col()
        .role("group")
        .label(file.path.clone())
        .w_full()
        .fill(t.drawer_code)
        .clip_rounded(10.0)
        .radius(10.0)
        .child(
            row()
                .h(28.0)
                .px(11.0)
                .gap(8.0)
                .center_y()
                .justify_between()
                .fill(head)
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .shrink()
                        .child(icon(&icons::FILE, 14.0).color(t.muted).a11y_hidden())
                        .child(
                            text(file.path.clone())
                                .font(mono(10.5, 500.0, 15.0, -0.02))
                                .color(t.text_2)
                                .truncate(),
                        ),
                )
                .child(stat(t, file.additions, file.deletions, 10.0, 6.0)),
        )
        .child(
            el().key(lines_key(&file.path))
                .pt(4.0)
                .pb(5.0)
                .scroll_x()
                .scroll_mouse_drag(true)
                .child(
                    col()
                        .min_w_frac(1.0)
                        .children(file.lines.iter().map(|l| line(t, l))),
                ),
        )
}

fn line(t: &Tokens, line: &DiffLine) -> El {
    let (fill, sign, sign_color, ink) = match line.kind {
        LineKind::Add => (t.diff_add_bg, "+", t.green, t.text),
        LineKind::Del => (t.diff_del_bg, "-", t.red, t.text_3),
        LineKind::Context => (Color::TRANSPARENT, "", t.muted, t.text_2),
        LineKind::Hunk => (Color::TRANSPARENT, "", t.muted, t.muted),
    };
    row()
        .h(17.0)
        .pr(11.0)
        .center_y()
        .fill(fill)
        .child(number(t, line.old_no, 0.58))
        .child(number(t, line.new_no, 0.8))
        .child(
            text(sign)
                .font(mono(10.4, 400.0, 17.0, -0.03))
                .color(sign_color)
                .w(12.0)
                .align(Align::Center),
        )
        .child(
            text(line.text.clone())
                .font(mono(10.4, 400.0, 17.0, -0.03))
                .color(ink),
        )
}

fn number(t: &Tokens, no: Option<u32>, opacity: f32) -> El {
    text(no.map(|n| n.to_string()).unwrap_or_default())
        .font(mono(9.4, 400.0, 17.0, -0.02))
        .color(t.muted)
        .opacity(opacity)
        .w(23.0)
        .pr(5.0)
        .align(Align::End)
        .a11y_hidden()
}

pub fn inline_code(source: &str) -> (String, Vec<Range<usize>>) {
    let mut plain = String::with_capacity(source.len());
    let mut code = Vec::new();
    for (i, part) in source.split('`').enumerate() {
        let start = plain.len();
        plain.push_str(part);
        if i % 2 == 1 {
            code.push(start..plain.len());
        }
    }
    (plain, code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_code_drops_the_ticks_and_keeps_the_ranges() {
        let (plain, code) = inline_code("Activa RLS en `audit_events` y `audit_exports`.");
        assert_eq!(plain, "Activa RLS en audit_events y audit_exports.");
        let marked: Vec<&str> = code.into_iter().map(|r| &plain[r]).collect();
        assert_eq!(marked, ["audit_events", "audit_exports"]);
    }

    #[test]
    fn inline_code_leaves_plain_text_alone() {
        assert_eq!(inline_code("Sin código"), ("Sin código".into(), Vec::new()));
    }
}
