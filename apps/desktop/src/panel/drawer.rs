use mh_protocol::agents::{Agent, Gate, Inspector, PullRequest, Shot, Status, VisualEvidence};
use rune::{
    Color, Cx, El, ScrollSpec, Shadow, Span, SpanBox, SpanStyle, Tx, TxHandler, col, el, icon,
    rich, row, text,
};

use super::{actions, count, diff, images, list, request, time};
use crate::app::{AppState, Drawer};
use crate::avatar;
use crate::theme::{TOPBAR_H, Tokens};
use crate::ui::{self, Button, ButtonKind, icons, mono, sans};

pub const CLOSE_KEY: &str = "drawer-close";
pub const REQUEST_KEY: &str = "drawer-request-changes";
const WIDTH: f32 = 640.0;
const SCREEN: (f32, f32) = (228.15, 493.74);
const SCREEN_PAD: f32 = 7.0;
const PHONE_W: f32 = 242.15;
const WIDE_SHOT_W: f32 = 583.0;

pub fn agent(s: &AppState) -> Option<&Agent> {
    let (Drawer::Inspector(id) | Drawer::RequestChanges(id)) = s.nav.drawer.as_ref()?;
    s.client.state().agents.agents.iter().find(|a| &a.id == id)
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> Option<El> {
    let agent = agent(s)?;
    let t = s.tokens();
    let requesting = matches!(s.nav.drawer, Some(Drawer::RequestChanges(_)));
    let now = time::ticking_now(s, cx, [agent]);
    let (body, foot) = match agent.inspector.as_ref() {
        Some(Inspector::Pr(pr)) => pr_inspector(&t, s, pr, now),
        Some(Inspector::Visual(evidence)) => visual_inspector(&t, s, agent, evidence),
        Some(Inspector::Gate(gate)) => gate_inspector(&t, s, agent, gate, now),
        Some(Inspector::Task { note }) => task_inspector(&t, agent, note, now),
        None => task_inspector(&t, agent, "", now),
    };
    let shade = if s.dark() {
        Color::BLACK.alpha(0.3)
    } else {
        Color::srgb(0x141419).alpha(0.12)
    };
    let drawer = col()
        .key("drawer")
        .role("dialog")
        .label(format!("Inspector de {}", agent.name))
        .pin(None, Some(0.0), Some(0.0), Some(0.0))
        .w(WIDTH)
        .max_w_full()
        .fill(t.drawer)
        .border_sides([0.0, 0.0, 0.0, 1.0], t.line_strong)
        .border_layout()
        .box_shadow(Shadow {
            x: -24.0,
            y: 0.0,
            blur: 64.0,
            spread: 0.0,
            color: shade,
            inset: false,
        })
        .on_press(TxHandler::any(|tx| tx.live_only()))
        .focusable(false)
        .on_escape(actions::close_drawer)
        .child(head(&t, agent))
        .child(
            col()
                .key("drawer-body")
                .grow(1.0)
                .min_h(0.0)
                .pt(14.0)
                .px(28.0)
                .pb(if requesting { 206.0 } else { 10.0 })
                .scroll(ScrollSpec::default())
                .child(body),
        )
        .child(foot)
        .children(requesting.then(|| request::view(&t, s, agent)));
    Some(
        el().key("drawer-layer")
            .pin(
                Some(0.0),
                Some(TOPBAR_H),
                Some(list::width(s, cx)),
                Some(0.0),
            )
            .clip_rounded(0.0)
            .child(
                ui::scrim("drawer-scrim", t.scrim)
                    .on_press(actions::close_drawer)
                    .focusable(false)
                    .a11y_hidden(),
            )
            .child(drawer),
    )
}

fn head(t: &Tokens, agent: &Agent) -> El {
    row()
        .h(54.0)
        .pl(28.0)
        .pr(18.0)
        .gap(12.0)
        .center_y()
        .justify_between()
        .border_sides([0.0, 0.0, 1.0, 0.0], t.line_soft)
        .child(
            row()
                .gap(10.0)
                .center_y()
                .child(avatar::agent(&agent.avatar, 32.0))
                .child(
                    text(agent.name.clone())
                        .font(sans(13.0, 600.0, 18.9, -0.006))
                        .color(t.text),
                )
                .child(list::folder(t, &agent.folder, 10.0)),
        )
        .child(
            ui::icon_button(t, CLOSE_KEY, "Cerrar inspector", &icons::CLOSE, 15.0, 30.0)
                .on_press(actions::close_drawer),
        )
}

fn foot(t: &Tokens, note: String, actions: impl IntoIterator<Item = El>) -> El {
    row()
        .h(62.0)
        .px(28.0)
        .gap(12.0)
        .center_y()
        .justify_between()
        .fill(t.drawer)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.line_soft)
        .child(
            text(note)
                .font(sans(11.0, 400.0, 16.0, 0.0))
                .color(t.muted)
                .shrink()
                .truncate(),
        )
        .child(row().gap(8.0).children(actions))
}

fn button(t: &Tokens, key: &str, label: &str, kind: ButtonKind) -> El {
    foot_button(key, label, kind).build(t).h(34.0)
}

fn foot_button(key: &str, label: &str, kind: ButtonKind) -> Button {
    Button::new(key, label).kind(kind).padding(14.0)
}

fn close_button(t: &Tokens) -> El {
    button(t, "drawer-dismiss", "Cerrar", ButtonKind::Outline).on_press(actions::close_drawer)
}

fn request_button(t: &Tokens, agent: &Agent, label: &str) -> El {
    let (id, gate) = (agent.id.clone(), agent.gate_id());
    button(t, REQUEST_KEY, label, ButtonKind::Outline).on_press(
        move |s: &mut AppState, tx: &mut Tx| {
            actions::request_changes(s, id.clone(), gate.clone(), tx);
        },
    )
}

fn approve_button(t: &Tokens, agent: &Agent, label: &str, done: String) -> El {
    let (id, gate) = (agent.id.clone(), agent.gate_id());
    foot_button("drawer-approve", label, ButtonKind::Success)
        .icon(&icons::CHECK_SMALL, 12.0)
        .build(t)
        .h(34.0)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            actions::approve(s, id.clone(), gate.clone(), done.clone(), tx);
        })
}

fn eyebrow(t: &Tokens, label: &str) -> El {
    text(label.to_uppercase())
        .font(sans(9.5, 600.0, 15.0, 0.095))
        .color(t.muted)
}

fn title(t: &Tokens, title: &str) -> El {
    text(title.to_string())
        .role("heading")
        .font(sans(21.0, 600.0, 27.0, -0.022))
        .color(t.text)
        .mt(4.0)
        .wrap()
}

fn summary(t: &Tokens, source: &str) -> El {
    let (plain, code) = diff::inline_code(source);
    let spans: Vec<Span> = code
        .iter()
        .map(|r| Span::new(r.start, r.end).mono().size(11.0).color(t.text))
        .collect();
    let chip = SpanBox::new()
        .bg(t.chip)
        .pad_x(4.0, 4.0)
        .pad_y(1.0, 1.0)
        .radius(4.0);
    code.into_iter()
        .fold(rich(plain, spans), |line, r| {
            let tight = SpanStyle::new(r.start, r.end).letter_spacing(-0.22);
            line.span_box(r, chip).span_style(tight)
        })
        .font(sans(12.5, 400.0, 19.375, 0.0))
        .color(t.text_2)
        .mt(6.0)
        .max_w(566.0)
        .wrap()
}

fn checks(t: &Tokens, tone: Color, label: String, detail: String, top: f32, height: f32) -> El {
    row()
        .h(height)
        .mt(top)
        .gap(12.0)
        .center_y()
        .justify_between()
        .child(
            row()
                .gap(7.0)
                .center_y()
                .child(icon(&icons::CHECK_CIRCLE, 15.0).color(tone).a11y_hidden())
                .child(
                    text(label)
                        .font(sans(12.0, 600.0, 17.4, -0.005))
                        .color(tone),
                ),
        )
        .child(
            text(detail.clone())
                .font(sans(11.0, 400.0, 16.0, 0.0))
                .color(t.muted)
                .shrink()
                .truncate()
                .help(detail),
        )
}

fn check_tone(t: &Tokens, passed: u32, total: u32) -> Color {
    if total == 0 {
        t.muted
    } else if passed == total {
        t.green
    } else {
        t.amber
    }
}

fn ci_label(passed: u32, total: u32) -> String {
    match total {
        0 => "Sin checks".into(),
        _ if passed == total => format!("CI en verde · {passed}/{total} checks"),
        _ => format!("CI sin verde · {passed}/{total} checks"),
    }
}

fn conflicts(pr: &PullRequest) -> String {
    match pr.mergeable {
        Some(true) => format!("Sin conflictos con {}", pr.base),
        Some(false) => format!("Con conflictos con {}", pr.base),
        None => String::new(),
    }
}

fn pr_inspector(t: &Tokens, s: &AppState, pr: &PullRequest, now: i64) -> (El, El) {
    let meta = row()
        .mt(7.0)
        .h(18.0)
        .gap(7.0)
        .center_y()
        .child(
            text(format!("PR #{}", pr.number))
                .font(mono(11.0, 600.0, 18.0, -0.02))
                .color(t.text),
        )
        .child(list::separator(t, 11.5, 0.65))
        .child(
            row()
                .gap(5.0)
                .center_y()
                .shrink()
                .child(icon(&icons::BRANCH, 13.0).color(t.muted).a11y_hidden())
                .child(
                    text(pr.branch.clone())
                        .font(mono(10.5, 400.0, 18.0, -0.025))
                        .color(t.text_3)
                        .truncate(),
                ),
        )
        .child(list::separator(t, 11.5, 0.65))
        .child(
            text(count(pr.files.len(), "archivo", "archivos"))
                .font(sans(11.5, 400.0, 18.0, 0.0))
                .color(t.muted),
        );
    let body = col()
        .child(
            row()
                .gap(16.0)
                .items_start()
                .justify_between()
                .child(
                    col()
                        .shrink()
                        .child(eyebrow(t, "Pull request"))
                        .child(title(t, &pr.title)),
                )
                .child(diff::stat(t, pr.additions, pr.deletions, 12.0, 8.0).pt(13.0)),
        )
        .child(meta)
        .child(
            col()
                .mt(14.0)
                .gap(8.0)
                .children(pr.files.iter().map(|f| diff::file(t, f, s.dark()))),
        )
        .child(checks(
            t,
            check_tone(t, pr.checks_passed, pr.checks_total),
            ci_label(pr.checks_passed, pr.checks_total),
            conflicts(pr),
            11.0,
            26.0,
        ));
    let (url, number) = (pr.url.clone(), pr.number);
    let open = foot_button("drawer-open-pr", "Open PR", ButtonKind::Primary)
        .build(t)
        .h(34.0)
        .child(
            icon(&icons::EXTERNAL, 13.0)
                .color(t.blue_btn_text)
                .a11y_hidden(),
        )
        .on_press(move |s: &mut AppState, tx: &mut Tx| actions::open_pr(s, &url, number, tx));
    let updated = time::ago(pr.updated_at, now, time::SHORT);
    (
        body,
        foot(
            t,
            format!("rama actualizada {updated}"),
            [close_button(t), open],
        ),
    )
}

fn visual_inspector(
    t: &Tokens,
    s: &AppState,
    agent: &Agent,
    evidence: &VisualEvidence,
) -> (El, El) {
    let requesting = matches!(s.nav.drawer, Some(Drawer::RequestChanges(_)));
    let pr = evidence.pr.as_ref();
    let head = row()
        .gap(7.0)
        .h(15.0)
        .center_y()
        .child(eyebrow(t, "Evidencia visual"))
        .children(
            pr.map(|pr| {
                [
                    list::separator(t, 9.5, 0.65),
                    text(format!("PR #{}", pr.number))
                        .font(mono(9.5, 600.0, 15.0, 0.01))
                        .color(t.muted),
                ]
            })
            .into_iter()
            .flatten(),
        );
    let pair = [
        evidence.before.as_ref().map(|shot| ("antes", t.red, shot)),
        Some(("después", t.green, &evidence.after)),
    ];
    let wide = pair
        .iter()
        .flatten()
        .any(|(_, _, shot)| shot.width > shot.height);
    let shots = if wide {
        col().gap(16.0)
    } else {
        row().gap(24.0).items_start().justify_center()
    };
    let shots =
        shots
            .mt(if requesting { 3.0 } else { 11.0 })
            .children(pair.into_iter().flatten().map(|(word, tone, shot)| {
                if wide {
                    shot_column(t, word, tone, shot, wide_shot(t, s, shot)).w(WIDE_SHOT_W)
                } else {
                    shot_column(t, word, tone, shot, phone_shot(s, word, shot)).w(PHONE_W)
                }
            }));
    let mut body = col()
        .child(head)
        .child(title(t, &evidence.title))
        .child(summary(t, &evidence.summary))
        .child(shots);
    let notes = evidence.notes.join(" · ");
    if evidence.checks_total > 0 {
        body = body.child(
            checks(
                t,
                check_tone(t, evidence.checks_passed, evidence.checks_total),
                format!(
                    "{}/{} checks ok",
                    evidence.checks_passed, evidence.checks_total
                ),
                notes,
                10.0,
                28.0,
            )
            .px(2.0),
        );
    } else if !notes.is_empty() {
        body = body.child(
            text(notes)
                .font(sans(11.0, 400.0, 16.0, 0.0))
                .color(t.muted)
                .mt(12.0)
                .px(2.0)
                .wrap(),
        );
    }
    let note = pr.map_or_else(String::new, |pr| {
        let files = count(evidence.files_changed as usize, "archivo", "archivos");
        format!("PR #{} · {files}", pr.number)
    });
    let done = match pr {
        Some(pr) => format!(
            "PR #{} aprobado. {} puede continuar.",
            pr.number, agent.name
        ),
        None => format!("Evidencia aprobada. {} puede continuar.", agent.name),
    };
    let approve = if pr.is_some() {
        "Approve PR"
    } else {
        "Approve"
    };
    (
        body,
        foot(
            t,
            note,
            [
                request_button(t, agent, "Pedir cambios"),
                approve_button(t, agent, approve, done),
            ],
        ),
    )
}

fn ratio(shot: &Shot) -> f32 {
    shot.height.max(1) as f32 / shot.width.max(1) as f32
}

fn wide_shot(t: &Tokens, s: &AppState, shot: &Shot) -> El {
    let height = WIDE_SHOT_W * ratio(shot);
    el().size(WIDE_SHOT_W, height)
        .radius(10.0)
        .fill(t.drawer_code)
        .child(images::image(s, &shot.path, WIDE_SHOT_W, height).radius(10.0))
}

fn phone_shot(s: &AppState, word: &str, shot: &Shot) -> El {
    let height = SCREEN.0 * ratio(shot);
    let (drop, shade) = if s.dark() {
        (26.0, Color::BLACK.alpha(0.22))
    } else {
        (24.0, Color::srgb(0x141419).alpha(0.16))
    };
    el().w_full()
        .pt(SCREEN_PAD)
        .pb(SCREEN_PAD)
        .pl(SCREEN_PAD)
        .radius(26.0)
        .fill(Color::srgb(0x252525))
        .border(1.0, Color::WHITE.alpha(0.09))
        .border_layout()
        .shadow(10.0, drop, shade)
        .child(
            el().key(format!("shot-screen-{word}"))
                .size(SCREEN.0, height.min(SCREEN.1))
                .clip_rounded(19.0)
                .scroll(ScrollSpec::default())
                .child(images::image(s, &shot.path, SCREEN.0, height)),
        )
}

fn shot_column(t: &Tokens, word: &str, tone: Color, shot: &Shot, frame: El) -> El {
    col()
        .key(format!("shot-{word}"))
        .role("figure")
        .label(format!("{word}: {}", shot.caption))
        .child(
            row()
                .h(18.0)
                .px(2.0)
                .gap(8.0)
                .center_y()
                .justify_between()
                .child(
                    row().gap(6.0).center_y().child(ui::dot(tone, 6.0)).child(
                        text(word.to_string())
                            .font(sans(12.0, 600.0, 17.4, -0.006))
                            .color(t.text),
                    ),
                )
                .child(
                    text(shot.label.clone())
                        .font(mono(9.5, 400.0, 14.0, -0.02))
                        .color(tone)
                        .shrink()
                        .truncate(),
                ),
        )
        .child(frame)
        .child(
            text(shot.caption.clone())
                .font(sans(11.0, 400.0, 15.62, 0.0))
                .color(t.muted)
                .mt(7.0)
                .px(2.0)
                .min_h(31.0)
                .wrap(),
        )
}

fn gate_inspector(t: &Tokens, s: &AppState, agent: &Agent, gate: &Gate, now: i64) -> (El, El) {
    let migration = !gate.files.is_empty() && gate.files.iter().all(|f| f.path.ends_with(".sql"));
    let label = |content: String| {
        text(content)
            .font(sans(11.5, 400.0, 16.7, 0.0))
            .color(t.muted)
    };
    let meta = row()
        .mt(9.0)
        .h(22.0)
        .gap(7.0)
        .center_y()
        .child(
            row()
                .gap(5.0)
                .center_y()
                .child(icon(&icons::CLOCK, 12.0).color(t.muted).a11y_hidden())
                .child(label("elapsed".into()))
                .child(
                    text(time::elapsed(agent, now))
                        .font(mono(10.5, 500.0, 16.0, -0.025))
                        .color(t.text_2),
                ),
        )
        .child(list::separator(t, 11.5, 1.0))
        .child(
            el().px(4.0).py(1.0).radius(4.0).fill(t.chip).child(
                text(agent.provider.clone())
                    .font(mono(10.5, 400.0, 15.2, -0.025))
                    .color(t.text),
            ),
        )
        .child(list::separator(t, 11.5, 1.0))
        .child(label(if migration {
            count(gate.files.len(), "migración", "migraciones")
        } else {
            count(gate.files.len(), "archivo", "archivos")
        }));
    let facts = gate.facts.iter().map(|fact| {
        row()
            .gap(6.0)
            .center_y()
            .child(if fact.warn {
                ui::dot(t.amber, 5.0)
            } else {
                icon(&icons::CHECK_SMALL, 12.0).color(t.muted).a11y_hidden()
            })
            .child(
                text(fact.text.clone())
                    .font(sans(11.0, 400.0, 16.0, 0.0))
                    .color(t.muted),
            )
    });
    let cut = gate.files.iter().any(|f| diff::hidden_lines(f) > 0);
    let body = col()
        .child(title(t, &gate.title))
        .child(summary(t, &gate.summary))
        .child(meta)
        .child(
            col()
                .mt(12.0)
                .gap(8.0)
                .children(gate.files.iter().map(|f| diff::file(t, f, s.dark()))),
        )
        .children(cut.then(|| {
            text("Diff recortado: hay líneas que no se muestran aquí.")
                .font(sans(11.0, 600.0, 16.0, 0.0))
                .color(t.amber)
                .mt(11.0)
        }))
        .child(row().mt(11.0).gaps(6.0, 16.0).flex_wrap().children(facts));
    let done = if migration {
        format!("Migración aprobada. {} aplicará el gate.", agent.name)
    } else {
        format!("Gate aprobado. {} puede continuar.", agent.name)
    };
    (
        body,
        foot(
            t,
            "El gate se abre al aprobar".into(),
            [
                request_button(t, agent, "Request changes"),
                approve_button(t, agent, "Approve", done),
            ],
        ),
    )
}

fn task_inspector(t: &Tokens, agent: &Agent, note: &str, now: i64) -> (El, El) {
    let value = |content: String| {
        text(content)
            .font(mono(10.5, 400.0, 16.0, -0.02))
            .color(t.text_2)
    };
    let status = row()
        .gap(6.0)
        .center_y()
        .child(status_dot(t, agent.status))
        .child(
            text(list::status_line(agent))
                .font(sans(11.5, 400.0, 16.7, 0.0))
                .color(t.text_2),
        );
    let facts = [
        ("Estado", status),
        ("Tiempo", value(time::elapsed(agent, now))),
        ("Proveedor", value(agent.provider.clone())),
        ("Carpeta", value(agent.folder.clone())),
    ];
    let count = facts.len();
    let facts = facts.into_iter().enumerate().map(|(i, (term, detail))| {
        let bottom = if i + 1 == count { 1.0 } else { 0.0 };
        row()
            .h(42.0 + 1.0 + bottom)
            .gap(20.0)
            .center_y()
            .justify_between()
            .border_sides([1.0, 0.0, bottom, 0.0], t.line_soft)
            .child(text(term).font(sans(11.5, 400.0, 16.7, 0.0)).color(t.muted))
            .child(detail)
    });
    let body = col()
        .child(
            row()
                .h(15.0)
                .gap(7.0)
                .center_y()
                .child(status_dot(t, agent.status))
                .child(eyebrow(t, &agent.folder)),
        )
        .child(title(t, &agent.task))
        .child(summary(t, note))
        .child(col().mt(18.0).children(facts));
    (
        body,
        foot(
            t,
            "El detalle vive aquí, fuera de la conversación".into(),
            [close_button(t)],
        ),
    )
}

fn status_dot(t: &Tokens, status: Status) -> El {
    ui::dot(list::status_color(t, status), 5.0)
}

#[cfg(test)]
mod tests {
    use super::ci_label;

    #[test]
    fn ci_is_green_only_when_every_check_passed() {
        assert_eq!(ci_label(9, 9), "CI en verde · 9/9 checks");
        assert_eq!(ci_label(3, 4), "CI sin verde · 3/4 checks");
        assert_eq!(ci_label(0, 0), "Sin checks");
    }
}
