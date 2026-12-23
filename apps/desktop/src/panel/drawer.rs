use std::hash::{DefaultHasher, Hash, Hasher};

use mh_i18n::Text;
use mh_protocol::Command as Workspace;
use mh_protocol::agents::{
    Agent, AgentMessage, AgentMessageSender, Command as AgentCommand, Inspector, Status,
};
use mh_protocol::chat::Attachment;
use rune::{
    Align, Color, Cursor, Cx, El, GrowthSpec, HasPopup, Icon, ScrollSpec, Side, TextEdit, Tx,
    auto_grow, col, el, icon, memo, row, text,
};

use super::{actions, list, options, texts};
use crate::app::{AppState, Drawer};
use crate::avatar;
use crate::shell::{attachments, mentions, picker, texts as words, working};
use crate::theme::{TOPBAR_H, Tokens};
use crate::ui::{
    self, ButtonSize, CloseSize, ContextEntry, LinkButton, LinkKind, MenuItem, body_medium,
    body_regular, context_menu, icons, sans,
};

pub const CLOSE_KEY: &str = "drawer-close";
const WIDTH: f32 = 640.0;
const BODY_PX: f32 = 28.0;
const MAX_LINES: usize = 10;
const COMPOSER_KEY: &str = "agent-chat-composer";

pub fn agent(s: &AppState) -> Option<&Agent> {
    let Drawer::Inspector(id) = s.nav.drawer.as_ref()?;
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
    let width = WIDTH.min(room);
    let content_w = (width - 2.0 * BODY_PX).max(0.0);
    let drawer = ui::drawer(&t, "drawer", texts::chat(t.lang, &agent.name), s.dark())
        .w(width)
        .on_escape(actions::close_drawer)
        .child(head(&t, s, agent))
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .on_drop_files(attachments::attach_paths)
                .on_paste_content(attachments::on_paste)
                .child(conversation(s, &t, agent, content_w))
                .child(composer(s, &t, agent)),
        );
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
                .child(avatar::deployed_live(
                    agent,
                    &s.client.state().settings,
                    32.0,
                    &s.avatar_live,
                    s.frozen_now.is_none() && !s.disconnected() && working::is_agent_working(agent),
                ))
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
                    ui::close_button(t, CLOSE_KEY, texts::CLOSE_CHAT.get(t.lang), CloseSize::Sm)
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

struct Line<'a> {
    id: &'a str,
    sender: AgentMessageSender,
    text: &'a str,
    attachments: &'a [Attachment],
    error: Option<&'a str>,
}

struct Chat<'a> {
    s: &'a AppState,
    t: &'a Tokens,
    agent: &'a Agent,
    content_w: f32,
    working: bool,
    last_agent: Option<&'a str>,
}

impl Chat<'_> {
    fn item(&self, line: Line<'_>, index: usize, total: usize) -> El {
        let (s, t, agent) = (self.s, self.t, self.agent);
        let lang = t.lang;
        let id = line.id;
        let gap = match line.sender {
            AgentMessageSender::Owner => 2.0,
            _ if index + 1 < total => 6.0,
            _ => 0.0,
        };
        let plain = plain_text(line.text, line.error, line.attachments);
        let label = match line.sender {
            AgentMessageSender::Owner => words::your_message(lang, &plain),
            AgentMessageSender::Chief => {
                let chief = &s.client.state().settings.chief.name;
                words::message_from(lang, chief, &ui::plain(&plain))
            }
            AgentMessageSender::Agent => words::message_from(lang, &agent.name, &ui::plain(&plain)),
        };
        let shown = s.panel.agent_message_active(id);
        let hover = id.to_owned();
        let focus = id.to_owned();
        let ctx = id.to_owned();
        let item = col()
            .key(format!("agent-msg-{id}"))
            .role("listitem")
            .label(label)
            .w_full()
            .radius(8.0)
            .focusable(true)
            .focus_ring(2.0, 4.0, t.blue)
            .on_focus_within_change(move |s: &mut AppState, inside, _| {
                s.panel.focus_agent_message(&focus, inside);
            })
            .on_hover_change(move |s: &mut AppState, inside, _| {
                s.panel.hover_agent_message(&hover, inside);
            })
            .on_secondary_press(move |s: &mut AppState, press, tx| {
                let picked = ctx.clone();
                let entries = vec![
                    ContextEntry::item("copy", words::COPY.get(lang))
                        .icon(&icons::COPY)
                        .symbol("doc.on.doc"),
                    ContextEntry::item("reuse", words::REUSE.get(lang))
                        .icon(&icons::REPLY)
                        .symbol("arrowshape.turn.up.left"),
                ];
                context_menu::open(
                    s,
                    press,
                    entries,
                    move |s, picked_id, tx| match picked_id {
                        "copy" => copy_line(s, &picked, tx),
                        "reuse" => {
                            reuse_line(s, &picked);
                            tx.focus(COMPOSER_KEY, false);
                        }
                        _ => {}
                    },
                    tx,
                );
            });
        match line.sender {
            AgentMessageSender::Owner => {
                let media = (!line.attachments.is_empty())
                    .then(|| attachments::chat_media(s, t, line.attachments, true));
                let bubble = row()
                    .max_w(self.content_w * 0.82)
                    .pt(11.0)
                    .px(15.0)
                    .pb(12.0)
                    .corners([16.0, 16.0, 5.0, 16.0])
                    .fill(t.bubble)
                    .child(mentions::render_owner_text(s, t, line.text));
                item.items_end()
                    .pb(gap)
                    .child(col().items_end().gap(6.0).children(media).child(bubble))
                    .children(failure(t, id, line.error, self.content_w))
                    .child(actions_slot(shown, || self.actions(id)))
            }
            sender => {
                let writing = self.working && self.last_agent == Some(id);
                let media = (!line.attachments.is_empty())
                    .then(|| attachments::chat_media(s, t, line.attachments, false).mb(6.0));
                let body = (!line.text.is_empty() || writing)
                    .then(|| mentions::render_prose(s, t, line.text, writing, self.content_w));
                item.items_start()
                    .pb(gap)
                    .child(head_line(s, t, agent, sender))
                    .children(media)
                    .children(body)
                    .children(failure(t, id, line.error, self.content_w))
                    .child(actions_slot(shown, || self.actions(id)))
            }
        }
    }

    fn actions(&self, id: &str) -> El {
        let (s, t) = (self.s, self.t);
        let lang = t.lang;
        let copy = id.to_owned();
        let mut group = row()
            .key(format!("agent-msg-{id}-actions"))
            .role("group")
            .label(words::MESSAGE_ACTIONS.get(lang))
            .mt(2.0)
            .h(24.0)
            .px(6.0)
            .center_y()
            .gap(12.0)
            .child(
                action(t, id, "copy", words::COPY, &icons::COPY)
                    .on_press(move |s: &mut AppState, tx: &mut Tx| copy_line(s, &copy, tx)),
            );
        group = group.child(
            action(t, id, "reply", words::REPLY, &icons::REPLY)
                .on_press(|_: &mut AppState, tx: &mut Tx| tx.focus(COMPOSER_KEY, false)),
        );
        let more = id.to_owned();
        let more_key = format!("agent-msg-{id}-more");
        let mut trigger = ui::icon_button(
            t,
            more_key.clone(),
            words::MORE.get(lang),
            &icons::MORE,
            16.0,
            24.0,
        )
        .ml(-6.0)
        .expanded(s.panel.more.as_deref() == Some(id))
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if s.panel.more.is_some() {
                s.panel.close_agent_more(true);
            } else {
                s.panel.more = Some(more.clone());
                tx.focus_when_shown("agent-msg-more-quote", tx.by_keys());
            }
        });
        if s.panel.more.as_deref() == Some(id) {
            trigger = trigger.portal(ui::POPOVERS, more_menu(t, &more_key, id));
        }
        group.child(trigger)
    }
}

fn head_line(s: &AppState, t: &Tokens, agent: &Agent, sender: AgentMessageSender) -> El {
    let state = s.client.state();
    let (face, name) = match sender {
        AgentMessageSender::Chief => {
            let chief = &state.settings.chief;
            (avatar::chief(&chief.avatar, 20.0), chief.name.clone())
        }
        _ => (
            avatar::deployed(agent, &state.settings, 20.0),
            agent.name.clone(),
        ),
    };
    row().h(21.0).center_y().gap(5.0).mb(2.0).child(face).child(
        text(name)
            .font(sans(11.5, 600.0, 20.0, -0.004))
            .color(t.text_2),
    )
}

fn plain_text(text: &str, error: Option<&str>, attachments: &[Attachment]) -> String {
    let error = error.map(str::trim).filter(|e| !e.is_empty());
    if !text.is_empty() {
        match error {
            Some(err) => format!("{text}\n\n{err}"),
            None => text.to_owned(),
        }
    } else if let Some(err) = error {
        err.to_owned()
    } else if !attachments.is_empty() {
        attachments
            .iter()
            .map(|a| a.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    } else {
        String::new()
    }
}

fn failure(t: &Tokens, id: &str, error: Option<&str>, max_w: f32) -> Option<El> {
    let error = error?;
    Some(
        text(error.to_owned())
            .key(format!("agent-msg-{id}-error"))
            .role("alert")
            .font(sans(11.5, 400.0, 17.0, 0.0))
            .color(t.red)
            .max_w(max_w)
            .mt(4.0)
            .wrap()
            .wrap_anywhere(),
    )
}

fn actions_slot(shown: bool, build: impl FnOnce() -> El) -> El {
    let slot = el().h(26.0);
    if shown {
        slot.child(build())
    } else {
        slot.a11y_hidden()
    }
}

fn action(t: &Tokens, id: &str, name: &str, label: Text, glyph: &'static Icon) -> El {
    LinkButton::new(format!("agent-msg-{id}-{name}"), label.get(t.lang))
        .kind(LinkKind::Secondary)
        .size(ButtonSize::Xs)
        .leading_icon(glyph)
        .build(t)
        .h(24.0)
        .px(4.0)
}

fn more_menu(t: &Tokens, trigger: &str, id: &str) -> El {
    let quote = id.to_owned();
    let reuse = id.to_owned();
    let item = |key: &str, label: Text| {
        MenuItem::new(key, label.get(t.lang))
            .build(t)
            .role("menuitem")
    };
    let menu = ui::menu(t, "agent-msg-more", words::MORE.get(t.lang))
        .child(item("agent-msg-more-quote", words::COPY_QUOTE).on_press(
            move |s: &mut AppState, tx: &mut Tx| {
                s.panel.close_agent_more(true);
                let text = line_text(s, &quote);
                if !text.is_empty() {
                    copy_text(s, quoted(&text), tx);
                }
            },
        ))
        .child(item("agent-msg-more-reuse", words::REUSE).on_press(
            move |s: &mut AppState, tx: &mut Tx| {
                s.panel.close_agent_more(false);
                reuse_line(s, &reuse);
                tx.focus(COMPOSER_KEY, false);
            },
        ));
    let menu = ui::attach(menu, trigger, Side::Bottom, Align::Start, ui::MENU_GAP);
    ui::dismissable(menu, trigger, |s: &mut AppState, tx| {
        s.panel.close_agent_more(tx.by_keys())
    })
}

fn copy_text(s: &mut AppState, text: String, tx: &mut Tx) {
    if text.is_empty() {
        return;
    }
    tx.copy_then(text, |s: &mut AppState, result, tx| {
        if let Err(rune::CopyError::Failed(error)) = result {
            s.notify_error(words::failed(s.lang(), &error), tx);
        }
    });
    s.notify(words::COPIED.get(s.lang()), tx);
}

fn copy_line(s: &mut AppState, id: &str, tx: &mut Tx) {
    let text = line_text(s, id);
    copy_text(s, text, tx);
}

fn reuse_line(s: &mut AppState, id: &str) {
    let Some(agent_id) = agent(s).map(|a| a.id.clone()) else {
        return;
    };
    let text = line_text(s, id);
    add_below(s.panel.agent_composer_mut(&agent_id), &text);
}

fn add_below(edit: &mut TextEdit, content: &str) {
    if edit.text.trim().is_empty() {
        edit.replace_text_recorded(content);
    } else if !content.trim().is_empty() {
        edit.set_caret(edit.text.len());
        edit.insert(&format!("\n{content}"));
    }
}

fn quoted(content: &str) -> String {
    content
        .lines()
        .map(|line| format!("> {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn line_text(s: &AppState, id: &str) -> String {
    let Some(agent) = agent(s) else {
        return String::new();
    };
    if let Some(message) = agent.messages.iter().find(|m| m.id == id) {
        return message_copy_text(message);
    }
    match id {
        "task-0" => agent.task.clone(),
        "task-1" => agent.answer.clone(),
        "task-note" => match &agent.inspector {
            Some(Inspector::Task { note }) => note.trim().to_owned(),
            _ => String::new(),
        },
        _ => String::new(),
    }
}

fn message_copy_text(message: &AgentMessage) -> String {
    message
        .error
        .as_deref()
        .filter(|_| message.text.is_empty())
        .unwrap_or(&message.text)
        .to_owned()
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

fn fallback_note(agent: &Agent) -> Option<&str> {
    let Some(Inspector::Task { note }) = &agent.inspector else {
        return None;
    };
    let trimmed = note.trim();
    (!trimmed.is_empty() && !note_repeats_answer(trimmed, &agent.answer)).then_some(trimmed)
}

fn task_is_in_messages(agent: &Agent) -> bool {
    let Some(first) = agent.messages.first() else {
        return false;
    };
    matches!(
        first.sender,
        AgentMessageSender::Chief | AgentMessageSender::Owner
    ) && (first.at.abs_diff(agent.started_at) <= 1000
        || note_repeats_answer(&agent.task, &first.text))
}

fn row_layout(agent: &Agent) -> (bool, bool, Option<&str>, usize) {
    let show_task = !agent.task.trim().is_empty() && !task_is_in_messages(agent);
    let show_answer = !agent.answer.trim().is_empty()
        && !agent
            .messages
            .iter()
            .any(|m| m.sender == AgentMessageSender::Agent);
    let note = if agent.messages.is_empty() {
        fallback_note(agent)
    } else {
        None
    };
    let total = usize::from(show_task)
        + agent.messages.len()
        + usize::from(show_answer)
        + usize::from(note.is_some());
    (show_task, show_answer, note, total)
}

fn row_id_at(agent: &Agent, index: usize) -> &str {
    let (show_task, show_answer, note, _) = row_layout(agent);
    if show_task {
        if index == 0 {
            return "task-0";
        }
        let msg_idx = index - 1;
        if let Some(m) = agent.messages.get(msg_idx) {
            return &m.id;
        }
        if show_answer && msg_idx == agent.messages.len() {
            return "task-1";
        }
        if note.is_some() {
            return "task-note";
        }
    } else {
        if let Some(m) = agent.messages.get(index) {
            return &m.id;
        }
        if show_answer && index == agent.messages.len() {
            return "task-1";
        }
        if note.is_some() {
            return "task-note";
        }
    }
    ""
}

fn row_hash(
    s: &AppState,
    t: &Tokens,
    agent: &Agent,
    line: &Line<'_>,
    has_next: bool,
    writing: bool,
    content_w: f32,
) -> u64 {
    let mut h = DefaultHasher::new();
    let state = s.client.state();
    agent.id.hash(&mut h);
    agent.name.hash(&mut h);
    agent.folder.hash(&mut h);
    line.id.hash(&mut h);
    std::mem::discriminant(&line.sender).hash(&mut h);
    line.text.hash(&mut h);
    line.error.hash(&mut h);
    line.attachments.len().hash(&mut h);
    for a in line.attachments {
        a.id.hash(&mut h);
        a.name.hash(&mut h);
        a.size.hash(&mut h);
        a.path.hash(&mut h);
        std::mem::discriminant(&a.kind).hash(&mut h);
    }
    has_next.hash(&mut h);
    writing.hash(&mut h);
    s.panel.agent_message_active(line.id).hash(&mut h);
    (s.panel.more.as_deref() == Some(line.id)).hash(&mut h);
    s.dark().hash(&mut h);
    std::mem::discriminant(&t.lang).hash(&mut h);
    content_w.to_bits().hash(&mut h);
    s.mentions.targets(state).version().hash(&mut h);
    if line.sender == AgentMessageSender::Chief {
        state.settings.chief.name.hash(&mut h);
        state.settings.chief.avatar.shape.hash(&mut h);
        state.settings.chief.avatar.expression.hash(&mut h);
        state.settings.chief.avatar.color.hash(&mut h);
    } else if line.sender == AgentMessageSender::Agent {
        agent.profile_id.hash(&mut h);
        agent.avatar.shape.hash(&mut h);
        agent.avatar.color.hash(&mut h);
    }
    h.finish()
}

fn format_agent_row_key(id: &str, emit: &mut dyn FnMut(&str)) {
    const PREFIX: &str = "agent-msg-";
    if id.len() + PREFIX.len() <= 64 {
        let mut buf = [0u8; 64];
        buf[..PREFIX.len()].copy_from_slice(PREFIX.as_bytes());
        buf[PREFIX.len()..PREFIX.len() + id.len()].copy_from_slice(id.as_bytes());
        if let Ok(key) = std::str::from_utf8(&buf[..PREFIX.len() + id.len()]) {
            emit(key);
            return;
        }
    }
    emit(&format!("{PREFIX}{id}"));
}

const EST_MSG_H: f32 = 96.0;

fn conversation(_s: &AppState, t: &Tokens, agent: &Agent, content_w: f32) -> El {
    let (show_task, show_answer, note, total) = row_layout(agent);
    let version = (agent.id.as_str(), show_task, show_answer, note.is_some());
    let list = col()
        .key(format!("agent-chat-messages-{}", agent.id))
        .role("list")
        .label(words::CONVERSATION.get(t.lang))
        .focus_group()
        .w_full()
        .px(BODY_PX)
        .pt(16.0)
        .pb(8.0)
        .growth(GrowthSpec::default())
        .virtual_rows_version(version)
        .virtual_rows_key_with(
            total,
            EST_MSG_H,
            |s: &AppState, index, emit| {
                if let Some(agent) = super::drawer::agent(s) {
                    format_agent_row_key(row_id_at(agent, index), emit);
                } else {
                    emit("");
                }
            },
            move |s: &AppState, index| {
                let Some(agent) = super::drawer::agent(s) else {
                    return el();
                };
                let t = s.tokens();
                let (show_task, show_answer, note, total) = row_layout(agent);
                let is_working = matches!(agent.status, Status::Planning | Status::Running);
                let last_agent = if note.is_some() {
                    Some("task-note")
                } else if show_answer {
                    Some("task-1")
                } else {
                    agent
                        .messages
                        .iter()
                        .rfind(|m| m.sender == AgentMessageSender::Agent)
                        .map(|m| m.id.as_str())
                };
                let msg_idx = index.saturating_sub(usize::from(show_task));
                let failed_note = (agent.status == Status::Failed).then_some(note).flatten();
                let line = if show_task && index == 0 {
                    Line {
                        id: "task-0",
                        sender: AgentMessageSender::Chief,
                        text: &agent.task,
                        attachments: &[],
                        error: None,
                    }
                } else if let Some(message) = agent.messages.get(msg_idx) {
                    Line {
                        id: &message.id,
                        sender: message.sender,
                        text: &message.text,
                        attachments: &message.attachments,
                        error: message.error.as_deref(),
                    }
                } else if show_answer && msg_idx == agent.messages.len() {
                    Line {
                        id: "task-1",
                        sender: AgentMessageSender::Agent,
                        text: &agent.answer,
                        attachments: &[],
                        error: None,
                    }
                } else if let Some(note_text) = note {
                    Line {
                        id: "task-note",
                        sender: AgentMessageSender::Agent,
                        text: if failed_note.is_some() { "" } else { note_text },
                        attachments: &[],
                        error: failed_note,
                    }
                } else {
                    return el();
                };
                let writing = is_working && last_agent == Some(line.id);
                let hash = row_hash(s, &t, agent, &line, index + 1 < total, writing, content_w);
                let memo_key = format!("agent-msg-{}", line.id);
                memo(memo_key, hash, || {
                    let chat = Chat {
                        s,
                        t: &t,
                        agent,
                        content_w,
                        working: is_working,
                        last_agent,
                    };
                    chat.item(line, index, total)
                })
            },
        );
    col()
        .key("drawer-body")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .scroll(ScrollSpec::stick_bottom())
        .scroll_anchor()
        .child(list)
}

fn send_agent_chat(s: &mut AppState, agent_id: String, tx: &mut Tx) {
    let target = attachments::ComposerTarget::Agent(agent_id.clone());
    let content = s.panel.agent_composer(&agent_id).text.trim().to_string();
    if s.shell.attachments.has_uploading(&target) {
        s.notify(words::ATTACHMENTS_UPLOADING.get(s.lang()), tx);
        return;
    }
    let attached = s.shell.attachments.ready(&target);
    if content.is_empty() && attached.is_empty() {
        return;
    }
    s.client.send(Workspace::Agents(AgentCommand::SendMessage {
        agent: agent_id.clone(),
        text: content,
        attachments: attached,
    }));
    s.panel.agent_composers.remove(&agent_id);
    s.shell.attachments.clear_staged(&target);
    picker::clear_for(s, &picker::PickerTarget::Agent(agent_id));
    tx.focus(COMPOSER_KEY, false);
    tx.scroll_to_bottom("drawer-body");
}

fn composer(s: &AppState, t: &Tokens, agent: &Agent) -> El {
    let b = t.board;
    let is_working = matches!(agent.status, Status::Planning | Status::Running);
    let ph = texts::message_agent_placeholder(t.lang, &agent.name);
    let target = attachments::ComposerTarget::Agent(agent.id.clone());
    let aid_edit = agent.id.clone();
    let aid_submit = agent.id.clone();
    let aid_send = agent.id.clone();
    let target_paste = target.clone();
    let target_add = target.clone();
    let target_drop = target.clone();
    let target_col_paste = target.clone();
    let picker_target = picker::PickerTarget::Agent(agent.id.clone());
    let p_change = picker_target.clone();
    let p_caret = picker_target.clone();
    let p_key = picker_target.clone();
    let p_focus = picker_target.clone();
    let edit_state = s.panel.agent_composer(&agent.id);
    let prompt = ui::input(
        t,
        edit_state,
        body_regular(),
        words::MESSAGE.get(t.lang),
        "",
    )
    .key(COMPOSER_KEY)
    .placeholder(ph, b.text_tertiary)
    .caret_color(b.accent_500)
    .active_descendant(picker::lit_row_for(s, &picker_target))
    .wrap_anywhere()
    .w_full()
    .on_edit(move |s: &mut AppState| s.panel.agent_composer_mut(&aid_edit))
    .on_input_paste(move |s: &mut AppState, content, tx| {
        attachments::on_input_paste_for(&target_paste, s, content, tx)
    })
    .on_input_change(move |s: &mut AppState, _: &mut Tx| picker::refresh_for(s, p_change.clone()))
    .on_input_selection(move |s: &mut AppState, _: &mut Tx| {
        picker::follow_caret_for(s, p_caret.clone())
    })
    .on_input_key(move |s: &mut AppState, ev, tx: &mut Tx| picker::on_key_for(s, &p_key, ev, tx))
    .on_focus_change(move |s: &mut AppState, _, tx: &mut Tx| {
        picker::follow_focus_for(s, p_focus.clone(), tx)
    })
    .on_submit(move |s: &mut AppState, tx: &mut Tx| send_agent_chat(s, aid_submit.clone(), tx));
    let prompt = ui::with_tokens(t, prompt, edit_state);
    let mut card = ui::composer_card(t).key("agent-composer-card").child(
        col()
            .pt(2.0)
            .gap(16.0)
            .children(attachments::composer_strip_for(s, t, &target))
            .child(
                row()
                    .w_full()
                    .px(4.0)
                    .child(auto_grow(prompt, 1, MAX_LINES)),
            )
            .child(
                row()
                    .w_full()
                    .center_y()
                    .justify_between()
                    .child(
                        ui::composer_add(t, "agent-composer-add", words::ATTACH_FILES.get(t.lang))
                            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                                attachments::pick_files_for(target_add.clone(), s, tx);
                            }),
                    )
                    .child(
                        ui::composer_send(
                            t,
                            "agent-composer-send",
                            words::SEND_MESSAGE.get(t.lang),
                            false,
                        )
                        .on_press(move |s: &mut AppState, tx: &mut Tx| {
                            send_agent_chat(s, aid_send.clone(), tx)
                        }),
                    ),
            ),
    );
    if let Some(open) = s
        .shell
        .picker
        .as_ref()
        .filter(|p| p.target == picker_target)
    {
        card = card.portal(
            ui::POPOVERS,
            picker::view_for(s, t, open, "agent-composer-card"),
        );
    }

    col()
        .key("drawer-composer")
        .w_full()
        .px(BODY_PX)
        .pt(6.0)
        .pb(16.0)
        .on_drop_files(move |s: &mut AppState, paths, tx| {
            attachments::attach_paths_for(&target_drop, s, paths, tx);
        })
        .on_paste_content(move |s: &mut AppState, content, tx| {
            attachments::on_paste_for(&target_col_paste, s, content, tx);
        })
        .children(is_working.then(|| {
            el().pb(8.0).pl(4.0).child(working::agent_activity_row(
                s,
                t,
                &agent.name,
                agent.activity.as_ref(),
                false,
            ))
        }))
        .child(card)
}
