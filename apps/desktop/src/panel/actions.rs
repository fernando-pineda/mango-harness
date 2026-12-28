use mh_protocol::agents::Command as AgentCommand;
use mh_protocol::browser::{Command as BrowserCommand, Controller, Navigation};
use mh_protocol::{AgentId, Command};
use rune::Tx;

use super::{browser, drawer, list, texts};
use crate::app::{AppState, Drawer};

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

pub fn open_agent(s: &mut AppState, agent: AgentId, tx: &mut Tx) {
    let switching = !matches!(&s.nav.drawer, Some(Drawer::Inspector(cur)) if cur == &agent);
    s.panel.progress_popover = None;
    s.panel.subagents_popover = None;
    s.panel.provider_open = false;
    s.nav.drawer = Some(Drawer::Inspector(agent));
    tx.focus(drawer::CLOSE_KEY, tx.by_keys());
    if switching {
        tx.scroll_to_bottom("drawer-body");
    }
}

pub fn close_drawer(s: &mut AppState, tx: &mut Tx) {
    s.panel.progress_popover = None;
    s.panel.subagents_popover = None;
    s.panel.provider_open = false;
    if let Some(Drawer::Inspector(agent)) = s.nav.drawer.take() {
        tx.focus(list::row_key(&agent), tx.by_keys());
    }
}

pub fn stop(s: &mut AppState, agent: AgentId, tx: &mut Tx) {
    s.client.send(Command::Agents(AgentCommand::Stop { agent }));
    warn_offline(s, tx);
}

pub fn remove(s: &mut AppState, agent: AgentId, name: &str, tx: &mut Tx) {
    s.client
        .send(Command::Agents(AgentCommand::Dismiss { agent }));
    close_drawer(s, tx);
    announce(s, texts::removing(s.lang(), name), tx);
}

pub fn open_browser(s: &mut AppState, agent: AgentId, tx: &mut Tx) {
    s.nav.drawer = None;
    s.nav.browser = Some(agent);
    tx.focus(browser::CLOSE_KEY, tx.by_keys());
}

pub fn close_browser(s: &mut AppState, tx: &mut Tx) {
    let Some(agent) = s.nav.browser.take() else {
        return;
    };
    tx.focus(list::row_key(&agent), tx.by_keys());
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
