use std::sync::Mutex;
use std::time::Duration;

use mh_protocol::AgentId;
use mh_protocol::browser::{Controller, Session};
use reqwest::Method;
use tokio::sync::watch;
use tokio::time::Instant;

use crate::error::{Error, Result};
use crate::layout::{HEIGHT, Slot, WIDTH};
use crate::page::Page;
use crate::slack::is_slack;
use crate::voxl::Voxl;

const SETTLED: &str = "/wait?idle=300&timeout=3000";

#[derive(Clone, Debug)]
pub struct Dialog {
    pub session: String,
    pub url: String,
    pub says: String,
}

#[derive(Default)]
pub enum Published {
    #[default]
    Never,
    Session(Session),
    Closed,
}

#[derive(Clone)]
pub struct Tab {
    pub page: Page,
    pub url: String,
    pub title: String,
}

pub struct Browser {
    pub agent: AgentId,
    pub slot: Slot,
    pub voxl: Voxl,
    pub recording: tokio::sync::Mutex<Option<u64>>,
    pub control: watch::Sender<Controller>,
    pub dialog: watch::Sender<Option<Dialog>>,
    pub joining: watch::Sender<usize>,
    pub published: Mutex<Published>,
    left_at: tokio::sync::Mutex<Option<String>>,
    tabs: Mutex<Vec<Tab>>,
    used: Mutex<Instant>,
}

impl Browser {
    pub fn new(agent: AgentId, slot: Slot, voxl: Voxl, tab: Tab, left_at: Option<String>) -> Self {
        Self {
            agent,
            slot,
            voxl,
            recording: tokio::sync::Mutex::default(),
            control: watch::Sender::new(Controller::Agent),
            dialog: watch::Sender::default(),
            joining: watch::Sender::default(),
            published: Mutex::default(),
            left_at: tokio::sync::Mutex::new(left_at),
            tabs: Mutex::new(vec![tab]),
            used: Mutex::new(Instant::now()),
        }
    }

    pub fn session(&self) -> Session {
        let (url, title) = self
            .tabs
            .lock()
            .unwrap()
            .last()
            .map(|tab| (tab.url.clone(), tab.title.clone()))
            .unwrap_or_default();
        Session {
            agent: self.agent.clone(),
            url,
            title,
            width: WIDTH,
            height: HEIGHT,
            controller: *self.control.borrow(),
            stream_path: format!("/v1/browser/{}/stream", self.agent),
        }
    }

    pub fn touch(&self) {
        self.keep(Duration::ZERO);
    }

    pub fn keep(&self, time: Duration) {
        let mut used = self.used.lock().unwrap();
        *used = (*used).max(Instant::now() + time);
    }

    pub fn unused_for(&self) -> Duration {
        self.used.lock().unwrap().elapsed()
    }

    pub fn page(&self) -> Result<Page> {
        self.tabs
            .lock()
            .unwrap()
            .last()
            .map(|tab| tab.page.clone())
            .ok_or(Error::Closed)
    }

    pub fn tabs(&self) -> Vec<Tab> {
        self.tabs.lock().unwrap().clone()
    }

    pub fn has(&self, matches: impl Fn(&Page) -> bool) -> bool {
        self.tabs.lock().unwrap().iter().any(|t| matches(&t.page))
    }

    pub fn add(&self, tab: Tab) {
        self.tabs.lock().unwrap().push(tab);
    }

    pub fn describe(&self, target: &str, url: String, title: String) {
        let mut tabs = self.tabs.lock().unwrap();
        if let Some(tab) = tabs.iter_mut().find(|t| t.page.target == target) {
            tab.url = url;
            tab.title = title;
        }
    }

    pub fn remove(&self, target: &str) -> usize {
        let mut tabs = self.tabs.lock().unwrap();
        for gone in tabs.extract_if(.., |t| t.page.target == target) {
            self.forget_dialog(&gone.page.session);
        }
        tabs.len()
    }

    pub async fn switch(&self, target: &str) -> Result<()> {
        let page = {
            let mut tabs = self.tabs.lock().unwrap();
            let index = tabs
                .iter()
                .position(|t| t.page.target == target)
                .ok_or_else(|| Error::Page("there is no such tab".into()))?;
            let tab = tabs.remove(index);
            tabs.push(tab.clone());
            tab.page
        };
        page.show().await
    }

    pub async fn start_over(&self) {
        self.left_at.lock().await.take();
    }

    pub async fn resume(&self) {
        let mut left_at = self.left_at.lock().await;
        let Some(url) = left_at.take() else { return };
        let resumed = async { self.act(self.page()?.navigate(&url)).await };
        if let Err(error) = resumed.await {
            tracing::debug!(%error, agent = self.agent, "the last page did not come back");
        }
    }

    pub fn forget_dialog(&self, session: &str) {
        self.dialog
            .send_if_modified(|open| open.take_if(|dialog| dialog.session == session).is_some());
    }

    pub async fn answer_dialog(&self, accept: bool, text: Option<&str>) -> Result<()> {
        let dialog = self.dialog.borrow().clone();
        let dialog = dialog.ok_or_else(|| Error::Page("no dialog is open".into()))?;
        let tab = self
            .tabs()
            .into_iter()
            .find(|tab| tab.page.session == dialog.session)
            .ok_or_else(|| Error::Page("the tab with the dialog is gone".into()))?;
        let places = [dialog.url, tab.url, tab.page.origin().await?];
        if places.iter().any(|place| is_slack(place)) {
            return Err(Error::Slack);
        }
        self.forget_dialog(&dialog.session);
        tab.page.answer_dialog(accept, text).await
    }

    pub async fn act<T>(&self, action: impl Future<Output = Result<T>>) -> Result<T> {
        unless_dialog(self.dialog.subscribe(), action).await
    }

    pub async fn drive<T>(&self, action: impl Future<Output = Result<T>>) -> Result<T> {
        self.act(unless_taken(self.control.subscribe(), action))
            .await
    }

    pub async fn settle(&self) -> Result<()> {
        self.voxl
            .request(Method::GET, SETTLED)
            .send()
            .await?
            .error_for_status()?
            .bytes()
            .await?;
        let mut joining = self.joining.subscribe();
        let _ = joining.wait_for(|count| *count == 0).await;
        Ok(())
    }
}

async fn unless_dialog<T>(
    mut dialog: watch::Receiver<Option<Dialog>>,
    action: impl Future<Output = Result<T>>,
) -> Result<T> {
    tokio::select! {
        biased;
        Ok(open) = dialog.wait_for(Option::is_some) => {
            Err(Error::Dialog(open.as_ref().map(|d| d.says.clone()).unwrap_or_default()))
        }
        done = action => done,
    }
}

async fn unless_taken<T>(
    mut control: watch::Receiver<Controller>,
    action: impl Future<Output = Result<T>>,
) -> Result<T> {
    tokio::select! {
        biased;
        Ok(_) = control.wait_for(|c| *c == Controller::Owner) => Err(Error::OwnerInControl),
        done = action => done,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::{pending, ready};

    #[tokio::test]
    async fn taking_control_stops_an_agent_action_halfway() {
        let control = watch::Sender::new(Controller::Agent);
        let action = tokio::spawn(unless_taken(control.subscribe(), pending::<Result<()>>()));
        control.send_replace(Controller::Owner);
        assert!(matches!(action.await.unwrap(), Err(Error::OwnerInControl)));
    }

    #[tokio::test]
    async fn an_agent_action_never_starts_while_the_owner_has_control() {
        let control = watch::Sender::new(Controller::Owner);
        let action = async { unreachable!("the action ran") };
        let refused: Result<()> = unless_taken(control.subscribe(), action).await;
        assert!(matches!(refused, Err(Error::OwnerInControl)));
    }

    #[tokio::test]
    async fn a_dialog_answers_an_action_the_page_is_blocking() {
        let dialog = watch::Sender::new(None);
        let action = tokio::spawn(unless_dialog(dialog.subscribe(), pending::<Result<()>>()));
        dialog.send_replace(Some(Dialog {
            session: "page-1".into(),
            url: "https://example.com/".into(),
            says: "alert \"Saved\"".into(),
        }));
        let error = action.await.unwrap().unwrap_err();
        assert_eq!(error.to_string(), "a page dialog is open: alert \"Saved\"");
        dialog.send_replace(None);
        let done = unless_dialog(dialog.subscribe(), ready(Ok(7))).await;
        assert_eq!(done.unwrap(), 7);
    }
}
