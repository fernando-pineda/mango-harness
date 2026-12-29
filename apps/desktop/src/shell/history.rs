use std::collections::HashSet;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

use mh_protocol::agents::{AgentMessage, GroupMessage};
use mh_protocol::chat::Message;
use mh_protocol::history::{HISTORY_DEFAULT_LIMIT, HistoryPage};
use mh_protocol::{AgentId, GroupId};
use rune::{Cursor, El, Tx, row, text};

use super::texts;
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::sans;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum HistoryTarget {
    Chat,
    Agent(AgentId),
    Group(GroupId),
}

enum LoadedPage {
    Chat(Result<HistoryPage<Message>, String>),
    Agent(AgentId, Result<HistoryPage<AgentMessage>, String>),
    Group(GroupId, Result<HistoryPage<GroupMessage>, String>),
}

pub struct HistoryState {
    loading: HashSet<HistoryTarget>,
    done_tx: Sender<LoadedPage>,
    done_rx: Receiver<LoadedPage>,
}

impl Default for HistoryState {
    fn default() -> Self {
        let (done_tx, done_rx) = channel();
        Self {
            loading: HashSet::new(),
            done_tx,
            done_rx,
        }
    }
}

impl HistoryState {
    pub fn is_loading(&self, target: &HistoryTarget) -> bool {
        self.loading.contains(target)
    }
}

pub fn load_older(s: &mut AppState, target: HistoryTarget, tx: &mut Tx) {
    if s.shell.history.loading.contains(&target) {
        return;
    }
    if s.client.endpoint().is_none() {
        return;
    }
    let done = s.shell.history.done_tx.clone();
    let waker = s.waker_clone();
    match target.clone() {
        HistoryTarget::Chat => {
            let before = s.client.state().chat.messages.first().map(|m| m.id.clone());
            let read = s
                .client
                .chat_history_reader(before.as_deref(), Some(HISTORY_DEFAULT_LIMIT));
            s.shell.history.loading.insert(target.clone());
            if thread::Builder::new()
                .name("mh-history-chat".into())
                .spawn(move || {
                    let result = read().map_err(|e| e.to_string());
                    let _ = done.send(LoadedPage::Chat(result));
                    if let Some(wake) = waker {
                        wake();
                    }
                })
                .is_err()
            {
                s.shell.history.loading.remove(&target);
                s.notify_error(texts::HISTORY_LOAD_FAILED.get(s.lang()), tx);
            }
        }
        HistoryTarget::Agent(agent_id) => {
            let before = s
                .client
                .state()
                .agents
                .agents
                .iter()
                .find(|a| a.id == agent_id)
                .and_then(|a| a.messages.first())
                .map(|m| m.id.clone());
            let read = s.client.agent_history_reader(
                &agent_id,
                before.as_deref(),
                Some(HISTORY_DEFAULT_LIMIT),
            );
            s.shell.history.loading.insert(target.clone());
            if thread::Builder::new()
                .name("mh-history-agent".into())
                .spawn(move || {
                    let result = read().map_err(|e| e.to_string());
                    let _ = done.send(LoadedPage::Agent(agent_id, result));
                    if let Some(wake) = waker {
                        wake();
                    }
                })
                .is_err()
            {
                s.shell.history.loading.remove(&target);
                s.notify_error(texts::HISTORY_LOAD_FAILED.get(s.lang()), tx);
            }
        }
        HistoryTarget::Group(group_id) => {
            let before = s
                .client
                .state()
                .agents
                .groups
                .iter()
                .find(|g| g.id == group_id)
                .and_then(|g| g.messages.first())
                .map(|m| m.id.clone());
            let read = s.client.group_history_reader(
                &group_id,
                before.as_deref(),
                Some(HISTORY_DEFAULT_LIMIT),
            );
            s.shell.history.loading.insert(target.clone());
            if thread::Builder::new()
                .name("mh-history-group".into())
                .spawn(move || {
                    let result = read().map_err(|e| e.to_string());
                    let _ = done.send(LoadedPage::Group(group_id, result));
                    if let Some(wake) = waker {
                        wake();
                    }
                })
                .is_err()
            {
                s.shell.history.loading.remove(&target);
                s.notify_error(texts::HISTORY_LOAD_FAILED.get(s.lang()), tx);
            }
        }
    }
}

pub fn poll(s: &mut AppState, tx: &mut Tx) -> bool {
    let mut changed = false;
    while let Ok(loaded) = s.shell.history.done_rx.try_recv() {
        changed = true;
        match loaded {
            LoadedPage::Chat(result) => {
                s.shell.history.loading.remove(&HistoryTarget::Chat);
                match result {
                    Ok(page) => s.client.prepend_chat_history(page),
                    Err(_) => s.notify_error(texts::HISTORY_LOAD_FAILED.get(s.lang()), tx),
                }
            }
            LoadedPage::Agent(agent_id, result) => {
                s.shell
                    .history
                    .loading
                    .remove(&HistoryTarget::Agent(agent_id.clone()));
                match result {
                    Ok(page) => s.client.prepend_agent_history(&agent_id, page),
                    Err(_) => s.notify_error(texts::HISTORY_LOAD_FAILED.get(s.lang()), tx),
                }
            }
            LoadedPage::Group(group_id, result) => {
                s.shell
                    .history
                    .loading
                    .remove(&HistoryTarget::Group(group_id.clone()));
                match result {
                    Ok(page) => s.client.prepend_group_history(&group_id, page),
                    Err(_) => s.notify_error(texts::HISTORY_LOAD_FAILED.get(s.lang()), tx),
                }
            }
        }
    }
    changed
}

pub fn load_older_button(s: &AppState, t: &Tokens, target: HistoryTarget) -> El {
    let loading = s.shell.history.is_loading(&target);
    let label = if loading {
        texts::LOADING_OLDER_MESSAGES.get(t.lang)
    } else {
        texts::LOAD_OLDER_MESSAGES.get(t.lang)
    };
    let key = match &target {
        HistoryTarget::Chat => "load-older-chat".to_owned(),
        HistoryTarget::Agent(id) => format!("load-older-agent-{id}"),
        HistoryTarget::Group(id) => format!("load-older-group-{id}"),
    };
    let mut btn = row()
        .key(key)
        .role("button")
        .label(label)
        .center_y()
        .px(12.0)
        .py(5.0)
        .radius(999.0)
        .fill(t.chip)
        .border(1.0, t.board.separator_border)
        .child(
            text(label)
                .font(sans(12.0, 500.0, 16.0, -0.004))
                .color(if loading { t.text_3 } else { t.text_2 }),
        );
    if !loading {
        btn = btn
            .hover_fill(t.hover)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .press_on_return()
            .focus_ring(2.0, 0.0, t.board.border_focus_ring)
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                load_older(s, target.clone(), tx);
            });
    }
    row()
        .w_full()
        .justify_center()
        .pt(14.0)
        .pb(4.0)
        .no_scroll_anchor()
        .child(btn)
}
