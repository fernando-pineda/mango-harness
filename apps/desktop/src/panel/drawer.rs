use std::iter;

use mh_i18n::{Text, Units, ago};
use mh_protocol::Command as Workspace;
use mh_protocol::agents::{
    Agent, AgentMessage, AgentMessageSender, Command as AgentCommand, Gate, Inspector, PullRequest,
    Shot, Status, VisualEvidence,
};
use rune::{
    Align, Color, Cursor, Cx, El, HasPopup, ScrollSpec, Side, Span, SpanBox, SpanStyle, TextEdit,
    Tx, auto_grow, col, el, icon, rich, row, text,
};

use super::{actions, diff, enlarged, images, list, options, request, texts, time, voice};
use crate::app::{AppState, Drawer};
use crate::avatar;
use crate::shell::{attachments, mentions, working};
use crate::theme::{TOPBAR_H, Tokens};
use crate::ui::{
    self, Button, ButtonKind, ButtonSize, CloseSize, ContextEntry, DotTone, body_medium,
    body_regular, context_menu, icons, mono, sans,
};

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

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let beside = list::width(s, cx);
    let room = cx.window_width() - beside - 2.0 * ui::DRAWER_INSET;
    let layer = el()
        .key("drawer-layer")
        .pin(Some(0.0), Some(TOPBAR_H), Some(beside), Some(0.0))
        .clip_rounded(0.0);
    let Some(agent) = agent(s) else {
        return layer;
    };
    let t = s.tokens();
    let requesting = matches!(s.nav.drawer, Some(Drawer::RequestChanges(_)));
    let now = time::ticking_now(s, cx, [agent]);
    let (body, foot) = match agent.inspector.as_ref() {
        Some(Inspector::Pr(pr)) => pr_inspector(&t, s, agent, pr, now),
        Some(Inspector::Visual(evidence)) => visual_inspector(&t, s, agent, evidence),
        Some(Inspector::Gate(gate)) => gate_inspector(&t, s, agent, gate, now),
        Some(Inspector::Task { note }) => task_inspector(&t, s, agent, note, now),
        None => task_inspector(&t, s, agent, "", now),
    };
    let drawer = ui::drawer(
        &t,
        "drawer",
        texts::inspector(t.lang, &agent.name),
        s.dark(),
    )
    .w(WIDTH.min(room))
    .on_escape(actions::close_drawer)
    .child(head(&t, s, agent))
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
    let backdrop = ui::drawer_backdrop("drawer-scrim")
        .on_press(actions::close_drawer)
        .focusable(false)
        .a11y_hidden();
    layer.child(backdrop).child(drawer)
}

fn head(t: &Tokens, s: &AppState, agent: &Agent) -> El {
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
                .child(avatar::deployed(agent, &s.client.state().settings, 32.0))
                .child(
                    text(agent.name.clone())
                        .font(body_medium())
                        .color(t.board.text_primary),
                )
                .child(list::folder(t, &agent.folder, 10.0)),
        )
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(effort_trigger(t, s, agent))
                .children(options::button(t, s, agent))
                .child(
                    ui::close_button(
                        t,
                        CLOSE_KEY,
                        texts::CLOSE_INSPECTOR.get(t.lang),
                        CloseSize::Sm,
                    )
                    .on_press(actions::close_drawer),
                ),
        )
}

fn effort_trigger(t: &Tokens, s: &AppState, agent: &Agent) -> El {
    let b = t.board;
    let current = agent
        .effort
        .as_deref()
        .filter(|e| !e.is_empty())
        .or_else(|| {
            let chief = &s.client.state().settings.chief.effort;
            (!chief.is_empty()).then_some(chief.as_str())
        })
        .unwrap_or("high");
    let effort_title = texts::EFFORT.get(t.lang);
    let shown = ui::effort_label(t.lang, current);
    let open = s.panel.effort_open;
    let trigger_key = "drawer-effort";
    let mut trigger = row()
        .key(trigger_key)
        .role("button")
        .label(format!("{effort_title}: {shown}"))
        .help(effort_title)
        .has_popup(HasPopup::Menu)
        .expanded(open)
        .h(28.0)
        .pl(8.0)
        .pr(6.0)
        .gap(4.0)
        .center_y()
        .radius(8.0)
        .fill(if open {
            b.background_primary_hover
        } else {
            Color::TRANSPARENT
        })
        .hover_fill(b.background_primary_hover)
        .border(1.0, b.border_button_default)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 0.0, b.border_focus_ring)
        .child(ui::provider_icon(t, &agent.provider, 12.0))
        .child(
            text(shown)
                .font(ui::body_2_medium())
                .color(b.text_secondary)
                .a11y_hidden(),
        )
        .child(
            icon(&icons::CHEVRON_DOWN_SMALL, 14.0)
                .color(b.foreground_icon_secondary)
                .a11y_hidden(),
        )
        .on_press(|s: &mut AppState| s.panel.effort_open = !s.panel.effort_open);
    if open {
        let reported = s
            .client
            .state()
            .providers
            .providers
            .iter()
            .find(|p| p.id == agent.provider)
            .map(|p| p.efforts.as_slice())
            .unwrap_or(&[]);
        let levels = ui::effort_levels(reported);
        let agent_id = agent.id.clone();
        let panel = ui::popover(t, "drawer-effort-menu", effort_title)
            .w(248.0)
            .padding(6.0)
            .child(ui::effort_slider(
                t,
                "drawer-effort-step",
                &levels,
                current,
                220.0,
                move |s: &mut AppState, effort: String| {
                    s.client.send(Workspace::Agents(AgentCommand::SetEffort {
                        agent: agent_id.clone(),
                        effort,
                    }));
                },
            ));
        let panel = ui::attach(panel, trigger_key, Side::Bottom, Align::End, ui::MENU_GAP);
        let panel = ui::dismissable(panel, trigger_key, |s: &mut AppState, _| {
            s.panel.effort_open = false;
        });
        trigger = trigger.portal(ui::POPOVERS, panel);
    }
    trigger
}

pub fn has_review(agent: &Agent) -> bool {
    !matches!(agent.inspector, None | Some(Inspector::Task { .. }))
}

pub fn takes_messages(agent: &Agent) -> bool {
    let _ = agent;
    true
}

fn answer(t: &Tokens, agent: &Agent) -> Option<El> {
    (!agent.answer.is_empty()).then(|| {
        col()
            .key("drawer-answer")
            .mt(18.0)
            .mb(7.0)
            .gap(6.0)
            .child(eyebrow(t, texts::LAST_ANSWER.get(t.lang)))
            .child(ui::markdown(t, &agent.answer, false))
    })
}

fn approved(t: &Tokens, agent: &Agent) -> Option<El> {
    agent.approved.then(|| {
        row()
            .gap(6.0)
            .center_y()
            .child(
                icon(&icons::CHECK_CIRCLE, 16.0)
                    .color(t.green)
                    .a11y_hidden(),
            )
            .child(
                text(texts::APPROVED.get(t.lang))
                    .font(sans(12.0, 600.0, 17.4, -0.005))
                    .color(t.green),
            )
    })
}

fn foot(
    t: &Tokens,
    decision: Option<El>,
    note: String,
    actions: impl IntoIterator<Item = El>,
) -> El {
    row()
        .h(62.0)
        .px(28.0)
        .gap(12.0)
        .center_y()
        .justify_between()
        .fill(t.drawer)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.line_soft)
        .child(
            row()
                .shrink()
                .min_w(0.0)
                .gap(10.0)
                .center_y()
                .children(decision)
                .child(
                    text(note)
                        .font(sans(11.0, 400.0, 16.0, 0.0))
                        .color(t.muted)
                        .shrink()
                        .truncate(),
                ),
        )
        .child(row().gap(8.0).children(actions))
}

fn review_note(s: &AppState, agent: &Agent, note: String) -> String {
    voice::status(s, &agent.id).map_or(note, |told| told.get(s.lang()).into())
}

fn foot_button(t: &Tokens, key: &str, label: Text, kind: ButtonKind) -> Button {
    Button::new(key, label.get(t.lang))
        .kind(kind)
        .size(ButtonSize::Small)
}

fn close_button(t: &Tokens) -> El {
    foot_button(t, "drawer-dismiss", texts::CLOSE, ButtonKind::Secondary)
        .build(t)
        .on_press(actions::close_drawer)
}

fn request_button(t: &Tokens, agent: &Agent) -> El {
    let (id, gate) = (agent.id.clone(), agent.gate_id());
    let label = if has_review(agent) {
        texts::REQUEST
    } else {
        texts::REPLY
    };
    foot_button(t, REQUEST_KEY, label, ButtonKind::Secondary)
        .build(t)
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            actions::request_changes(s, id.clone(), gate.clone(), tx);
        })
}

fn approve_button(t: &Tokens, agent: &Agent, label: Text, done: String) -> El {
    let (id, gate) = (agent.id.clone(), agent.gate_id());
    foot_button(t, "drawer-approve", label, ButtonKind::Primary)
        .leading_icon(&icons::CHECK)
        .build(t)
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
                .child(icon(&icons::CHECK_CIRCLE, 16.0).color(tone).a11y_hidden())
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

fn pr_inspector(t: &Tokens, s: &AppState, agent: &Agent, pr: &PullRequest, now: i64) -> (El, El) {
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
                .child(icon(&icons::BRANCH, 14.0).color(t.muted).a11y_hidden())
                .child(
                    text(pr.branch.clone())
                        .font(mono(10.5, 400.0, 18.0, -0.025))
                        .color(t.text_3)
                        .truncate(),
                ),
        )
        .child(list::separator(t, 11.5, 0.65))
        .child(
            text(texts::files(t.lang, pr.files.len()))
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
                        .child(eyebrow(t, texts::PULL_REQUEST.get(t.lang)))
                        .child(title(t, &pr.title)),
                )
                .child(diff::stat(t, pr.additions, pr.deletions, 12.0, 8.0).pt(13.0)),
        )
        .child(meta)
        .children(answer(t, agent))
        .child(
            col()
                .mt(14.0)
                .gap(8.0)
                .children(pr.files.iter().map(|f| diff::file(t, f, s.dark()))),
        )
        .child(checks(
            t,
            check_tone(t, pr.checks_passed, pr.checks_total),
            texts::ci(t.lang, pr.checks_passed, pr.checks_total),
            pr.mergeable.map_or_else(String::new, |mergeable| {
                texts::conflicts(t.lang, mergeable, &pr.base)
            }),
            11.0,
            26.0,
        ));
    let (url, number) = (pr.url.clone(), pr.number);
    let open = foot_button(t, "drawer-open-pr", texts::OPEN_PR, ButtonKind::Primary)
        .trailing_icon(&icons::EXTERNAL)
        .build(t)
        .on_press(move |s: &mut AppState, tx: &mut Tx| actions::open_pr(s, &url, number, tx));
    let updated = ago(t.lang, Units::Short, pr.updated_at, now);
    (
        body,
        foot(
            t,
            approved(t, agent),
            review_note(s, agent, texts::branch_updated(t.lang, &updated)),
            [close_button(t), request_button(t, agent), open],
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
        .child(eyebrow(t, texts::EVIDENCE.get(t.lang)))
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
        evidence
            .before
            .as_ref()
            .map(|shot| ("before", texts::BEFORE, DotTone::Red, shot)),
        Some(("after", texts::AFTER, DotTone::Green, &evidence.after)),
    ];
    let wide = pair
        .iter()
        .flatten()
        .any(|(.., shot)| shot.width > shot.height);
    let shots = if wide {
        col().gap(16.0)
    } else {
        row().gap(24.0).items_start().justify_center()
    };
    let shots =
        shots
            .mt(if requesting { 3.0 } else { 11.0 })
            .children(pair.into_iter().flatten().map(|(key, word, tone, shot)| {
                let (frame, width) = if wide {
                    (wide_shot(t, s, shot), WIDE_SHOT_W)
                } else {
                    (phone_shot(s, key, shot), PHONE_W)
                };
                let opener = format!("enlarge-{key}-{}", shot.path);
                let caption = format!("{}: {}", word.get(t.lang), shot.caption);
                let frame = enlarged::opener(s, frame, opener, &shot.path, &caption);
                shot_column(t, word, tone, shot, frame)
                    .w(width)
                    .key(format!("shot-{key}"))
            }));
    let mut body = col()
        .child(head)
        .child(title(t, &evidence.title))
        .child(summary(t, &evidence.summary))
        .children(answer(t, agent))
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
        let files = texts::files(t.lang, evidence.files_changed as usize);
        format!("PR #{} · {files}", pr.number)
    });
    let done = match pr {
        Some(pr) => texts::pr_approved(t.lang, pr.number, &agent.name),
        None => texts::evidence_approved(t.lang, &agent.name),
    };
    let approve = if pr.is_some() {
        texts::APPROVE_PR
    } else {
        texts::APPROVE
    };
    (
        body,
        foot(
            t,
            approved(t, agent),
            review_note(s, agent, note),
            iter::once(request_button(t, agent))
                .chain((!agent.approved).then(|| approve_button(t, agent, approve, done))),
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

fn phone_shot(s: &AppState, key: &str, shot: &Shot) -> El {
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
            el().key(format!("shot-screen-{key}"))
                .size(SCREEN.0, height.min(SCREEN.1))
                .clip_rounded(19.0)
                .scroll(ScrollSpec::default())
                .child(images::image(s, &shot.path, SCREEN.0, height)),
        )
}

fn shot_column(t: &Tokens, word: Text, tone: DotTone, shot: &Shot, frame: El) -> El {
    let word = word.get(t.lang);
    col()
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
                    row()
                        .gap(6.0)
                        .center_y()
                        .child(ui::status_dot(t, tone))
                        .child(
                            text(word)
                                .font(sans(12.0, 600.0, 17.4, -0.006))
                                .color(t.text),
                        ),
                )
                .child(
                    text(shot.label.clone())
                        .font(mono(9.5, 400.0, 14.0, -0.02))
                        .color(tone.color(t))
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
                .child(icon(&icons::CLOCK, 14.0).color(t.muted).a11y_hidden())
                .child(label(texts::ELAPSED.get(t.lang).into()))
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
            texts::migrations(t.lang, gate.files.len())
        } else {
            texts::files(t.lang, gate.files.len())
        }));
    let facts = gate.facts.iter().map(|fact| {
        let mark = if fact.warn {
            ui::status_dot(t, DotTone::Yellow)
        } else {
            icon(&icons::CHECK, 14.0).color(t.muted).a11y_hidden()
        };
        row()
            .max_w_frac(1.0)
            .gap(6.0)
            .items_start()
            .child(row().h(16.0).center_y().child(mark))
            .child(
                text(fact.text.clone())
                    .font(sans(11.0, 400.0, 16.0, 0.0))
                    .color(t.muted)
                    .shrink()
                    .wrap(),
            )
    });
    let cut = gate.files.iter().any(|f| diff::hidden_lines(f) > 0);
    let body = col()
        .child(title(t, &gate.title))
        .child(summary(t, &gate.summary))
        .child(meta)
        .children(answer(t, agent))
        .child(
            col()
                .mt(12.0)
                .gap(8.0)
                .children(gate.files.iter().map(|f| diff::file(t, f, s.dark()))),
        )
        .children(cut.then(|| {
            text(texts::CUT_DIFF.get(t.lang))
                .font(sans(11.0, 600.0, 16.0, 0.0))
                .color(t.amber)
                .mt(11.0)
        }))
        .child(row().mt(11.0).gaps(6.0, 16.0).flex_wrap().children(facts));
    let done = if migration {
        texts::migration_approved(t.lang, &agent.name)
    } else {
        texts::gate_approved(t.lang, &agent.name)
    };
    (
        body,
        foot(
            t,
            None,
            review_note(s, agent, texts::GATE_NOTE.get(t.lang).into()),
            [
                request_button(t, agent),
                approve_button(t, agent, texts::APPROVE, done),
            ],
        ),
    )
}

fn send_agent_chat(s: &mut AppState, agent_id: String, tx: &mut Tx) {
    let content = s.panel.agent_composer.text.trim().to_string();
    if s.shell.attachments.has_uploading() {
        s.notify(crate::shell::texts::ATTACHMENTS_UPLOADING.get(s.lang()), tx);
        return;
    }
    let attached = s.shell.attachments.ready();
    if content.is_empty() && attached.is_empty() {
        return;
    }
    s.client.send(Workspace::Agents(AgentCommand::SendMessage {
        agent: agent_id,
        text: content,
        attachments: attached,
    }));
    s.panel.agent_composer = TextEdit::default();
    s.shell.attachments.clear_staged();
    tx.focus("agent-chat-composer", false);
    tx.scroll_to_bottom("drawer-body");
}

fn note_repeats_answer(note: &str, answer: &str) -> bool {
    let note = note.trim();
    let answer = answer.trim();
    if note.is_empty() || answer.is_empty() {
        return false;
    }
    let clean = note.trim_end_matches("...").trim_end_matches('…').trim();
    !clean.is_empty() && answer.starts_with(clean)
}

fn task_inspector(t: &Tokens, s: &AppState, agent: &Agent, note: &str, _now: i64) -> (El, El) {
    let b = t.board;
    let state = s.client.state();
    let is_working = matches!(agent.status, Status::Planning | Status::Running);

    let fallback_messages: Vec<AgentMessage> = if agent.messages.is_empty() {
        let mut msgs = Vec::new();
        if !agent.task.trim().is_empty() {
            msgs.push(AgentMessage {
                id: "task-0".into(),
                sender: AgentMessageSender::Chief,
                text: agent.task.clone(),
                at: agent.started_at,
                attachments: Vec::new(),
                error: None,
            });
        }
        let has_answer = !agent.answer.trim().is_empty();
        if has_answer {
            msgs.push(AgentMessage {
                id: "task-1".into(),
                sender: AgentMessageSender::Agent,
                text: agent.answer.clone(),
                at: agent.finished_at.unwrap_or(agent.started_at),
                attachments: Vec::new(),
                error: None,
            });
        }
        let trimmed_note = note.trim();
        if !trimmed_note.is_empty() && !note_repeats_answer(trimmed_note, &agent.answer) {
            msgs.push(AgentMessage {
                id: "task-note".into(),
                sender: AgentMessageSender::Agent,
                text: String::new(),
                at: agent.finished_at.unwrap_or(agent.started_at),
                attachments: Vec::new(),
                error: Some(trimmed_note.to_owned()),
            });
        }
        msgs
    } else {
        agent.messages.clone()
    };

    let lang = t.lang;
    let last_agent = fallback_messages
        .iter()
        .rfind(|m| m.sender == AgentMessageSender::Agent)
        .map(|m| m.id.as_str());
    let mut stream = col().w_full().gap(14.0).pb(8.0);
    for msg in &fallback_messages {
        let copy_val = msg
            .error
            .as_deref()
            .filter(|_| msg.text.is_empty())
            .unwrap_or(&msg.text)
            .to_owned();
        let row_el = match msg.sender {
            AgentMessageSender::Owner => col()
                .w_full()
                .items_end()
                .gap(6.0)
                .children(
                    (!msg.attachments.is_empty())
                        .then(|| attachments::chat_media(s, t, &msg.attachments, true)),
                )
                .child(
                    row()
                        .max_w(500.0)
                        .pt(10.0)
                        .px(14.0)
                        .pb(11.0)
                        .corners([16.0, 16.0, 5.0, 16.0])
                        .fill(t.bubble)
                        .child(mentions::render_owner_text(s, t, &msg.text)),
                ),
            AgentMessageSender::Chief => col()
                .w_full()
                .items_start()
                .gap(4.0)
                .child(
                    row()
                        .center_y()
                        .gap(6.0)
                        .child(avatar::chief(&state.settings.chief.avatar, 18.0))
                        .child(
                            text(state.settings.chief.name.clone())
                                .font(sans(11.5, 600.0, 18.0, -0.004))
                                .color(t.text_2),
                        ),
                )
                .children(
                    (!msg.attachments.is_empty())
                        .then(|| attachments::chat_media(s, t, &msg.attachments, false)),
                )
                .child(mentions::render_prose(s, t, &msg.text, false, 560.0)),
            AgentMessageSender::Agent => col()
                .w_full()
                .items_start()
                .gap(4.0)
                .child(
                    row()
                        .center_y()
                        .gap(6.0)
                        .child(avatar::deployed(agent, &state.settings, 18.0))
                        .child(
                            text(agent.name.clone())
                                .font(sans(11.5, 600.0, 18.0, -0.004))
                                .color(t.text_2),
                        ),
                )
                .children(
                    (!msg.attachments.is_empty())
                        .then(|| attachments::chat_media(s, t, &msg.attachments, false)),
                )
                .children((!msg.text.is_empty()).then(|| {
                    mentions::render_prose(
                        s,
                        t,
                        &msg.text,
                        is_working && last_agent == Some(msg.id.as_str()),
                        560.0,
                    )
                }))
                .children(msg.error.as_ref().map(|err| {
                    text(err.clone())
                        .font(sans(11.5, 400.0, 17.0, 0.0))
                        .color(t.red)
                        .wrap()
                })),
        };
        stream = stream.child(
            row_el.on_secondary_press(move |s: &mut AppState, press, tx| {
                let copied = copy_val.clone();
                let entries = vec![
                    ContextEntry::item("copy", crate::shell::texts::COPY.get(lang))
                        .icon(&icons::COPY)
                        .symbol("doc.on.doc"),
                ];
                context_menu::open(
                    s,
                    press,
                    entries,
                    move |s, picked, tx| {
                        if picked == "copy" && !copied.is_empty() {
                            tx.copy_then(copied.clone(), |_: &mut AppState, _, _| {});
                            s.notify(crate::shell::texts::COPIED.get(s.lang()), tx);
                        }
                    },
                    tx,
                );
            }),
        );
    }

    let ph = texts::message_agent_placeholder(t.lang, &agent.name);
    let aid_submit = agent.id.clone();
    let aid_send = agent.id.clone();
    let prompt = ui::input(
        t,
        &s.panel.agent_composer,
        body_regular(),
        crate::shell::texts::MESSAGE.get(t.lang),
        "",
    )
    .key("agent-chat-composer")
    .placeholder(ph, b.text_tertiary)
    .caret_color(b.accent_500)
    .wrap_anywhere()
    .w_full()
    .on_edit(|s: &mut AppState| &mut s.panel.agent_composer)
    .on_input_paste(attachments::on_input_paste)
    .on_submit(move |s: &mut AppState, tx: &mut Tx| send_agent_chat(s, aid_submit.clone(), tx));

    let composer_box = col()
        .w_full()
        .px(24.0)
        .pt(8.0)
        .pb(14.0)
        .fill(t.drawer)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.line_soft)
        .children(is_working.then(|| {
            el().pb(8.0).pl(4.0).child(working::agent_activity_row(
                s,
                t,
                &agent.name,
                agent.activity.as_ref(),
                false,
            ))
        }))
        .child(
            ui::composer_card(t).child(
                col()
                    .pt(2.0)
                    .gap(10.0)
                    .children(attachments::composer_strip(s, t))
                    .child(row().w_full().px(4.0).child(auto_grow(prompt, 1, 6)))
                    .child(
                        row()
                            .w_full()
                            .center_y()
                            .justify_between()
                            .child(
                                ui::composer_add(
                                    t,
                                    "agent-composer-add",
                                    crate::shell::texts::ATTACH_FILES.get(t.lang),
                                )
                                .on_press(attachments::pick_files),
                            )
                            .child(
                                ui::composer_send(
                                    t,
                                    "agent-composer-send",
                                    crate::shell::texts::SEND_MESSAGE.get(t.lang),
                                    false,
                                )
                                .on_press(
                                    move |s: &mut AppState, tx: &mut Tx| {
                                        send_agent_chat(s, aid_send.clone(), tx)
                                    },
                                ),
                            ),
                    ),
            ),
        );

    let body = col()
        .w_full()
        .on_drop_files(attachments::attach_paths)
        .on_paste_content(attachments::on_paste)
        .child(stream);
    (body, composer_box)
}
