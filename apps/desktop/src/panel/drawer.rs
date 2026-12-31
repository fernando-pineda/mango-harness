use mh_i18n::Text;
use mh_protocol::Command as Workspace;
use mh_protocol::agents::{
    Agent, AgentMessage, AgentMessageSender, Command as AgentCommand, Inspector, Status,
};
use mh_protocol::chat::Attachment;
use mh_protocol::history::{
    AgentActivityResponse, AgentThinkingSegment, AgentToolCall, ToolCallStatus,
};
use mh_protocol::{AgentId, MessageId, UnixMs};
use rune::{
    Align, Cx, El, GrowthSpec, Icon, Key, ScrollSpec, Side, TextEdit, Tx, auto_grow, col, el, icon,
    memo, row, spacer, text,
};
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use super::activity::format_activity_duration_ms;
use super::{ProgressPopover, SubagentsPopover, actions, agent_cards, bots, list, progress, texts};
use crate::app::{AppState, Drawer};
use crate::avatar;
use crate::shell::{
    attachments, mentions, picker,
    recording::{self, RecordingTarget},
    texts as words, working,
};
use crate::theme::Tokens;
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

pub(crate) fn progress_trigger_key(agent_id: &str) -> String {
    format!("{AGENT_PROGRESS_KEY}-{agent_id}")
}

pub(crate) fn subagents_trigger_key(agent_id: &str) -> String {
    format!("{AGENT_SUBAGENTS_KEY}-{agent_id}")
}

pub(crate) struct ChatOptions {
    pub show_provider_picker: bool,
    pub show_cards: bool,
    pub show_task_fallback: bool,
    pub show_status_pills: bool,
    pub show_activity: bool,
    pub show_pills: bool,
    pub padding_x: f32,
    pub top_notice: Option<El>,
    pub popover_boundary: Option<&'static str>,
}

impl ChatOptions {
    pub fn deployed() -> Self {
        Self {
            show_provider_picker: true,
            show_cards: true,
            show_task_fallback: true,
            show_status_pills: true,
            show_activity: true,
            show_pills: true,
            padding_x: BODY_PX,
            top_notice: None,
            popover_boundary: Some("drawer"),
        }
    }

    pub fn bot(top_notice: Option<El>) -> Self {
        Self {
            show_provider_picker: false,
            show_cards: false,
            show_task_fallback: false,
            show_status_pills: false,
            show_activity: false,
            show_pills: false,
            padding_x: 22.0,
            top_notice,
            popover_boundary: None,
        }
    }

    pub fn bot_v2(top_notice: Option<El>) -> Self {
        Self {
            show_provider_picker: true,
            show_cards: false,
            show_task_fallback: false,
            show_status_pills: false,
            show_activity: false,
            show_pills: false,
            padding_x: 36.0,
            top_notice,
            popover_boundary: None,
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
            options.show_activity && !agent.is_bot(),
            options.padding_x,
        ))
        .child(composer(s, t, agent, now, options))
}

pub fn agent(s: &AppState) -> Option<&Agent> {
    let Drawer::Inspector(id) = s.nav.drawer.as_ref()?;
    s.client.state().agents.agents.iter().find(|a| &a.id == id)
}

fn escape_drawer(s: &mut AppState, tx: &mut Tx) {
    if let Some(id) = s
        .nav
        .drawer
        .as_ref()
        .map(|Drawer::Inspector(id)| id.clone())
        && clear_visible_agent_reply(s, &id)
    {
        return;
    }
    actions::close_drawer(s, tx);
}

pub(crate) fn take_agent_reply(s: &mut AppState, agent_id: &str) -> Option<MessageId> {
    let loading = !s.ready;
    let exists = s.panel.agent_reply(agent_id).is_some_and(|reply_id| {
        loading
            || s.client
                .state()
                .agents
                .agents
                .iter()
                .find(|a| a.id == agent_id)
                .is_some_and(|a| a.messages.iter().any(|m| m.id == *reply_id))
    });
    let taken = s.panel.take_agent_reply(agent_id);
    exists.then_some(taken).flatten()
}

pub(crate) fn clear_visible_agent_reply(s: &mut AppState, agent_id: &str) -> bool {
    let Some(reply_id) = s.panel.agent_reply(agent_id).cloned() else {
        return false;
    };
    let visible = !s.ready
        || s.client
            .state()
            .agents
            .agents
            .iter()
            .find(|a| a.id == agent_id)
            .is_some_and(|a| a.messages.iter().any(|m| m.id == reply_id));
    s.panel.clear_agent_reply(agent_id);
    visible
}

fn set_agent_reply_if_real(s: &mut AppState, agent_id: &str, msg_id: &str) {
    if matches!(msg_id, "task-0" | "task-1" | "task-note") {
        return;
    }
    let is_real = s
        .client
        .state()
        .agents
        .agents
        .iter()
        .find(|a| a.id == agent_id)
        .is_some_and(|a| a.messages.iter().any(|m| m.id == msg_id));
    if is_real {
        s.panel.set_agent_reply(agent_id.to_owned(), msg_id.into());
    }
}

pub fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let beside = if s.nav.bots_v2 {
        0.0
    } else {
        list::width(s, cx)
    };
    let top_h = crate::app::top_inset(s, cx);
    let room = (cx.window_width() - beside - 2.0 * ui::DRAWER_INSET).max(0.0);
    let layer = el()
        .key("drawer-layer")
        .pin(Some(0.0), Some(top_h), Some(beside), Some(0.0))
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
        .on_escape(escape_drawer)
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
        .on_escape(escape_drawer)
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
        .min_h(54.0)
        .pl(24.0)
        .pr(18.0)
        .py(8.0)
        .gap(12.0)
        .center_y()
        .justify_between()
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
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
                        .color(t.board.text_primary)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(list::folder(t, &agent.folder, 10.0)),
        )
        .child(
            row()
                .shrink()
                .gap(8.0)
                .center_y()
                .children(browser_pill)
                .child(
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
    reply_to: Option<&'a str>,
    scheduled_run: Option<&'a mh_protocol::agents::ScheduledRunNotice>,
    agent_completion: Option<&'a mh_protocol::agents::AgentCompletionNotice>,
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
        if let Some(notice) = line.agent_completion {
            return bots::pane::agent_completion_notice_pill(s, t, notice, self.content_w);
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
                    ContextEntry::item("reply", words::REPLY.get(lang))
                        .icon(&icons::REPLY)
                        .symbol("arrowshape.turn.up.left"),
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
                        "reply" => {
                            set_agent_reply_if_real(s, &picked_agent, &picked);
                            tx.focus(COMPOSER_KEY, false);
                        }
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
                let media = (!line.attachments.is_empty()).then(|| {
                    attachments::chat_media_max_w(s, t, line.attachments, self.content_w, true)
                });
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
                    .children(reply_quote(
                        s,
                        t,
                        agent,
                        id,
                        line.reply_to,
                        self.content_w * 0.82,
                    ))
                    .child(
                        col()
                            .key("owner-body")
                            .items_end()
                            .gap(6.0)
                            .children(media)
                            .children(bubble),
                    )
                    .children(failure(t, id, line.error, self.content_w))
                    .child(actions_slot(shown, || self.actions(&agent_id, id)).key("actions"))
            }
            sender => {
                let writing = self.working && self.last_agent == Some(id);
                let media = (!line.attachments.is_empty()).then(|| {
                    attachments::chat_media_max_w(s, t, line.attachments, self.content_w, false)
                        .mb(6.0)
                });
                let body = (!line.text.is_empty() || writing)
                    .then(|| mentions::render_prose(s, t, line.text, writing, self.content_w));
                item.items_start()
                    .pb(gap)
                    .children(reply_quote(
                        s,
                        t,
                        agent,
                        id,
                        line.reply_to,
                        self.content_w * 0.82,
                    ))
                    .child(
                        col()
                            .key("msg-body")
                            .w_full()
                            .items_start()
                            .child(head_line(s, t, agent, sender))
                            .children(media)
                            .children(body),
                    )
                    .children(failure(t, id, line.error, self.content_w))
                    .child(actions_slot(shown, || self.actions(&agent_id, id)).key("actions"))
            }
        }
    }

    fn actions(&self, agent_id: &str, id: &str) -> El {
        let (s, t) = (self.s, self.t);
        let lang = t.lang;
        let copy = id.to_owned();
        let copy_agent = agent_id.to_owned();
        let reply = id.to_owned();
        let reply_agent = agent_id.to_owned();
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
            action(t, id, "reply", words::REPLY, &icons::REPLY).on_press(
                move |s: &mut AppState, tx: &mut Tx| {
                    set_agent_reply_if_real(s, &reply_agent, &reply);
                    tx.focus(COMPOSER_KEY, false);
                },
            ),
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
    row()
        .min_h(21.0)
        .center_y()
        .gap(5.0)
        .mb(2.0)
        .child(face)
        .child(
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

fn reply_snippet(msg: &AgentMessage) -> String {
    let raw = plain_text(&msg.text, msg.error.as_deref(), &msg.attachments);
    let cleaned = match msg.sender {
        AgentMessageSender::Owner => raw,
        AgentMessageSender::Chief | AgentMessageSender::Agent => ui::plain(&raw),
    };
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn reply_sender_name(
    s: &AppState,
    t: &Tokens,
    agent: &Agent,
    sender: AgentMessageSender,
) -> String {
    match sender {
        AgentMessageSender::Owner => texts::YOU.get(t.lang).to_owned(),
        AgentMessageSender::Chief => s.client.state().settings.chief.name.clone(),
        AgentMessageSender::Agent => agent.name.clone(),
    }
}

fn reply_sender_label(
    s: &AppState,
    t: &Tokens,
    agent: &Agent,
    sender: AgentMessageSender,
) -> String {
    match sender {
        AgentMessageSender::Owner => words::REPLYING_TO_YOU.get(t.lang).to_owned(),
        AgentMessageSender::Chief => {
            words::replying_to(t.lang, &s.client.state().settings.chief.name)
        }
        AgentMessageSender::Agent => words::replying_to(t.lang, &agent.name),
    }
}

fn reply_sender_avatar(s: &AppState, t: &Tokens, agent: &Agent, sender: AgentMessageSender) -> El {
    let state = s.client.state();
    match sender {
        AgentMessageSender::Owner => el()
            .size(16.0, 16.0)
            .radius(8.0)
            .fill(t.chip)
            .center()
            .child(icon(&icons::NAV_CHIEF, 10.0).color(t.text_2).a11y_hidden()),
        AgentMessageSender::Chief => avatar::chief(&state.settings.chief.avatar, 16.0),
        AgentMessageSender::Agent if agent.is_bot() => avatar::chief(&agent.bot_avatar(), 16.0),
        AgentMessageSender::Agent => avatar::deployed(agent, &state.settings, 16.0),
    }
}

fn reply_quote(
    s: &AppState,
    t: &Tokens,
    agent: &Agent,
    msg_id: &str,
    reply_to: Option<&str>,
    max_w: f32,
) -> Option<El> {
    let target_id = reply_to?;
    let target = agent.messages.iter().find(|m| m.id == target_id)?;
    let sender = reply_sender_name(s, t, agent, target.sender);
    let snippet = reply_snippet(target);
    let mut line = row()
        .key(format!("agent-msg-{msg_id}-reply-quote"))
        .max_w(max_w)
        .min_w(0.0)
        .center_y()
        .gap(4.0)
        .mb(3.0)
        .child(icon(&icons::REPLY, 12.0).color(t.muted).a11y_hidden())
        .child(text(sender).font(ui::caption_1_medium()).color(t.text_2));
    if !snippet.is_empty() {
        line = line.child(
            text(snippet)
                .font(ui::caption_1_regular())
                .color(t.muted)
                .min_w(0.0)
                .truncate(),
        );
    }
    Some(line)
}

fn agent_reply_strip(s: &AppState, t: &Tokens, agent: &Agent) -> Option<El> {
    let id = s.panel.agent_reply(&agent.id)?;
    let message = agent.messages.iter().find(|m| m.id == *id);
    let (label, av, snippet) = match message {
        Some(msg) => (
            reply_sender_label(s, t, agent, msg.sender),
            Some(reply_sender_avatar(s, t, agent, msg.sender)),
            Some(reply_snippet(msg)).filter(|s| !s.is_empty()),
        ),
        None if s.ready => return None,
        None => (words::REPLYING.get(t.lang).to_owned(), None, None),
    };
    let aid = agent.id.clone();
    Some(
        row()
            .key("agent-reply-strip")
            .w_full()
            .center_y()
            .gap(8.0)
            .mt(4.0)
            .mb(8.0)
            .ml(6.0)
            .pl(10.0)
            .pr(6.0)
            .border_sides([0.0, 0.0, 0.0, 2.0], t.board.border_button_hover)
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(1.0)
                    .child(
                        row()
                            .center_y()
                            .gap(6.0)
                            .min_w(0.0)
                            .children(av.map(|a| a.key("reply-avatar")))
                            .child(
                                text(label)
                                    .key("reply-label")
                                    .font(ui::body_2_medium())
                                    .color(t.board.text_primary)
                                    .truncate(),
                            ),
                    )
                    .children(snippet.map(|snippet| {
                        text(snippet)
                            .font(ui::body_2_regular())
                            .color(t.board.text_secondary)
                            .truncate()
                    })),
            )
            .child(
                ui::close_button(
                    t,
                    "agent-reply-close",
                    words::CANCEL_REPLY.get(t.lang),
                    CloseSize::Xs,
                )
                .help(words::CANCEL_REPLY.get(t.lang))
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.panel.clear_agent_reply(&aid);
                    tx.focus(COMPOSER_KEY, false);
                }),
            ),
    )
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
    let mut clean = note;
    loop {
        let trimmed = clean.trim();
        if let Some(rest) = trimmed.strip_suffix("...") {
            clean = rest;
        } else if let Some(rest) = trimmed.strip_suffix('…') {
            clean = rest;
        } else {
            clean = trimmed;
            break;
        }
    }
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
    t.font_zoom_pct.hash(&mut h);
    agent.id.hash(&mut h);
    agent.name.hash(&mut h);
    agent.folder.hash(&mut h);
    line.id.hash(&mut h);
    std::mem::discriminant(&line.sender).hash(&mut h);
    line.text.hash(&mut h);
    line.error.hash(&mut h);
    line.reply_to.hash(&mut h);
    if let Some(target_id) = line.reply_to
        && let Some(target) = agent.messages.iter().rev().find(|m| m.id == target_id)
    {
        true.hash(&mut h);
        target.id.hash(&mut h);
        std::mem::discriminant(&target.sender).hash(&mut h);
        target.text.hash(&mut h);
        target.error.hash(&mut h);
        target.attachments.len().hash(&mut h);
        for a in &target.attachments {
            a.id.hash(&mut h);
            a.name.hash(&mut h);
        }
        if target.sender == AgentMessageSender::Chief {
            state.settings.chief.name.hash(&mut h);
        }
    } else {
        false.hash(&mut h);
    }
    if let Some(notice) = line.scheduled_run {
        notice.task_id.hash(&mut h);
        notice.task_name.hash(&mut h);
        notice.run_id.hash(&mut h);
        notice.at.hash(&mut h);
        std::mem::discriminant(&notice.status).hash(&mut h);
    }
    if let Some(notice) = line.agent_completion {
        notice.agent_id.hash(&mut h);
        notice.agent_name.hash(&mut h);
        notice.task.hash(&mut h);
        std::mem::discriminant(&notice.status).hash(&mut h);
        let av = bots::pane::resolve_notice_fold_avatar_parts(state, notice);
        av.shape.hash(&mut h);
        av.expression.hash(&mut h);
        av.color.hash(&mut h);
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
    s.mentions.targets_for(s).version().hash(&mut h);
    if line.sender == AgentMessageSender::Chief {
        state.settings.chief.name.hash(&mut h);
        state.settings.chief.avatar.shape.hash(&mut h);
        state.settings.chief.avatar.expression.hash(&mut h);
        state.settings.chief.avatar.color.hash(&mut h);
    } else if line.sender == AgentMessageSender::Agent {
        agent.profile_id.hash(&mut h);
        agent.avatar.shape.hash(&mut h);
        agent.avatar.color.hash(&mut h);
        agent.avatar.expression.hash(&mut h);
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum ActivityItemRef {
    Thinking(usize),
    ToolCall(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ActivityGroup {
    pub(crate) id: String,
    pub(crate) items: Vec<ActivityItemRef>,
    pub(crate) tool_count: usize,
    pub(crate) thinking_count: usize,
    pub(crate) running_tool_count: usize,
    pub(crate) failed_tool_count: usize,
    pub(crate) done_tool_count: usize,
    pub(crate) active_thinking_count: usize,
}

impl ActivityGroup {
    pub(crate) fn live_count(&self) -> usize {
        self.running_tool_count + self.active_thinking_count
    }

    pub(crate) fn settled_count(&self) -> usize {
        self.items.len().saturating_sub(self.live_count())
    }

    pub(crate) fn is_active(&self) -> bool {
        self.live_count() > 0
    }

    pub(crate) fn effective_expanded(&self, manual_override: Option<bool>) -> bool {
        manual_override.unwrap_or(self.is_active() && self.settled_count() == 0)
    }

    pub(crate) fn shows_pinned_live(&self, effective_expanded: bool) -> bool {
        !effective_expanded && self.is_active() && self.settled_count() > 0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TimelineEntry {
    Task,
    Message(usize),
    Thinking(usize),
    ToolCall(usize),
    ActivityGroup(ActivityGroup),
    Answer,
    Note,
}

impl TimelineEntry {
    fn is_activity(&self) -> bool {
        matches!(
            self,
            Self::Thinking(_) | Self::ToolCall(_) | Self::ActivityGroup(_)
        )
    }
}

pub(crate) fn effective_tool_status(
    status: ToolCallStatus,
    agent_status: Status,
) -> ToolCallStatus {
    let is_agent_active = matches!(agent_status, Status::Planning | Status::Running);
    if status == ToolCallStatus::Running && is_agent_active {
        ToolCallStatus::Running
    } else if status == ToolCallStatus::Failed
        || (status == ToolCallStatus::Running && agent_status == Status::Failed)
    {
        ToolCallStatus::Failed
    } else {
        ToolCallStatus::Done
    }
}

pub(crate) fn effective_thinking_active(active: bool, agent_status: Status) -> bool {
    active && matches!(agent_status, Status::Planning | Status::Running)
}

fn resolved_tool_target(tc: &AgentToolCall) -> Option<&str> {
    tc.target
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| tc.targets.iter().map(|s| s.trim()).find(|s| !s.is_empty()))
}

pub(crate) fn group_duration_ms(
    act: &AgentActivityResponse,
    items: &[ActivityItemRef],
    now_ms: i64,
    agent_status: Status,
) -> Option<i64> {
    let mut intervals: Vec<(i64, i64)> = Vec::with_capacity(items.len());
    let mut is_active = false;
    for &item in items {
        match item {
            ActivityItemRef::Thinking(i) => {
                let Some(seg) = act.thinking.get(i) else {
                    continue;
                };
                if effective_thinking_active(seg.active, agent_status) {
                    is_active = true;
                    if seg.started_at > 0 {
                        intervals.push((seg.started_at, now_ms.max(seg.started_at)));
                    }
                } else if seg.started_at > 0
                    && let Some(fin) = seg.finished_at
                    && fin > seg.started_at
                {
                    intervals.push((seg.started_at, fin));
                }
            }
            ActivityItemRef::ToolCall(i) => {
                let Some(tc) = act.tool_calls.get(i) else {
                    continue;
                };
                if effective_tool_status(tc.status, agent_status) == ToolCallStatus::Running {
                    is_active = true;
                    if tc.started_at > 0 {
                        intervals.push((tc.started_at, now_ms.max(tc.started_at)));
                    }
                } else if tc.started_at > 0
                    && let Some(fin) = tc.finished_at
                    && fin > tc.started_at
                {
                    intervals.push((tc.started_at, fin));
                }
            }
        }
    }
    if intervals.is_empty() {
        return None;
    }
    intervals.sort_unstable_by_key(|&(s, e)| (s, e));
    let mut total_ms = 0i64;
    let (mut cur_s, mut cur_e) = intervals[0];
    for &(s, e) in &intervals[1..] {
        if s <= cur_e {
            cur_e = cur_e.max(e);
        } else {
            total_ms = total_ms.saturating_add(cur_e.saturating_sub(cur_s));
            cur_s = s;
            cur_e = e;
        }
    }
    total_ms = total_ms.saturating_add(cur_e.saturating_sub(cur_s));
    if !is_active && total_ms == 0 {
        None
    } else {
        Some(total_ms)
    }
}

fn has_group_duration_source(
    act: &AgentActivityResponse,
    items: &[ActivityItemRef],
    agent_status: Status,
) -> bool {
    items.iter().any(|&item| match item {
        ActivityItemRef::Thinking(i) => act.thinking.get(i).is_some_and(|seg| {
            seg.started_at > 0
                && (effective_thinking_active(seg.active, agent_status)
                    || seg.finished_at.is_some_and(|fin| fin > seg.started_at))
        }),
        ActivityItemRef::ToolCall(i) => act.tool_calls.get(i).is_some_and(|tc| {
            tc.started_at > 0
                && (effective_tool_status(tc.status, agent_status) == ToolCallStatus::Running
                    || tc.finished_at.is_some_and(|fin| fin > tc.started_at))
        }),
    })
}

pub(crate) fn latest_active_group(
    agent: &Agent,
    act: &AgentActivityResponse,
) -> Option<(String, Vec<ActivityItemRef>)> {
    let (timeline, _) = build_timeline(agent, Some(act), false, true);
    timeline.into_iter().rev().find_map(|entry| match entry {
        TimelineEntry::ActivityGroup(g)
            if g.is_active() && has_group_duration_source(act, &g.items, agent.status) =>
        {
            Some((g.id, g.items))
        }
        _ => None,
    })
}

type TimedActivity<'a> = (i64, u8, usize, Option<&'a str>, ActivityItemRef);

fn push_activity_runs(
    out: &mut Vec<TimelineEntry>,
    items: Vec<TimedActivity<'_>>,
    act: &AgentActivityResponse,
    agent_status: Status,
) {
    let mut start = 0usize;
    while start < items.len() {
        let anchor = items[start].3;
        let mut end = start + 1;
        while end < items.len() && items[end].3 == anchor {
            end += 1;
        }
        let slice = &items[start..end];
        if slice.len() == 1 {
            out.push(match slice[0].4 {
                ActivityItemRef::Thinking(i) => TimelineEntry::Thinking(i),
                ActivityItemRef::ToolCall(i) => TimelineEntry::ToolCall(i),
            });
        } else {
            let (first_kind, first_id) = match slice[0].4 {
                ActivityItemRef::Thinking(i) => ("t", act.thinking[i].id.as_str()),
                ActivityItemRef::ToolCall(i) => ("c", act.tool_calls[i].id.as_str()),
            };
            let id = match anchor {
                None => format!("grp:-:{first_kind}:{first_id}"),
                Some(mid) => format!("grp:{}:{mid}:{first_kind}:{first_id}", mid.len()),
            };
            let mut group_items = Vec::with_capacity(slice.len());
            let mut tool_count = 0usize;
            let mut thinking_count = 0usize;
            let mut running_tool_count = 0usize;
            let mut failed_tool_count = 0usize;
            let mut done_tool_count = 0usize;
            let mut active_thinking_count = 0usize;
            for entry in slice {
                group_items.push(entry.4);
                match entry.4 {
                    ActivityItemRef::Thinking(i) => {
                        thinking_count += 1;
                        if effective_thinking_active(act.thinking[i].active, agent_status) {
                            active_thinking_count += 1;
                        }
                    }
                    ActivityItemRef::ToolCall(i) => {
                        tool_count += 1;
                        match effective_tool_status(act.tool_calls[i].status, agent_status) {
                            ToolCallStatus::Running => running_tool_count += 1,
                            ToolCallStatus::Failed => failed_tool_count += 1,
                            ToolCallStatus::Done => done_tool_count += 1,
                        }
                    }
                }
            }
            out.push(TimelineEntry::ActivityGroup(ActivityGroup {
                id,
                items: group_items,
                tool_count,
                thinking_count,
                running_tool_count,
                failed_tool_count,
                done_tool_count,
                active_thinking_count,
            }));
        }
        start = end;
    }
}

pub(crate) fn build_timeline<'a>(
    agent: &'a Agent,
    activity: Option<&AgentActivityResponse>,
    show_task_fallback: bool,
    show_activity: bool,
) -> (Vec<TimelineEntry>, Option<&'a str>) {
    let (show_task, show_answer, note, _) = row_layout(agent, show_task_fallback);
    let activity = show_activity.then_some(activity).flatten();
    let extra_cap = activity.map_or(0, |a| a.thinking.len() + a.tool_calls.len());
    let mut entries = Vec::with_capacity(
        usize::from(show_task)
            + agent.messages.len()
            + extra_cap
            + usize::from(show_answer)
            + usize::from(note.is_some()),
    );

    let mut head_items: Vec<TimedActivity<'_>> = Vec::new();
    let mut by_msg: HashMap<&str, Vec<TimedActivity<'_>>> = HashMap::new();

    if let Some(act) = activity {
        let msg_ids: HashSet<&str> = agent.messages.iter().map(|m| m.id.as_str()).collect();
        for (idx, seg) in act.thinking.iter().enumerate() {
            let raw_anchor = seg.after_message.as_deref();
            let item = (
                seg.started_at,
                0u8,
                idx,
                raw_anchor,
                ActivityItemRef::Thinking(idx),
            );
            match raw_anchor {
                Some(mid) if msg_ids.contains(mid) => {
                    by_msg.entry(mid).or_default().push(item);
                }
                _ => head_items.push(item),
            }
        }
        for (idx, tc) in act.tool_calls.iter().enumerate() {
            let raw_anchor = tc.after_message.as_deref();
            let item = (
                tc.started_at,
                1u8,
                idx,
                raw_anchor,
                ActivityItemRef::ToolCall(idx),
            );
            match raw_anchor {
                Some(mid) if msg_ids.contains(mid) => {
                    by_msg.entry(mid).or_default().push(item);
                }
                _ => head_items.push(item),
            }
        }
        head_items.sort_by_key(|(ts, kind, idx, _, _)| (*ts, *kind, *idx));
        for items in by_msg.values_mut() {
            items.sort_by_key(|(ts, kind, idx, _, _)| (*ts, *kind, *idx));
        }

        if show_task {
            entries.push(TimelineEntry::Task);
        }
        push_activity_runs(&mut entries, head_items, act, agent.status);
        for (i, msg) in agent.messages.iter().enumerate() {
            entries.push(TimelineEntry::Message(i));
            if let Some(items) = by_msg.remove(msg.id.as_str()) {
                push_activity_runs(&mut entries, items, act, agent.status);
            }
        }
    } else {
        if show_task {
            entries.push(TimelineEntry::Task);
        }
        for i in 0..agent.messages.len() {
            entries.push(TimelineEntry::Message(i));
        }
    }

    if show_answer {
        entries.push(TimelineEntry::Answer);
    }
    if note.is_some() {
        entries.push(TimelineEntry::Note);
    }
    (entries, note)
}

fn activity_row_hash<T: Hash>(
    s: &AppState,
    t: &Tokens,
    agent_id: &str,
    agent_status: Status,
    item: &T,
    layout: (bool, bool, bool, f32, f32),
) -> u64 {
    let (expanded, animated, is_latest_live, bottom_gap, content_w) = layout;
    let mut h = DefaultHasher::new();
    agent_id.hash(&mut h);
    std::mem::discriminant(&agent_status).hash(&mut h);
    item.hash(&mut h);
    expanded.hash(&mut h);
    animated.hash(&mut h);
    is_latest_live.hash(&mut h);
    bottom_gap.to_bits().hash(&mut h);
    s.dark().hash(&mut h);
    std::mem::discriminant(&t.lang).hash(&mut h);
    t.font_zoom_pct.hash(&mut h);
    content_w.to_bits().hash(&mut h);
    h.finish()
}

#[allow(clippy::too_many_arguments)]
fn render_thinking_el(
    s: &AppState,
    t: &Tokens,
    agent_id: &str,
    agent_status: Status,
    seg: &AgentThinkingSegment,
    now: UnixMs,
    expanded: bool,
    animated: bool,
    is_latest_active_thinking: bool,
    bottom_gap: f32,
    max_w: f32,
) -> El {
    let (rev, step) = s.shell.working.agent_spinner_live();
    let shimmer = s.shell.working.agent_shimmer_live();
    let effective_active = effective_thinking_active(seg.active, agent_status);
    let key = format!("agent-thinking-{}", seg.id);
    let toggle_key = format!("{agent_id}:{}", seg.id);
    let live_timer = (effective_active && seg.started_at > 0 && is_latest_active_thinking)
        .then(|| s.panel.activity.thinking_timer_live());
    let (label, elapsed) = if effective_active {
        let dur = (seg.started_at > 0)
            .then(|| format_activity_duration_ms((now - seg.started_at).max(0)));
        (texts::THINKING_ACTIVE.get(t.lang).to_owned(), dur)
    } else if let Some(fin) = seg.finished_at
        && fin > seg.started_at
        && seg.started_at > 0
    {
        let dur = format_activity_duration_ms(fin - seg.started_at);
        (texts::thought_for(t.lang, &dur), None)
    } else {
        (texts::THOUGHT_LABEL.get(t.lang).to_owned(), None)
    };
    ui::agent_thinking_row(
        t,
        ui::ThinkingSpec {
            key: &key,
            label: &label,
            elapsed: elapsed.as_deref(),
            reasoning: &seg.text,
            active: effective_active,
            expanded,
            bottom_gap,
            max_w,
        },
        rev,
        step,
        shimmer,
        live_timer,
        animated,
        move |s: &mut AppState| s.panel.activity.toggle_thinking(toggle_key.clone()),
    )
}

#[allow(clippy::too_many_arguments)]
fn render_tool_el(
    s: &AppState,
    t: &Tokens,
    agent_id: &str,
    agent_status: Status,
    tc: &AgentToolCall,
    expanded: bool,
    animated: bool,
    bottom_gap: f32,
    max_w: f32,
) -> El {
    let (rev, step) = s.shell.working.agent_spinner_live();
    let shimmer = s.shell.working.agent_shimmer_live();
    let effective_status = effective_tool_status(tc.status, agent_status);
    let key = format!("agent-tool-{}", tc.id);
    let toggle_key = format!("{agent_id}:{}", tc.id);
    let title = if tc.title.trim().is_empty() {
        texts::default_tool_title(t.lang, tc.kind)
    } else {
        tc.title.as_str()
    };
    let duration = match effective_status {
        ToolCallStatus::Running => None,
        _ => tc
            .finished_at
            .filter(|&fin| fin > tc.started_at && tc.started_at > 0)
            .map(|fin| format_activity_duration_ms(fin - tc.started_at)),
    };
    let target = resolved_tool_target(tc);
    ui::chat_tool_row(
        t,
        ui::ChatToolSpec {
            key: &key,
            title,
            kind: tc.kind,
            target,
            targets: &tc.targets,
            detail: tc.detail.as_deref(),
            output: tc.output.as_deref(),
            status: effective_status,
            duration: duration.as_deref(),
            expanded,
            bottom_gap,
            max_w,
        },
        rev,
        step,
        shimmer,
        animated,
        move |s: &mut AppState| s.panel.activity.toggle_tool(toggle_key.clone()),
    )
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
    show_activity: bool,
    padding_x: f32,
) -> El {
    let (show_task, show_answer, _, _) = row_layout(agent, show_task_fallback);
    let activity = show_activity
        .then(|| s.panel.activity.get(&agent.id))
        .flatten();
    let (timeline, note) = build_timeline(agent, activity, show_task_fallback, show_activity);
    let total = timeline.len();
    let latest_active_group_id = activity.and_then(|act| {
        timeline.iter().rev().find_map(|entry| match entry {
            TimelineEntry::ActivityGroup(g)
                if g.is_active() && has_group_duration_source(act, &g.items, agent.status) =>
            {
                Some(g.id.clone())
            }
            _ => None,
        })
    });
    let latest_active_thinking_id = activity.and_then(|act| {
        act.thinking
            .iter()
            .rfind(|seg| effective_thinking_active(seg.active, agent.status) && seg.started_at > 0)
            .map(|seg| seg.id.clone())
    });
    let timeline = Rc::new(timeline);
    let timeline_key = Rc::clone(&timeline);
    let timeline_build = Rc::clone(&timeline);
    let is_working = matches!(agent.status, Status::Planning | Status::Running);
    let act_sig = activity.map(|a| {
        (
            a.revision,
            a.thinking.len(),
            a.tool_calls.len(),
            s.panel.activity.entries_generation(),
        )
    });
    let version = (
        agent.id.as_str(),
        total,
        agent.messages.first().map(|m| m.id.as_str()),
        show_task,
        show_answer,
        note.is_some(),
        show_task_fallback,
        show_activity,
        is_working,
        std::mem::discriminant(&agent.status),
        act_sig,
        t.font_zoom_pct,
    );
    let cards = if show_cards {
        agent_cards::cards_for(s, agent)
    } else {
        Vec::new()
    };
    let cards_el = (!cards.is_empty()).then(|| {
        let mut card_col = col()
            .w_full()
            .px(padding_x)
            .gap(4.0)
            .pb(8.0)
            .no_scroll_anchor();
        for card in &cards {
            card_col = card_col.child(agent_cards::view(s, t, card));
        }
        card_col
    });
    let load_older = agent.has_more_messages.then(|| {
        crate::shell::history::load_older_button(
            s,
            t,
            crate::shell::history::HistoryTarget::Agent(agent.id.clone()),
        )
    });
    let aid_key: AgentId = agent.id.clone();
    let aid_build: AgentId = agent.id.clone();
    let est_msg_h = EST_MSG_H * s.font_scale();
    let last_agent_msg_id: Option<String> = if note.is_some() {
        Some("task-note".into())
    } else if show_answer {
        Some("task-1".into())
    } else {
        agent
            .messages
            .iter()
            .rfind(|m| m.sender == AgentMessageSender::Agent)
            .map(|m| m.id.clone())
    };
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
            est_msg_h,
            move |s: &AppState, index, emit| {
                let idx = s.workspace_index();
                if let Some(agent) = idx.agent(&s.client.state().agents, &aid_key) {
                    let act = show_activity
                        .then(|| s.panel.activity.get(&agent.id))
                        .flatten();
                    match timeline_key.get(index) {
                        Some(TimelineEntry::Task) => format_agent_row_key("task-0", emit),
                        Some(TimelineEntry::Message(i)) => {
                            let id = agent.messages.get(*i).map_or("", |m| m.id.as_str());
                            format_agent_row_key(id, emit);
                        }
                        Some(TimelineEntry::Thinking(i)) => {
                            let id = act
                                .and_then(|a| a.thinking.get(*i))
                                .map_or("", |seg| seg.id.as_str());
                            emit(&format!("agent-thinking-row-{id}"));
                        }
                        Some(TimelineEntry::ToolCall(i)) => {
                            let id = act
                                .and_then(|a| a.tool_calls.get(*i))
                                .map_or("", |tc| tc.id.as_str());
                            emit(&format!("agent-tool-row-{id}"));
                        }
                        Some(TimelineEntry::ActivityGroup(g)) => {
                            emit(&format!("agent-group-row-{}", g.id));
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
                ui::set_font_scale(s.font_scale());
                let idx = s.workspace_index();
                let Some(agent) = idx.agent(&s.client.state().agents, &aid_build) else {
                    return el();
                };
                drop(idx);
                let t = s.tokens();
                let act = show_activity
                    .then(|| s.panel.activity.get(&agent.id))
                    .flatten();
                let total = timeline_build.len();
                let Some(entry) = timeline_build.get(index) else {
                    return el();
                };
                let next_is_message = timeline_build
                    .get(index + 1)
                    .is_some_and(|next| !next.is_activity());
                let activity_bottom_gap = if next_is_message { 12.0 } else { 2.0 };
                if let TimelineEntry::Thinking(i) = entry {
                    let Some(seg) = act.and_then(|a| a.thinking.get(*i)) else {
                        return el();
                    };
                    let row_key = format!("agent-thinking-row-{}", seg.id);
                    let toggle_key = format!("{}:{}", agent.id, seg.id);
                    let expanded = s.panel.activity.is_thinking_expanded(&toggle_key);
                    let animated = s.frozen_now.is_none() && !s.disconnected();
                    let is_latest_active_thinking =
                        latest_active_thinking_id.as_deref() == Some(seg.id.as_str());
                    let hash = activity_row_hash(
                        s,
                        &t,
                        &agent.id,
                        agent.status,
                        seg,
                        (
                            expanded,
                            animated,
                            is_latest_active_thinking,
                            activity_bottom_gap,
                            content_w,
                        ),
                    );
                    return memo(row_key, hash, || {
                        render_thinking_el(
                            s,
                            &t,
                            &agent.id,
                            agent.status,
                            seg,
                            now,
                            expanded,
                            animated,
                            is_latest_active_thinking,
                            activity_bottom_gap,
                            content_w,
                        )
                    });
                }
                if let TimelineEntry::ToolCall(i) = entry {
                    let Some(tc) = act.and_then(|a| a.tool_calls.get(*i)) else {
                        return el();
                    };
                    let row_key = format!("agent-tool-row-{}", tc.id);
                    let toggle_key = format!("{}:{}", agent.id, tc.id);
                    let expanded = s.panel.activity.is_tool_expanded(&toggle_key);
                    let animated = s.frozen_now.is_none() && !s.disconnected();
                    let hash = activity_row_hash(
                        s,
                        &t,
                        &agent.id,
                        agent.status,
                        tc,
                        (expanded, animated, false, activity_bottom_gap, content_w),
                    );
                    return memo(row_key, hash, || {
                        render_tool_el(
                            s,
                            &t,
                            &agent.id,
                            agent.status,
                            tc,
                            expanded,
                            animated,
                            activity_bottom_gap,
                            content_w,
                        )
                    });
                }
                if let TimelineEntry::ActivityGroup(group) = entry {
                    let Some(act) = act else {
                        return el();
                    };
                    let row_key = format!("agent-group-row-{}", group.id);
                    let head_key = format!("agent-group-{}", group.id);
                    let toggle_key = format!("{}:{}", agent.id, group.id);
                    let manual_override = s.panel.activity.group_override(&toggle_key);
                    let effective_expanded = group.effective_expanded(manual_override);
                    let shows_pinned_live = group.shows_pinned_live(effective_expanded);
                    let animated = s.frozen_now.is_none() && !s.disconnected();
                    let is_latest_active_group =
                        latest_active_group_id.as_deref() == Some(group.id.as_str());
                    let mut h = DefaultHasher::new();
                    agent.id.hash(&mut h);
                    group.id.hash(&mut h);
                    act.revision.hash(&mut h);
                    effective_expanded.hash(&mut h);
                    shows_pinned_live.hash(&mut h);
                    std::mem::discriminant(&agent.status).hash(&mut h);
                    animated.hash(&mut h);
                    is_latest_active_group.hash(&mut h);
                    activity_bottom_gap.to_bits().hash(&mut h);
                    s.dark().hash(&mut h);
                    std::mem::discriminant(&t.lang).hash(&mut h);
                    t.font_zoom_pct.hash(&mut h);
                    content_w.to_bits().hash(&mut h);
                    let show_children = effective_expanded || shows_pinned_live;
                    if show_children {
                        let mut child_tk_buf = String::new();
                        for &item_ref in &group.items {
                            item_ref.hash(&mut h);
                            match item_ref {
                                ActivityItemRef::Thinking(i) => {
                                    if let Some(seg) = act.thinking.get(i) {
                                        child_tk_buf.clear();
                                        child_tk_buf.push_str(&agent.id);
                                        child_tk_buf.push(':');
                                        child_tk_buf.push_str(&seg.id);
                                        s.panel
                                            .activity
                                            .is_thinking_expanded(&child_tk_buf)
                                            .hash(&mut h);
                                        (latest_active_thinking_id.as_deref()
                                            == Some(seg.id.as_str()))
                                        .hash(&mut h);
                                    }
                                }
                                ActivityItemRef::ToolCall(i) => {
                                    if let Some(tc) = act.tool_calls.get(i) {
                                        child_tk_buf.clear();
                                        child_tk_buf.push_str(&agent.id);
                                        child_tk_buf.push(':');
                                        child_tk_buf.push_str(&tc.id);
                                        s.panel
                                            .activity
                                            .is_tool_expanded(&child_tk_buf)
                                            .hash(&mut h);
                                    }
                                }
                            }
                        }
                    }
                    let hash = h.finish();
                    return memo(row_key, hash, || {
                        let (rev, step) = s.shell.working.agent_spinner_live();
                        let shimmer = s.shell.working.agent_shimmer_live();
                        let is_active = group.is_active();
                        let is_failed_only = group.tool_count > 0
                            && group.failed_tool_count == group.tool_count
                            && group.active_thinking_count == 0;
                        let glyph = if group.running_tool_count > 0 {
                            ui::ActivityGroupGlyph::Running
                        } else if group.active_thinking_count > 0 {
                            ui::ActivityGroupGlyph::ActiveThinking
                        } else if group.failed_tool_count > 0 {
                            ui::ActivityGroupGlyph::Failed
                        } else if group.tool_count > 0 {
                            ui::ActivityGroupGlyph::Done
                        } else {
                            ui::ActivityGroupGlyph::SettledThinking
                        };
                        let running_only = group.tool_count > 0
                            && group.running_tool_count == group.tool_count
                            && group.failed_tool_count == 0;
                        let primary = texts::activity_group_primary(
                            t.lang,
                            group.tool_count,
                            group.running_tool_count,
                            group.failed_tool_count,
                            group.thinking_count,
                            group.active_thinking_count,
                        );
                        let running_label =
                            (group.tool_count > 0 && group.running_tool_count > 0 && !running_only)
                                .then(|| {
                                    texts::activity_group_running(t.lang, group.running_tool_count)
                                });
                        let failed_label = (group.tool_count > 0 && group.failed_tool_count > 0)
                            .then(|| texts::activity_group_failed(t.lang, group.failed_tool_count));
                        let thinking_label = if group.tool_count > 0 {
                            if group.active_thinking_count > 0 {
                                Some(texts::THINKING_ACTIVE.get(t.lang).to_owned())
                            } else if group.thinking_count > 0 {
                                Some(texts::activity_group_thoughts(t.lang, group.thinking_count))
                            } else {
                                None
                            }
                        } else if group.active_thinking_count > 0 && group.thinking_count > 1 {
                            Some(texts::activity_group_thoughts(t.lang, group.thinking_count))
                        } else {
                            None
                        };
                        let duration = group_duration_ms(act, &group.items, now, agent.status)
                            .map(format_activity_duration_ms);
                        let a11y_label = texts::activity_group_a11y(
                            t.lang,
                            group.done_tool_count,
                            group.failed_tool_count,
                            group.running_tool_count,
                            group.thinking_count,
                            duration.as_deref(),
                        );
                        let live_timer = (is_active && animated && is_latest_active_group)
                            .then(|| s.panel.activity.group_timer_live());
                        let visible: Vec<ActivityItemRef> = if effective_expanded {
                            group.items.clone()
                        } else if shows_pinned_live {
                            group
                                .items
                                .iter()
                                .copied()
                                .filter(|&item_ref| match item_ref {
                                    ActivityItemRef::Thinking(i) => {
                                        act.thinking.get(i).is_some_and(|seg| {
                                            effective_thinking_active(seg.active, agent.status)
                                        })
                                    }
                                    ActivityItemRef::ToolCall(i) => {
                                        act.tool_calls.get(i).is_some_and(|tc| {
                                            effective_tool_status(tc.status, agent.status)
                                                == ToolCallStatus::Running
                                        })
                                    }
                                })
                                .collect()
                        } else {
                            Vec::new()
                        };
                        let child_max_w = (content_w - 24.0).max(140.0);
                        let visible_len = visible.len();
                        let children: Vec<El> = visible
                            .into_iter()
                            .enumerate()
                            .filter_map(|(idx, item_ref)| {
                                let child_gap = if idx + 1 == visible_len { 0.0 } else { 2.0 };
                                match item_ref {
                                    ActivityItemRef::Thinking(i) => {
                                        let seg = act.thinking.get(i)?;
                                        let child_tk = format!("{}:{}", agent.id, seg.id);
                                        let child_expanded =
                                            s.panel.activity.is_thinking_expanded(&child_tk);
                                        let is_latest_thinking = latest_active_thinking_id
                                            .as_deref()
                                            == Some(seg.id.as_str());
                                        Some(render_thinking_el(
                                            s,
                                            &t,
                                            &agent.id,
                                            agent.status,
                                            seg,
                                            now,
                                            child_expanded,
                                            animated,
                                            is_latest_thinking,
                                            child_gap,
                                            child_max_w,
                                        ))
                                    }
                                    ActivityItemRef::ToolCall(i) => {
                                        let tc = act.tool_calls.get(i)?;
                                        let child_tk = format!("{}:{}", agent.id, tc.id);
                                        let child_expanded =
                                            s.panel.activity.is_tool_expanded(&child_tk);
                                        Some(render_tool_el(
                                            s,
                                            &t,
                                            &agent.id,
                                            agent.status,
                                            tc,
                                            child_expanded,
                                            animated,
                                            child_gap,
                                            child_max_w,
                                        ))
                                    }
                                }
                            })
                            .collect();
                        let tk = toggle_key.clone();
                        let next = !effective_expanded;
                        ui::activity_group_row(
                            &t,
                            ui::ActivityGroupSpec {
                                key: &head_key,
                                primary: &primary,
                                running_label: running_label.as_deref(),
                                failed_label: failed_label.as_deref(),
                                thinking_label: thinking_label.as_deref(),
                                duration: duration.as_deref(),
                                a11y_label: &a11y_label,
                                glyph,
                                is_active,
                                is_failed_only,
                                expanded: effective_expanded,
                                bottom_gap: activity_bottom_gap,
                            },
                            children,
                            rev,
                            step,
                            shimmer,
                            live_timer,
                            animated,
                            move |s: &mut AppState| {
                                s.panel.activity.set_group_override(tk.clone(), next)
                            },
                        )
                    });
                }
                let (_, _, note, _) = row_layout(agent, show_task_fallback);
                let is_working = matches!(agent.status, Status::Planning | Status::Running);
                let last_agent = last_agent_msg_id.as_deref();
                let failed_note = (agent.status == Status::Failed).then_some(note).flatten();
                let line = match entry {
                    TimelineEntry::Task => Line {
                        id: "task-0",
                        sender: AgentMessageSender::Chief,
                        text: &agent.task,
                        attachments: &[],
                        error: None,
                        reply_to: None,
                        scheduled_run: None,
                        agent_completion: None,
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
                            reply_to: message.reply_to.as_deref(),
                            scheduled_run: message.scheduled_run.as_ref(),
                            agent_completion: message.agent_completion.as_ref(),
                        }
                    }
                    TimelineEntry::Answer => Line {
                        id: "task-1",
                        sender: AgentMessageSender::Agent,
                        text: &agent.answer,
                        attachments: &[],
                        error: None,
                        reply_to: None,
                        scheduled_run: None,
                        agent_completion: None,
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
                            reply_to: None,
                            scheduled_run: None,
                            agent_completion: None,
                        }
                    }
                    TimelineEntry::Thinking(_)
                    | TimelineEntry::ToolCall(_)
                    | TimelineEntry::ActivityGroup(_) => unreachable!(),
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
        .children(load_older)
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
    let reply_to = take_agent_reply(s, &agent_id);
    s.client.send(Workspace::Agents(AgentCommand::SendMessage {
        agent: agent_id.clone(),
        text: content,
        attachments: attached,
        reply_to,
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
    let provider_info = state
        .providers
        .providers
        .iter()
        .find(|p| ui::canonical_provider_id(&p.id) == provider_id);
    let config_default_model = state
        .settings
        .providers
        .iter()
        .find(|p| ui::canonical_provider_id(&p.id) == provider_id)
        .map(|p| p.default_model.as_str())
        .unwrap_or("");
    let effective_model = if !selected_model.trim().is_empty() {
        selected_model.trim()
    } else {
        config_default_model.trim()
    };
    let levels = ui::model_effort_levels(provider_info, effective_model);
    let selected_effort = if levels.is_empty() {
        ""
    } else if let Some(effort) = agent.effort.as_deref().filter(|e| !e.trim().is_empty()) {
        levels
            .iter()
            .find(|l| l.eq_ignore_ascii_case(effort.trim()))
            .map(String::as_str)
            .unwrap_or("")
    } else {
        let chief = state.settings.chief.effort.trim();
        if !chief.is_empty() {
            levels
                .iter()
                .find(|l| l.eq_ignore_ascii_case(chief))
                .map(String::as_str)
                .unwrap_or("")
        } else {
            ""
        }
    };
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
                let canonical = ui::canonical_provider_id(&next_prov).to_owned();
                let state = s.client.state();
                let cfg = state
                    .settings
                    .providers
                    .iter()
                    .find(|p| ui::canonical_provider_id(&p.id) == canonical);
                let default_model = cfg
                    .map(|p| p.default_model.clone())
                    .filter(|m| !m.is_empty());
                let default_effort = cfg.map(|p| p.default_effort.as_str()).unwrap_or("");
                let pinfo = state
                    .providers
                    .providers
                    .iter()
                    .find(|p| ui::canonical_provider_id(&p.id) == canonical);
                let effort = mh_protocol::providers::reconcile_effort_for(
                    pinfo,
                    default_model.as_deref().unwrap_or(""),
                    default_effort,
                );
                s.panel.model_query = TextEdit::default();
                s.client
                    .send(Workspace::Agents(AgentCommand::SetBotProvider {
                        id: aid_prov.clone(),
                        provider: canonical,
                        model: default_model,
                        effort,
                    }));
            } else {
                s.panel.provider_open = false;
            }
        }),
        on_model: Rc::new(move |s: &mut AppState, next_model: String| {
            if is_bot {
                let pinfo = s
                    .client
                    .state()
                    .providers
                    .providers
                    .iter()
                    .find(|p| ui::canonical_provider_id(&p.id) == cur_provider_for_model);
                let effort = mh_protocol::providers::reconcile_effort_for(
                    pinfo,
                    &next_model,
                    &cur_effort_for_model,
                );
                s.client
                    .send(Workspace::Agents(AgentCommand::SetBotProvider {
                        id: aid_model.clone(),
                        provider: cur_provider_for_model.clone(),
                        model: (!next_model.is_empty()).then_some(next_model),
                        effort,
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
    show_pills: bool,
    popover_boundary: Option<&'static str>,
) -> Option<El> {
    let allow_pills = show_pills && !agent.is_bot();
    let model = allow_pills
        .then(|| {
            let demo = s.panel.demo_steps.get(&agent.id).map(Vec::as_slice);
            progress::build(t.lang, agent, &s.client.state().agents, demo)
        })
        .flatten();
    let subagents = allow_pills
        .then(|| progress::build_subagents(t.lang, &agent.id, &s.client.state().agents, now))
        .flatten();
    let bot_learning = agent.is_bot() && crate::shell::learning::bot_visible(s, &agent.id);
    if !is_working && !bot_learning && model.is_none() && subagents.is_none() {
        return None;
    }
    let timer = is_working.then_some(s.shell.working.agent_elapsed.max(0.0));
    let learning_el = bot_learning.then(|| crate::shell::learning::bot_indicator(s, t, agent, now));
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
        let trigger_key = subagents_trigger_key(&agent.id);
        let mut pill = ui::subagents_pill(
            t,
            trigger_key.clone(),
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
            s.panel.bots.learning_popover = None;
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
            let mut panel = ui::attach(panel, &trigger_key, Side::Top, Align::End, 10.0);
            if let Some(boundary) = popover_boundary {
                panel = panel.anchored_in(boundary);
            }
            let panel = ui::dismissable(panel, &trigger_key, |s: &mut AppState, _| {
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
        let trigger_key = progress_trigger_key(&agent.id);
        let mut pill = ui::progress_pill(
            t,
            trigger_key.clone(),
            m.label.clone(),
            m.pct,
            m.done,
            open,
            true,
        )
        .on_press(move |s: &mut AppState| {
            s.panel.subagents_popover = None;
            s.panel.bots.learning_popover = None;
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
            let mut panel = ui::attach(panel, &trigger_key, Side::Top, Align::End, 10.0);
            if let Some(boundary) = popover_boundary {
                panel = panel.anchored_in(boundary);
            }
            let panel = ui::dismissable(panel, &trigger_key, |s: &mut AppState, _| {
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
                    .gap(12.0)
                    .center_y()
                    .children(learning_el)
                    .children(left)
                    .child(spacer()),
            )
            .children(right_pills),
    )
}

fn composer(s: &AppState, t: &Tokens, agent: &Agent, now: UnixMs, options: ChatOptions) -> El {
    let ChatOptions {
        show_provider_picker,
        show_pills,
        top_notice,
        padding_x,
        popover_boundary,
        ..
    } = options;
    let b = t.board;
    let is_working = matches!(agent.status, Status::Planning | Status::Running);
    let ph = texts::message_agent_placeholder(t.lang, &agent.name);
    let target = attachments::ComposerTarget::Agent(agent.id.clone());
    let rec_target = RecordingTarget::Agent(agent.id.clone());
    let has_draft = !s.panel.agent_composer(&agent.id).text.trim().is_empty()
        || !s.shell.attachments.ready(&target).is_empty();
    let aid_edit = agent.id.clone();
    let aid_esc = agent.id.clone();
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
    let card_key = format!("agent-composer-card-{}", agent.id);
    let reply_strip = agent_reply_strip(s, t, agent);
    let mut card = if let Some(active) = recording::active_for(s, &rec_target) {
        ui::composer_card(t)
            .key(card_key.clone())
            .children(reply_strip)
            .child(
                col()
                    .key("agent-composer-body")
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
            if picker::on_key_for(s, &p_key, ev, tx) {
                return true;
            }
            ev.key == Key::Escape && clear_visible_agent_reply(s, &aid_esc)
        })
        .on_focus_change(move |s: &mut AppState, _, tx: &mut Tx| {
            picker::follow_focus_for(s, p_focus.clone(), tx)
        })
        .on_submit(move |s: &mut AppState, tx: &mut Tx| send_agent_chat(s, aid_submit.clone(), tx));
        let prompt = ui::with_tokens(t, prompt, edit_state);
        ui::composer_card(t)
            .key(card_key.clone())
            .children(reply_strip)
            .child(
                col()
                    .key("agent-composer-body")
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
                                                recording::start_for(
                                                    rec_target_start.clone(),
                                                    s,
                                                    tx,
                                                );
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
        card = card.portal(ui::POPOVERS, picker::view_for(s, t, open, &card_key));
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
        .children(status_progress_row(
            s,
            t,
            agent,
            is_working,
            now,
            show_pills,
            popover_boundary,
        ))
        .child(card)
}
