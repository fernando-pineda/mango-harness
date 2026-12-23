use mh_protocol::agents::{Agent, Command as AgentCommand};
use mh_protocol::browser::{Command as BrowserCommand, Controller, Navigation};
use mh_protocol::{AgentId, Command};
use rune::Tx;

use super::options::{self, Acting};
use super::{Draft, browser, drawer, enlarged, list, request, texts, voice};
use crate::app::{AppState, Drawer};
use crate::shell::texts as words;
use crate::ui::UNFOLD;

fn warn_offline(s: &mut AppState, tx: &mut Tx) -> bool {
    let offline = s.disconnected();
    if offline {
        s.notify(texts::OFFLINE.get(s.lang()), tx);
    }
    offline
}

fn announce(s: &mut AppState, done: String, tx: &mut Tx) {
    if !warn_offline(s, tx) {
        s.notify(done, tx);
    }
}

pub fn toggle_menu(s: &mut AppState, tx: &mut Tx) {
    s.panel.menu_open = !s.panel.menu_open;
    if s.panel.menu_open {
        tx.focus_when_shown(list::status_key(s.panel.filter.status), tx.by_keys());
    }
}

pub fn close_menu(s: &mut AppState, _: &mut Tx) {
    s.panel.menu_open = false;
}

pub fn clear_filters(s: &mut AppState) {
    s.panel.filter = Default::default();
    s.panel.query.clear();
}

pub fn toggle_subagents(s: &mut AppState, agent: &str, tx: &mut Tx) {
    tx.motion_curve(UNFOLD);
    if !s.panel.expanded.remove(agent) {
        s.panel.expanded.insert(agent.to_string());
    }
}

pub fn toggle_group(s: &mut AppState, group: &str, tx: &mut Tx) {
    tx.motion_curve(UNFOLD);
    if !s.panel.expanded_groups.remove(group) {
        s.panel.expanded_groups.insert(group.to_string());
    }
}

pub fn open_agent(s: &mut AppState, agent: AgentId, tx: &mut Tx) {
    s.panel.menu_open = false;
    s.nav.drawer = Some(Drawer::Inspector(agent));
    tx.focus(drawer::CLOSE_KEY, tx.by_keys());
}

pub fn close_drawer(s: &mut AppState, tx: &mut Tx) {
    if let Some(Drawer::Inspector(agent) | Drawer::RequestChanges(agent)) = s.nav.drawer.take() {
        tx.focus(list::row_key(&agent), tx.by_keys());
    }
}

pub fn approve(s: &mut AppState, agent: AgentId, gate: Option<String>, done: String, tx: &mut Tx) {
    s.client
        .send(Command::Agents(AgentCommand::ApproveGate { agent, gate }));
    close_drawer(s, tx);
    announce(s, done, tx);
}

pub fn open_options(s: &mut AppState, agent: AgentId, tx: &mut Tx) {
    s.panel.acting = Some(Acting {
        agent,
        removes: false,
    });
    tx.focus_when_shown(options::ACTION_KEY, tx.by_keys());
}

pub fn close_options(s: &mut AppState, _: &mut Tx) {
    s.panel.acting = None;
}

pub fn stop(s: &mut AppState, agent: AgentId, tx: &mut Tx) {
    s.panel.acting = None;
    s.client.send(Command::Agents(AgentCommand::Stop { agent }));
    warn_offline(s, tx);
}

pub fn ask_to_remove(s: &mut AppState, agent: AgentId, tx: &mut Tx) {
    s.panel.acting = Some(Acting {
        agent,
        removes: true,
    });
    tx.focus_when_shown(options::CANCEL_KEY, tx.by_keys());
}

pub fn remove(s: &mut AppState, agent: AgentId, name: &str, tx: &mut Tx) {
    s.panel.acting = None;
    s.client
        .send(Command::Agents(AgentCommand::Dismiss { agent }));
    close_drawer(s, tx);
    announce(s, texts::removing(s.lang(), name), tx);
}

pub fn enlarge(s: &mut AppState, image: String, tx: &mut Tx) {
    voice::stop_all(s);
    s.panel.enlarged = Some(image);
    tx.focus_when_shown(enlarged::CLOSE_KEY, tx.by_keys());
}

pub fn close_enlarged(s: &mut AppState, _: &mut Tx) {
    s.panel.enlarged = None;
}

pub fn open_pr(s: &mut AppState, url: &str, number: u32, tx: &mut Tx) {
    let message = match tx.open_url(url) {
        Ok(()) => texts::pr_opened(s.lang(), number),
        Err(error) => texts::pr_not_opened(s.lang(), number, &error.to_string()),
    };
    s.notify(message, tx);
}

pub fn request_changes(s: &mut AppState, agent: AgentId, gate: Option<String>, tx: &mut Tx) {
    let draft = s.panel.drafts.entry(agent.clone()).or_default();
    if draft.is_blank() {
        draft.gate = gate;
    }
    draft.note.set_caret(draft.note.text.len());
    let first = if draft.voice.is_some() {
        voice::SEND_KEY
    } else {
        request::NOTE_KEY
    };
    s.nav.drawer = Some(Drawer::RequestChanges(agent));
    tx.focus(first, false);
}

pub fn cancel_request(s: &mut AppState, agent: AgentId, tx: &mut Tx) {
    let gate = drawer::agent(s).and_then(Agent::gate_id);
    let draft = s.panel.drafts.get_mut(&agent);
    let answers = |draft: &&mut Draft| draft.voice.is_none() || gate.is_some();
    if let Some(draft) = draft.filter(|draft| draft.sent.is_none()).filter(answers) {
        draft.gate = gate;
    }
    s.nav.drawer = Some(Drawer::Inspector(agent));
    let returns = drawer::agent(s).is_some_and(drawer::takes_messages);
    let back = if returns {
        drawer::REQUEST_KEY
    } else {
        drawer::CLOSE_KEY
    };
    tx.focus(back, tx.by_keys());
}

pub fn send_request(s: &mut AppState, agent: AgentId, name: &str, tx: &mut Tx) {
    let Some(shown) = drawer::agent(s).cloned() else {
        return;
    };
    let ready = |draft: &&mut Draft| {
        let is_free = request::blocked(&shown, &draft.gate).is_none();
        is_free && draft.sent.is_none() && !draft.is_blank()
    };
    let Some(draft) = s.panel.drafts.get_mut(&agent).filter(ready) else {
        tx.focus(request::NOTE_KEY, false);
        return;
    };
    if let Some(voice) = &mut draft.voice {
        voice.stop();
        if voice.is_empty() {
            draft.drop_voice();
            s.notify(words::NO_AUDIO.get(s.lang()), tx);
            tx.focus_when_shown(request::NOTE_KEY, false);
            return;
        }
    }
    let done = if draft.voice.is_some() {
        texts::voice_sent
    } else if drawer::has_review(&shown) {
        texts::changes_sent
    } else {
        texts::reply_sent
    };
    let request = draft.request(&agent);
    draft.refused = None;
    draft.sent = Some(request.clone());
    s.client.send(request);
    close_drawer(s, tx);
    announce(s, done(s.lang(), name), tx);
}

pub fn open_browser(s: &mut AppState, agent: AgentId, tx: &mut Tx) {
    s.panel.menu_open = false;
    s.nav.drawer = None;
    s.nav.browser = Some(agent);
    tx.focus(browser::CLOSE_KEY, tx.by_keys());
}

pub fn close_browser(s: &mut AppState, tx: &mut Tx) {
    let Some(agent) = s.nav.browser.take() else {
        return;
    };
    tx.focus(list::browser_key(&agent), tx.by_keys());
    if s.panel.controlling.take_if(|held| *held == agent).is_some() {
        s.client
            .send(Command::Browser(BrowserCommand::ReleaseControl { agent }));
    }
}

pub fn toggle_control(s: &mut AppState, agent: AgentId) {
    let command = if owner_in_control(s, &agent) {
        s.panel.controlling = None;
        BrowserCommand::ReleaseControl { agent }
    } else {
        s.panel.controlling = Some(agent.clone());
        BrowserCommand::TakeControl { agent }
    };
    s.client.send(Command::Browser(command));
}

pub fn navigate(s: &mut AppState, agent: AgentId, action: Navigation) {
    s.client
        .send(Command::Browser(BrowserCommand::Navigate { agent, action }));
}

fn owner_in_control(s: &AppState, agent: &str) -> bool {
    s.client
        .state()
        .browser
        .session(agent)
        .is_some_and(|session| session.controller == Controller::Owner)
}
