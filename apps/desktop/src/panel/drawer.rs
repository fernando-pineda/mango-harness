use mh_i18n::Text;
use mh_protocol::Command as Workspace;
use mh_protocol::agents::{
    Agent, AgentMessage, AgentMessageSender, Command as AgentCommand, Inspector, Status, ToolCall,
};
use mh_protocol::chat::Attachment;
use mh_protocol::{AgentId, UnixMs};
use rune::{
    Align, Cx, El, GrowthSpec, Icon, ScrollSpec, Side, TextEdit, Tx, auto_grow, col, el, memo, row,
    spacer, text,
};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;

use super::{ProgressPopover, SubagentsPopover, actions, agent_cards, bots, list, progress, texts};
use crate::app::{AppState, Drawer};
use crate::avatar;
use crate::shell::{
    attachments, mentions, picker,
    recording::{self, RecordingTarget},
    texts as words, working,
};
use crate::theme::{TOPBAR_H, Tokens};
use crate::ui::provider_picker::{self, PickerLabels, PickerSpec, TriggerStyle};
use crate::ui::{
    self, ButtonSize, CloseSize, ContextEntry, LinkButton, LinkKind, MenuItem, body_medium,
    body_regular, context_menu, icons, sans,
};

pub const CLOSE_KEY: &str = "drawer-close";
const WIDTH: f32 = 640.0;
const BODY_PX: f32 = 28.0;
const MAX_LINES: usize = 10;
pub(crate) const COMPOSER_KEY: &str = "agent-chat-composer";
const AGENT_PROVIDER_TRIGGER: &str = "agent-composer-provider";
const AGENT_PROVIDER_MENU: &str = "agent-composer-provider-menu";
const AGENT_MODEL_SEARCH: &str = "agent-composer-model-search";
const AGENT_STOP_KEY: &str = "agent-composer-stop";
const AGENT_SEND_KEY: &str = "agent-composer-send";
const AGENT_PROGRESS_KEY: &str = "agent-composer-progress";
const AGENT_PROGRESS_POPOVER_KEY: &str = "agent-progress-popover";
const AGENT_SUBAGENTS_KEY: &str = "agent-composer-subagents";
const AGENT_SUBAGENTS_POPOVER_KEY: &str = "agent-subagents-popover";
const JOINED_RADIUS: f32 = 18.0;

pub(crate) struct ChatOptions {
    pub show_provider_picker: bool,
    pub show_cards: bool,
    pub show_task_fallback: bool,
    pub padding_x: f32,
    pub top_notice: Option<El>,
}

impl ChatOptions {
    pub fn deployed() -> Self {
        Self {
            show_provider_picker: true,
            show_cards: true,
            show_task_fallback: true,
            padding_x: BODY_PX,
            top_notice: None,
        }
    }

    pub fn bot(top_notice: Option<El>) -> Self {
        Self {
            show_provider_picker: false,
            show_cards: false,
            show_task_fallback: false,
            padding_x: 22.0,
            top_notice,
        }
    }

    pub fn bot_v2(top_notice: Option<El>) -> Self {
        Self {
            show_provider_picker: true,
            show_cards: false,
            show_task_fallback: false,
            padding_x: 36.0,
            top_notice,
        }
    }
}

pub(crate) fn embedded_chat(
    s: &AppState,
    t: &Tokens,
    agent: &Agent,
    content_w: f32,
    now: UnixMs,
    options: ChatOptions,
) -> El {
    let target = attachments::ComposerTarget::Agent(agent.id.clone());
    let target_drop = target.clone();
    let target_paste = target;
    col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .on_drop_files(move |s: &mut AppState, paths, tx| {
            attachments::attach_paths_for(&target_drop, s, paths, tx);
        })
        .on_paste_content(move |s: &mut AppState, content, tx| {
            attachments::on_paste_for(&target_paste, s, content, tx);
        })
        .child(conversation(
            s,
            t,
            agent,
            content_w,
            now,
            options.show_cards,
            options.show_task_fallback,
            options.padding_x,
        ))
        .child(composer(
            s,
            t,
            agent,
            now,
            options.show_provider_picker,
            options.top_notice,
            options.padding_x,
        ))
}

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
    let now = s.now_ms(cx);
    let width = WIDTH.min(room);
    let content_w = (width - 2.0 * BODY_PX).max(0.0);
    let drawer = ui::drawer(&t, "drawer", texts::chat(t.lang, &agent.name), s.dark())
        .w(width)
        .on_escape(actions::close_drawer)
        .child(head(&t, s, agent))
        .child(embedded_chat(
            s,
            &t,
            agent,
            content_w,
            now,
            ChatOptions::deployed(),
        ));
    let backdrop = ui::drawer_backdrop("drawer-scrim")
        .on_press(actions::close_drawer)
        .focusable(false)
        .a11y_hidden();
    layer.child(backdrop).child(drawer)
}

pub fn joined_view(s: &AppState, cx: &mut Cx<AppState>, agent: &Agent) -> El {
    let t = s.tokens();
    let now = s.now_ms(cx);
    let rail_w = list::joined_rail_width(cx.window_width());
    let joined_w = (cx.window_width() * 0.66 - 12.0 - rail_w).max(240.0);
    let content_w = (joined_w - 2.0 * BODY_PX).max(180.0);
    let away = rune::Effect {
        offset: rune::Vec2::new(24.0, 0.0),
        offset_fraction: rune::Vec2::new(1.0, 0.0),
        ..rune::Effect::IDENTITY
    };
    let slide = rune::Transition {
        insertion: away,
        removal: away,
        ..rune::Transition::identity()
    };
    let sheet_curve = rune::Curve::tween(0.3, rune::Easing::cubic(0.32, 0.72, 0.0, 1.0));
    col()
        .key("drawer")
        .role("dialog")
        .label(texts::chat(t.lang, &agent.name))
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .min_h(0.0)
        .corners([JOINED_RADIUS, 0.0, 0.0, JOINED_RADIUS])
        .fill(t.sheet)
        .on_press(rune::TxHandler::any(|tx| tx.live_only()))
        .on_escape(actions::close_drawer)
        .transition(slide.fade_last(0.01))
        .transition_motion(sheet_curve, sheet_curve)
        .child(head(&t, s, agent))
        .child(embedded_chat(
            s,
            &t,
            agent,
            content_w,
            now,
            ChatOptions::deployed(),
        ))
}

fn head(t: &Tokens, s: &AppState, agent: &Agent) -> El {
    let browser_pill = s
        .client
        .state()
        .browser
        .session(&agent.id)
        .is_some()
        .then(|| {
            let aid = agent.id.clone();
            ui::using_browser_pill(
                t,
                list::browser_key(&agent.id),
                texts::USING_BROWSER.get(t.lang),
            )
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                actions::open_browser(s, aid.clone(), tx);
            })
        });
    row()
        .h(54.0)
        .pl(24.0)
        .pr(18.0)
        .gap(12.0)
        .center_y()
        .justify_between()
        .child(
            row()
                .gap(10.0)
                .center_y()
                .child(avatar::deployed_live(
                    agent,
                    &s.client.state().settings,
                    30.0,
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
            row().gap(8.0).center_y().children(browser_pill).child(
                ui::close_button(t, CLOSE_KEY, texts::CLOSE_CHAT.get(t.lang), CloseSize::Sm)
                    .on_press(actions::close_drawer),
            ),
        )
}

struct Line<'a> {
    id: &'a str,
    sender: AgentMessageSender,
    text: &'a str,
    attachments: &'a [Attachment],
    error: Option<&'a str>,
    scheduled_run: Option<&'a mh_protocol::agents::ScheduledRunNotice>,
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
        if let Some(notice) = line.scheduled_run {
            let time_str = bots::texts::clock(s, notice.at);
            return bots::pane::run_notice_pill(t, notice, false, time_str);
        }
        let lang = t.lang;
        let id = line.id;
        let agent_id = agent.id.clone();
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
        let ctx_agent = agent_id.clone();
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
                let picked_agent = ctx_agent.clone();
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
                        "copy" => copy_line(s, &picked_agent, &picked, tx),
                        "reuse" => {
                            reuse_line(s, &picked_agent, &picked);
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
                let bubble = (!line.text.is_empty() || line.attachments.is_empty()).then(|| {
                    row()
                        .max_w(self.content_w * 0.82)
                        .pt(11.0)
                        .px(15.0)
                        .pb(12.0)
                        .corners([16.0, 16.0, 5.0, 16.0])
                        .fill(t.bubble)
                        .child(mentions::render_owner_text(s, t, line.text))
                });
                item.items_end()
                    .pb(gap)
                    .child(col().items_end().gap(6.0).children(media).children(bubble))
                    .children(failure(t, id, line.error, self.content_w))
                    .child(actions_slot(shown, || self.actions(&agent_id, id)))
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
                    .child(actions_slot(shown, || self.actions(&agent_id, id)))
            }
        }
    }

    fn actions(&self, agent_id: &str, id: &str) -> El {
        let (s, t) = (self.s, self.t);
        let lang = t.lang;
        let copy = id.to_owned();
        let copy_agent = agent_id.to_owned();
        let mut group = row()
            .key(format!("agent-msg-{id}-actions"))
            .role("group")
            .label(words::MESSAGE_ACTIONS.get(lang))
            .mt(2.0)
            .h(24.0)
            .px(6.0)
            .center_y()
            .gap(12.0)
            .child(action(t, id, "copy", words::COPY, &icons::COPY).on_press(
                move |s: &mut AppState, tx: &mut Tx| copy_line(s, &copy_agent, &copy, tx),
            ));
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
            trigger = trigger.portal(ui::POPOVERS, more_menu(t, &more_key, agent_id, id));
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
        _ if agent.is_bot() => (avatar::chief(&agent.bot_avatar(), 20.0), agent.name.clone()),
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

fn more_menu(t: &Tokens, trigger: &str, agent_id: &str, id: &str) -> El {
    let quote = id.to_owned();
    let reuse = id.to_owned();
    let quote_agent = agent_id.to_owned();
    let reuse_agent = agent_id.to_owned();
    let item = |key: &str, label: Text| {
        MenuItem::new(key, label.get(t.lang))
            .build(t)
            .role("menuitem")
    };
    let menu = ui::menu(t, "agent-msg-more", words::MORE.get(t.lang))
        .child(item("agent-msg-more-quote", words::COPY_QUOTE).on_press(
            move |s: &mut AppState, tx: &mut Tx| {
                s.panel.close_agent_more(true);
                let text = line_text(s, &quote_agent, &quote);
                if !text.is_empty() {
                    copy_text(s, quoted(&text), tx);
                }
            },
        ))
        .child(item("agent-msg-more-reuse", words::REUSE).on_press(
            move |s: &mut AppState, tx: &mut Tx| {
                s.panel.close_agent_more(false);
                reuse_line(s, &reuse_agent, &reuse);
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

fn copy_line(s: &mut AppState, agent_id: &str, id: &str, tx: &mut Tx) {
    let text = line_text(s, agent_id, id);
    copy_text(s, text, tx);
}

fn reuse_line(s: &mut AppState, agent_id: &str, id: &str) {
    let text = line_text(s, agent_id, id);
    add_below(s.panel.agent_composer_mut(agent_id), &text);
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

fn line_text(s: &AppState, agent_id: &str, id: &str) -> String {
    let Some(agent) = s
        .client
        .state()
        .agents
        .agents
        .iter()
        .find(|a| a.id == agent_id)
    else {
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

fn row_layout(agent: &Agent, show_task_fallback: bool) -> (bool, bool, Option<&str>, usize) {
    if !show_task_fallback {
        return (false, false, None, agent.messages.len());
    }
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

fn row_id_at(agent: &Agent, show_task_fallback: bool, index: usize) -> &str {
    let (show_task, show_answer, note, _) = row_layout(agent, show_task_fallback);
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
    if let Some(notice) = line.scheduled_run {
        notice.task_id.hash(&mut h);
        notice.task_name.hash(&mut h);
        notice.run_id.hash(&mut h);
        notice.at.hash(&mut h);
        std::mem::discriminant(&notice.status).hash(&mut h);
    }
    line.attachments.len().hash(&mut h);
    for a in line.attachments {
        a.id.hash(&mut h);
        a.name.hash(&mut h);
        a.size.hash(&mut h);
        a.path.hash(&mut h);
        std::mem::discriminant(&a.kind).hash(&mut h);
    }
    attachments::media_row_hash(s, line.attachments, line.text, writing).hash(&mut h);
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
        if let Some(bot) = &agent.bot {
            bot.expression.hash(&mut h);
        }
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

#[derive(Clone, Debug, PartialEq, Eq)]
enum TimelineEntry {
    Task,
    Message(usize),
    ToolGroup { key: String, range: Range<usize> },
    Answer,
    Note,
}

fn build_timeline(agent: &Agent, show_task_fallback: bool) -> (Vec<TimelineEntry>, Option<&str>) {
    let (show_task, show_answer, note, _) = row_layout(agent, show_task_fallback);
    let mut entries = Vec::with_capacity(
        usize::from(show_task)
            + agent.messages.len()
            + usize::from(show_answer)
            + usize::from(note.is_some())
            + 4,
    );
    let msg_ids: std::collections::HashSet<&str> =
        agent.messages.iter().map(|m| m.id.as_str()).collect();
    let push_tools = |entries: &mut Vec<TimelineEntry>, anchor: Option<&str>| {
        let mut idx = 0usize;
        while idx < agent.tool_calls.len() {
            let matches = match (anchor, agent.tool_calls[idx].after_message.as_deref()) {
                (None, None) => true,
                (None, Some(mid)) => !msg_ids.contains(mid),
                (Some(a), Some(mid)) => a == mid,
                (Some(_), None) => false,
            };
            if !matches {
                idx += 1;
                continue;
            }
            let start = idx;
            while idx < agent.tool_calls.len() {
                let same = match (anchor, agent.tool_calls[idx].after_message.as_deref()) {
                    (None, None) => true,
                    (None, Some(mid)) => !msg_ids.contains(mid),
                    (Some(a), Some(mid)) => a == mid,
                    (Some(_), None) => false,
                };
                if !same {
                    break;
                }
                idx += 1;
            }
            let first_id = &agent.tool_calls[start].id;
            entries.push(TimelineEntry::ToolGroup {
                key: format!("tools-{first_id}"),
                range: start..idx,
            });
        }
    };

    if show_task {
        entries.push(TimelineEntry::Task);
    }
    push_tools(&mut entries, None);
    for (i, msg) in agent.messages.iter().enumerate() {
        entries.push(TimelineEntry::Message(i));
        push_tools(&mut entries, Some(msg.id.as_str()));
    }
    if show_answer {
        entries.push(TimelineEntry::Answer);
    }
    if note.is_some() {
        entries.push(TimelineEntry::Note);
    }
    (entries, note)
}

fn tool_group_hash(
    s: &AppState,
    t: &Tokens,
    agent_id: &str,
    group_key: &str,
    calls: &[ToolCall],
    now: UnixMs,
    content_w: f32,
) -> u64 {
    let mut h = DefaultHasher::new();
    agent_id.hash(&mut h);
    group_key.hash(&mut h);
    s.panel
        .expanded_tool_groups
        .contains(group_key)
        .hash(&mut h);
    s.dark().hash(&mut h);
    std::mem::discriminant(&t.lang).hash(&mut h);
    s.frozen_now.is_some().hash(&mut h);
    s.disconnected().hash(&mut h);
    content_w.to_bits().hash(&mut h);
    calls.len().hash(&mut h);
    let has_running = calls
        .iter()
        .any(|tc| tc.status == mh_protocol::agents::ToolCallStatus::Running);
    if has_running {
        (now / 1000).hash(&mut h);
    }
    for tc in calls {
        tc.hash(&mut h);
        s.panel.expanded_tools.contains(&tc.id).hash(&mut h);
    }
    h.finish()
}

const EST_MSG_H: f32 = 96.0;

#[allow(clippy::too_many_arguments)]
fn conversation(
    s: &AppState,
    t: &Tokens,
    agent: &Agent,
    content_w: f32,
    now: UnixMs,
    show_cards: bool,
    show_task_fallback: bool,
    padding_x: f32,
) -> El {
    let (show_task, show_answer, _, _) = row_layout(agent, show_task_fallback);
    let (timeline, note) = build_timeline(agent, show_task_fallback);
    let total = timeline.len();
    let version = (
        agent.id.as_str(),
        total,
        agent.tool_calls.len(),
        agent.tool_calls.first().map(|tc| tc.id.as_str()),
        agent.tool_calls.last().map(|tc| tc.id.as_str()),
        show_task,
        show_answer,
        note.is_some(),
        show_task_fallback,
    );
    let cards = if show_cards {
        agent_cards::cards_for(s, agent)
    } else {
        Vec::new()
    };
    let cards_el = (!cards.is_empty()).then(|| {
        let mut card_col = col().w_full().px(padding_x).gap(4.0).pb(8.0);
        for card in &cards {
            card_col = card_col.child(agent_cards::view(s, t, card));
        }
        card_col
    });
    let aid_key: AgentId = agent.id.clone();
    let aid_build: AgentId = agent.id.clone();
    let list = col()
        .key(format!("agent-chat-messages-{}", agent.id))
        .role("list")
        .label(words::CONVERSATION.get(t.lang))
        .focus_group()
        .w_full()
        .px(padding_x)
        .pt(16.0)
        .pb(8.0)
        .growth(GrowthSpec::default())
        .virtual_rows_version(version)
        .virtual_rows_key_with(
            total,
            EST_MSG_H,
            move |s: &AppState, index, emit| {
                if let Some(agent) = s
                    .client
                    .state()
                    .agents
                    .agents
                    .iter()
                    .find(|a| a.id == aid_key)
                {
                    let (entries, _) = build_timeline(agent, show_task_fallback);
                    match entries.get(index) {
                        Some(TimelineEntry::Task) => format_agent_row_key("task-0", emit),
                        Some(TimelineEntry::Message(i)) => {
                            let id = agent.messages.get(*i).map_or("", |m| m.id.as_str());
                            format_agent_row_key(id, emit);
                        }
                        Some(TimelineEntry::ToolGroup { key, .. }) => {
                            format_agent_row_key(key, emit);
                        }
                        Some(TimelineEntry::Answer) => format_agent_row_key("task-1", emit),
                        Some(TimelineEntry::Note) => format_agent_row_key("task-note", emit),
                        None => emit(""),
                    }
                } else {
                    emit("");
                }
            },
            move |s: &AppState, index| {
                let Some(agent) = s
                    .client
                    .state()
                    .agents
                    .agents
                    .iter()
                    .find(|a| a.id == aid_build)
                else {
                    return el();
                };
                let t = s.tokens();
                let (entries, note) = build_timeline(agent, show_task_fallback);
                let total = entries.len();
                let Some(entry) = entries.get(index) else {
                    return el();
                };
                if let TimelineEntry::ToolGroup { key, range } = entry {
                    let calls = &agent.tool_calls[range.clone()];
                    let hash = tool_group_hash(s, &t, &agent.id, key, calls, now, content_w);
                    let memo_key = format!("agent-msg-{}-{key}", agent.id);
                    return memo(memo_key, hash, || {
                        agent_cards::tool_call_group_view(s, &t, key, calls, now)
                    });
                }
                let (_, show_answer, _, _) = row_layout(agent, show_task_fallback);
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
                let failed_note = (agent.status == Status::Failed).then_some(note).flatten();
                let line = match entry {
                    TimelineEntry::Task => Line {
                        id: "task-0",
                        sender: AgentMessageSender::Chief,
                        text: &agent.task,
                        attachments: &[],
                        error: None,
                        scheduled_run: None,
                    },
                    TimelineEntry::Message(i) => {
                        let Some(message) = agent.messages.get(*i) else {
                            return el();
                        };
                        Line {
                            id: &message.id,
                            sender: message.sender,
                            text: &message.text,
                            attachments: &message.attachments,
                            error: message.error.as_deref(),
                            scheduled_run: message.scheduled_run.as_ref(),
                        }
                    }
                    TimelineEntry::Answer => Line {
                        id: "task-1",
                        sender: AgentMessageSender::Agent,
                        text: &agent.answer,
                        attachments: &[],
                        error: None,
                        scheduled_run: None,
                    },
                    TimelineEntry::Note => {
                        let Some(note_text) = note else {
                            return el();
                        };
                        Line {
                            id: "task-note",
                            sender: AgentMessageSender::Agent,
                            text: if failed_note.is_some() { "" } else { note_text },
                            attachments: &[],
                            error: failed_note,
                            scheduled_run: None,
                        }
                    }
                    TimelineEntry::ToolGroup { .. } => unreachable!(),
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
        .children(cards_el)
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

fn agent_provider_trigger(s: &AppState, t: &Tokens, agent: &Agent) -> El {
    let state = s.client.state();
    let provider_id = ui::canonical_provider_id(&agent.provider);
    let selected_model = agent.model.as_deref().unwrap_or("");
    let selected_effort = agent
        .effort
        .as_deref()
        .filter(|e| !e.is_empty())
        .or_else(|| {
            let chief = &state.settings.chief.effort;
            (!chief.is_empty()).then_some(chief.as_str())
        })
        .unwrap_or("high");
    let is_bot = agent.is_bot();
    let aid_prov = agent.id.clone();
    let aid_model = agent.id.clone();
    let aid_effort = agent.id.clone();
    let cur_provider_for_model = provider_id.to_owned();
    let cur_provider_for_effort = provider_id.to_owned();
    let cur_model_for_effort = selected_model.to_owned();
    let cur_effort_for_model = selected_effort.to_owned();
    provider_picker::build(PickerSpec {
        state,
        t,
        labels: PickerLabels {
            trigger_title: texts::PROVIDER_AND_EFFORT.get(t.lang),
            provider: texts::PROVIDER.get(t.lang),
            model: texts::MODEL.get(t.lang),
            own_model: texts::OWN_MODEL.get(t.lang),
            search_models: texts::SEARCH_MODELS.get(t.lang),
            clear_search: texts::CLEAR_SEARCH.get(t.lang),
            no_matching_models: texts::NO_MATCHING_MODELS.get(t.lang),
        },
        trigger_key: AGENT_PROVIDER_TRIGGER,
        menu_key: AGENT_PROVIDER_MENU,
        search_key: AGENT_MODEL_SEARCH,
        item_prefix: "agent-composer",
        style: TriggerStyle::Compact,
        side: Side::Top,
        align: Align::End,
        open: s.panel.provider_open,
        provider_id,
        selected_model,
        selected_effort,
        query: &s.panel.model_query,
        on_toggle: Rc::new(|s: &mut AppState| {
            s.panel.provider_open = !s.panel.provider_open;
            if !s.panel.provider_open {
                s.panel.model_query = TextEdit::default();
            }
        }),
        on_close: Rc::new(|s: &mut AppState| {
            s.panel.provider_open = false;
            s.panel.model_query = TextEdit::default();
        }),
        query_mut: Rc::new(|s: &mut AppState| &mut s.panel.model_query),
        on_clear_query: Rc::new(|s: &mut AppState| s.panel.model_query = TextEdit::default()),
        on_provider: Rc::new(move |s: &mut AppState, next_prov: String| {
            if is_bot {
                s.panel.model_query = TextEdit::default();
                let default_model = s
                    .client
                    .state()
                    .settings
                    .providers
                    .iter()
                    .find(|p| ui::canonical_provider_id(&p.id) == next_prov)
                    .map(|p| p.default_model.clone())
                    .filter(|m| !m.is_empty());
                s.client
                    .send(Workspace::Agents(AgentCommand::SetBotProvider {
                        id: aid_prov.clone(),
                        provider: next_prov,
                        model: default_model,
                        effort: None,
                    }));
            } else {
                s.panel.provider_open = false;
            }
        }),
        on_model: Rc::new(move |s: &mut AppState, next_model: String| {
            if is_bot {
                s.client
                    .send(Workspace::Agents(AgentCommand::SetBotProvider {
                        id: aid_model.clone(),
                        provider: cur_provider_for_model.clone(),
                        model: (!next_model.is_empty()).then_some(next_model),
                        effort: (!cur_effort_for_model.is_empty())
                            .then_some(cur_effort_for_model.clone()),
                    }));
            } else {
                s.panel.provider_open = false;
            }
        }),
        on_effort: Rc::new(move |s: &mut AppState, effort: String| {
            if is_bot {
                s.client
                    .send(Workspace::Agents(AgentCommand::SetBotProvider {
                        id: aid_effort.clone(),
                        provider: cur_provider_for_effort.clone(),
                        model: (!cur_model_for_effort.is_empty())
                            .then_some(cur_model_for_effort.clone()),
                        effort: (!effort.is_empty()).then_some(effort),
                    }));
            } else {
                s.client.send(Workspace::Agents(AgentCommand::SetEffort {
                    agent: aid_effort.clone(),
                    effort,
                }));
            }
        }),
    })
}

fn status_progress_row(
    s: &AppState,
    t: &Tokens,
    agent: &Agent,
    is_working: bool,
    now: UnixMs,
) -> Option<El> {
    let demo = s.panel.demo_steps.get(&agent.id).map(Vec::as_slice);
    let model = progress::build(t.lang, agent, &s.client.state().agents, demo);
    let subagents = progress::build_subagents(t.lang, &agent.id, &s.client.state().agents, now);
    if !is_working && model.is_none() && subagents.is_none() {
        return None;
    }
    let timer = is_working.then_some(s.shell.working.agent_elapsed.max(0.0));
    let left = is_working.then(|| {
        working::agent_activity_row_timed(s, t, &agent.name, agent.activity.as_ref(), false, timer)
    });
    let animated = s.frozen_now.is_none() && !s.disconnected();
    let (rev, step) = s.shell.working.agent_spinner_live();
    let sub_pill = subagents.map(|sub| {
        let open = matches!(
            &s.panel.subagents_popover,
            Some(SubagentsPopover::Drawer(id)) if id == &agent.id
        );
        let aid = agent.id.clone();
        let mut pill = ui::subagents_pill(
            t,
            AGENT_SUBAGENTS_KEY,
            sub.label.clone(),
            sub.active_count,
            sub.any_failed,
            open,
            rev,
            step,
            animated,
        )
        .on_press(move |s: &mut AppState| {
            s.panel.progress_popover = None;
            s.panel.subagents_popover = match &s.panel.subagents_popover {
                Some(SubagentsPopover::Drawer(cur)) if cur == &aid => None,
                _ => Some(SubagentsPopover::Drawer(aid.clone())),
            };
        });
        if open {
            let panel = ui::subagents_popover(
                t,
                ui::SubagentsPopoverSpec {
                    key: AGENT_SUBAGENTS_POPOVER_KEY,
                    title: &sub.title,
                    minimize_label: texts::MINIMIZE_SUBAGENTS.get(t.lang),
                    active_count: sub.active_count,
                    any_failed: sub.any_failed,
                    items: &sub.items,
                },
                rev,
                step,
                animated,
                |s: &mut AppState| s.panel.subagents_popover = None,
            );
            let panel = ui::attach(panel, AGENT_SUBAGENTS_KEY, Side::Top, Align::End, 10.0);
            let panel = ui::dismissable(panel, AGENT_SUBAGENTS_KEY, |s: &mut AppState, _| {
                s.panel.subagents_popover = None;
            });
            pill = pill.portal(ui::POPOVERS, panel);
        }
        pill
    });
    let progress_pill = model.map(|m| {
        let open = matches!(
            &s.panel.progress_popover,
            Some(ProgressPopover::Drawer(id)) if id == &agent.id
        );
        let aid = agent.id.clone();
        let mut pill = ui::progress_pill(
            t,
            AGENT_PROGRESS_KEY,
            m.label.clone(),
            m.pct,
            m.done,
            open,
            true,
        )
        .on_press(move |s: &mut AppState| {
            s.panel.subagents_popover = None;
            s.panel.progress_popover = match &s.panel.progress_popover {
                Some(ProgressPopover::Drawer(cur)) if cur == &aid => None,
                _ => Some(ProgressPopover::Drawer(aid.clone())),
            };
        });
        if open {
            let panel = ui::agent_progress_popover(
                t,
                ui::ProgressPopoverSpec {
                    key: AGENT_PROGRESS_POPOVER_KEY,
                    title: &m.label,
                    minimize_label: texts::MINIMIZE_PROGRESS.get(t.lang),
                    pct: m.pct,
                    done: m.done,
                    steps: &m.steps,
                },
                |s: &mut AppState| s.panel.progress_popover = None,
            );
            let panel = ui::attach(panel, AGENT_PROGRESS_KEY, Side::Top, Align::End, 10.0);
            let panel = ui::dismissable(panel, AGENT_PROGRESS_KEY, |s: &mut AppState, _| {
                s.panel.progress_popover = None;
            });
            pill = pill.portal(ui::POPOVERS, panel);
        }
        pill
    });
    let right_pills = (sub_pill.is_some() || progress_pill.is_some()).then(|| {
        row()
            .center_y()
            .gap(6.0)
            .shrink()
            .children(sub_pill)
            .children(progress_pill)
    });
    Some(
        row()
            .key("drawer-status-row")
            .w_full()
            .min_h(28.0)
            .mb(8.0)
            .px(4.0)
            .gap(12.0)
            .center_y()
            .justify_between()
            .child(
                row()
                    .grow(1.0)
                    .min_w(0.0)
                    .center_y()
                    .children(left)
                    .child(spacer()),
            )
            .children(right_pills),
    )
}

fn composer(
    s: &AppState,
    t: &Tokens,
    agent: &Agent,
    now: UnixMs,
    show_provider_picker: bool,
    top_notice: Option<El>,
    padding_x: f32,
) -> El {
    let b = t.board;
    let is_working = matches!(agent.status, Status::Planning | Status::Running);
    let ph = texts::message_agent_placeholder(t.lang, &agent.name);
    let target = attachments::ComposerTarget::Agent(agent.id.clone());
    let rec_target = RecordingTarget::Agent(agent.id.clone());
    let has_draft = !s.panel.agent_composer(&agent.id).text.trim().is_empty()
        || !s.shell.attachments.ready(&target).is_empty();
    let aid_edit = agent.id.clone();
    let aid_submit = agent.id.clone();
    let aid_send = agent.id.clone();
    let aid_stop = agent.id.clone();
    let target_paste = target.clone();
    let target_add = target.clone();
    let target_drop = target.clone();
    let target_col_paste = target.clone();
    let rec_target_start = rec_target.clone();
    let picker_target = picker::PickerTarget::Agent(agent.id.clone());
    let p_change = picker_target.clone();
    let p_caret = picker_target.clone();
    let p_key = picker_target.clone();
    let p_focus = picker_target.clone();
    let mut card = if let Some(active) = recording::active_for(s, &rec_target) {
        ui::composer_card(t).key("agent-composer-card").child(
            col()
                .pt(2.0)
                .gap(16.0)
                .child(recording::strip(t, active))
                .child(recording::footer(t)),
        )
    } else {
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
        .on_input_change(move |s: &mut AppState, _: &mut Tx| {
            picker::refresh_for(s, p_change.clone())
        })
        .on_input_selection(move |s: &mut AppState, _: &mut Tx| {
            picker::follow_caret_for(s, p_caret.clone())
        })
        .on_input_key(move |s: &mut AppState, ev, tx: &mut Tx| {
            picker::on_key_for(s, &p_key, ev, tx)
        })
        .on_focus_change(move |s: &mut AppState, _, tx: &mut Tx| {
            picker::follow_focus_for(s, p_focus.clone(), tx)
        })
        .on_submit(move |s: &mut AppState, tx: &mut Tx| send_agent_chat(s, aid_submit.clone(), tx));
        let prompt = ui::with_tokens(t, prompt, edit_state);
        ui::composer_card(t).key("agent-composer-card").child(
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
                        .gap(8.0)
                        .child(
                            ui::composer_add(
                                t,
                                "agent-composer-add",
                                words::ATTACH_FILES.get(t.lang),
                            )
                            .on_press(
                                move |s: &mut AppState, tx: &mut Tx| {
                                    attachments::pick_files_for(target_add.clone(), s, tx);
                                },
                            ),
                        )
                        .child(
                            row()
                                .center_y()
                                .gap(6.0)
                                .children(
                                    show_provider_picker
                                        .then(|| agent_provider_trigger(s, t, agent)),
                                )
                                .child(
                                    ui::composer_mic(
                                        t,
                                        "agent-composer-mic",
                                        words::SEND_AUDIO.get(t.lang),
                                    )
                                    .on_press(
                                        move |s: &mut AppState, tx: &mut Tx| {
                                            recording::start_for(rec_target_start.clone(), s, tx);
                                        },
                                    ),
                                )
                                .children(is_working.then(|| {
                                    ui::composer_stop(
                                        t,
                                        AGENT_STOP_KEY,
                                        texts::STOP.get(t.lang),
                                        false,
                                    )
                                    .on_press(
                                        move |s: &mut AppState, tx: &mut Tx| {
                                            actions::stop(s, aid_stop.clone(), tx);
                                        },
                                    )
                                }))
                                .children((!is_working || has_draft).then(|| {
                                    ui::composer_send(
                                        t,
                                        AGENT_SEND_KEY,
                                        words::SEND_MESSAGE.get(t.lang),
                                        false,
                                    )
                                    .on_press(
                                        move |s: &mut AppState, tx: &mut Tx| {
                                            send_agent_chat(s, aid_send.clone(), tx)
                                        },
                                    )
                                })),
                        ),
                ),
        )
    };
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
        .px(padding_x)
        .pt(6.0)
        .pb(16.0)
        .on_drop_files(move |s: &mut AppState, paths, tx| {
            attachments::attach_paths_for(&target_drop, s, paths, tx);
        })
        .on_paste_content(move |s: &mut AppState, content, tx| {
            attachments::on_paste_for(&target_col_paste, s, content, tx);
        })
        .children(top_notice)
        .children(status_progress_row(s, t, agent, is_working, now))
        .child(card)
}
