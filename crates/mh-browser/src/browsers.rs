use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mh_core::{Ctx, Hub};
use mh_protocol::AgentId;
use mh_protocol::browser::{Controller, Event, Navigation};
use serde_json::{Value, json};
use tokio::fs;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{mpsc, watch};
use tokio::task::{JoinHandle, JoinSet};

use crate::browser::{Browser, Dialog, Published, Tab};
use crate::cdp;
use crate::error::{Error, Result};
use crate::host::Host;
use crate::layout::Slot;
use crate::page::{Page, string, window_of};
use crate::programs::Programs;
use crate::slack;
use crate::voxl::Voxl;

const BLANK: &str = "about:blank";
const IDLE: Duration = Duration::from_secs(5 * 60);
const CHECK: Duration = Duration::from_secs(15);
const CLOSING: Duration = Duration::from_secs(2);
const LOOKING: Duration = Duration::from_secs(2);

pub struct Browsers {
    dir: PathBuf,
    hub: Arc<dyn Hub>,
    http: reqwest::Client,
    host: tokio::sync::Mutex<Option<Arc<Host>>>,
    open: Mutex<HashMap<AgentId, Arc<Browser>>>,
    left_at: Mutex<HashMap<AgentId, String>>,
    stopping: watch::Sender<bool>,
}

impl Browsers {
    pub fn new(ctx: Ctx) -> Self {
        Self {
            dir: ctx.data_dir.join("browser"),
            hub: ctx.hub,
            http: reqwest::Client::builder()
                .no_proxy()
                .build()
                .expect("a client without options is always valid"),
            host: tokio::sync::Mutex::default(),
            open: Mutex::default(),
            left_at: Mutex::default(),
            stopping: watch::Sender::default(),
        }
    }

    pub fn get(&self, agent: &str) -> Result<Arc<Browser>> {
        self.open
            .lock()
            .unwrap()
            .get(agent)
            .cloned()
            .ok_or(Error::Closed)
    }

    fn all(&self) -> Vec<Arc<Browser>> {
        self.open.lock().unwrap().values().cloned().collect()
    }

    fn holds(&self, browser: &Browser) -> bool {
        let open = self.open.lock().unwrap();
        open.get(&browser.agent)
            .is_some_and(|b| std::ptr::eq(&**b, browser))
    }

    pub async fn open(self: &Arc<Self>, agent: &str) -> Result<Arc<Browser>> {
        let (browsers, agent) = (self.clone(), agent.to_owned());
        let opening = tokio::spawn(async move {
            let mut stopping = browsers.stopping.subscribe();
            let mut host = browsers.host.lock().await;
            tokio::select! {
                biased;
                _ = stopping.wait_for(|stopping| *stopping) => Err(Error::Stopping),
                opened = browsers.open_in(&mut host, &agent) => opened,
            }
        });
        opening.await.map_err(|_| Error::Gone)?
    }

    async fn open_in(
        self: &Arc<Self>,
        current: &mut Option<Arc<Host>>,
        agent: &str,
    ) -> Result<Arc<Browser>> {
        if let Ok(browser) = self.get(agent) {
            return Ok(browser);
        }
        let programs = Programs::find()?;
        let host = match &*current {
            Some(host) => host.clone(),
            None => {
                let (paused, requests) = mpsc::unbounded_channel();
                let host = Arc::new(Host::start(&programs, &self.dir, paused).await?);
                *current = Some(host.clone());
                tokio::spawn(self.clone().follow(host.clone()));
                tokio::spawn(self.clone().filter(host.clone(), requests));
                host
            }
        };
        match self.join(&programs, &host, agent).await {
            Ok(browser) => {
                let browser = Arc::new(browser);
                self.open
                    .lock()
                    .unwrap()
                    .insert(agent.into(), browser.clone());
                self.publish(&browser);
                tokio::spawn(self.clone().outlive(browser.clone()));
                Ok(browser)
            }
            Err(error) => {
                if self.all().is_empty() {
                    *current = None;
                    host.stop().await;
                }
                Err(error)
            }
        }
    }

    async fn join(&self, programs: &Programs, host: &Arc<Host>, agent: &str) -> Result<Browser> {
        let slot = Slot::first_free(self.all().iter().map(|b| b.slot)).ok_or(Error::Full)?;
        let bounds = slot.window(0, 0);
        let created = host
            .cdp
            .call(
                None,
                "Target.createTarget",
                json!({
                    "url": BLANK, "newWindow": true, "left": bounds.left, "top": bounds.top,
                    "width": bounds.width, "height": bounds.height,
                }),
            )
            .await?;
        let page = Page::attach(host.clone(), string(&created["targetId"])).await?;
        let ready = async {
            let run_dir = self.dir.join("run");
            page.place(slot).await?;
            Voxl::start(
                &programs.voxl,
                &host.display,
                &run_dir,
                slot,
                self.http.clone(),
            )
            .await
        };
        match ready.await {
            Ok(voxl) => {
                let tab = Tab {
                    page,
                    url: BLANK.into(),
                    title: String::new(),
                };
                let left_at = self.left_at.lock().unwrap().get(agent).cloned();
                Ok(Browser::new(agent.into(), slot, voxl, tab, left_at))
            }
            Err(error) => {
                page.close().await?;
                Err(error)
            }
        }
    }

    pub fn close(self: &Arc<Self>, agent: &str) -> Result<JoinHandle<()>> {
        let browser = self.get(agent)?;
        let browsers = self.clone();
        Ok(tokio::spawn(async move { browsers.end(&browser).await }))
    }

    async fn end(&self, browser: &Browser) {
        let mut current = self.host.lock().await;
        if !self.holds(browser) {
            return;
        }
        self.open.lock().unwrap().remove(&browser.agent);
        browser.voxl.stop().await;
        self.forget(browser);
        if self.all().is_empty() {
            if let Some(host) = current.take() {
                host.stop().await;
            }
            return;
        }
        let closing = async {
            for tab in browser.tabs() {
                if let Err(error) = tab.page.close().await {
                    tracing::warn!(%error, agent = browser.agent, "a tab did not close");
                }
            }
        };
        if tokio::time::timeout(CLOSING, closing).await.is_err() {
            tracing::warn!(
                agent = browser.agent,
                "the browser is slow to close its tabs"
            );
        }
    }

    async fn outlive(self: Arc<Self>, browser: Arc<Browser>) {
        browser.voxl.ended().await;
        if self.holds(&browser) {
            tracing::warn!(agent = browser.agent, "voxl died, closing its browser");
            self.end(&browser).await;
        }
    }

    fn forget(&self, browser: &Browser) {
        let session = browser.session();
        if session.url != BLANK && !session.url.is_empty() {
            self.left_at
                .lock()
                .unwrap()
                .insert(session.agent.clone(), session.url);
        }
        let mut published = browser.published.lock().unwrap();
        *published = Published::Closed;
        self.emit(Event::SessionClosed {
            agent: session.agent,
        });
    }

    pub fn control(&self, agent: &str, controller: Controller) -> Result<()> {
        let browser = self.get(agent)?;
        browser.touch();
        browser.control.send_replace(controller);
        self.publish(&browser);
        Ok(())
    }

    pub async fn navigate(&self, agent: &str, action: Navigation) -> Result<()> {
        let browser = self.get(agent)?;
        if *browser.control.borrow() != Controller::Owner {
            return Err(Error::AgentInControl);
        }
        browser.touch();
        browser.act(browser.page()?.step(action)).await?;
        Ok(())
    }

    pub async fn uploadable(&self, files: &[String]) -> Result<Vec<PathBuf>> {
        let projects = self.hub.snapshot().settings.projects;
        let projects = projects.iter().map(|project| under_home(&project.path));
        let worktrees = self.dir.with_file_name("worktrees");
        let mut open = Vec::new();
        for folder in projects.chain([worktrees, std::env::temp_dir()]) {
            if let Ok(folder) = fs::canonicalize(folder).await {
                open.push(folder);
            }
        }
        let own = fs::canonicalize(&self.dir).await?;
        let mut uploadable = Vec::new();
        for file in files {
            let file = fs::canonicalize(file).await?;
            let shared = open.iter().any(|folder| is_visible_in(folder, &file));
            if !shared || file.starts_with(&own) || !fs::metadata(&file).await?.is_file() {
                return Err(Error::Page(
                    "only visible files in a project or in the temporary folder can be uploaded"
                        .into(),
                ));
            }
            uploadable.push(file);
        }
        Ok(uploadable)
    }

    pub fn emit(&self, event: Event) {
        self.hub.emit(mh_protocol::Event::Browser(event));
    }

    pub fn publish(&self, browser: &Browser) {
        let mut published = browser.published.lock().unwrap();
        let session = browser.session();
        let news = match &*published {
            Published::Never => true,
            Published::Session(last) => *last != session,
            Published::Closed => false,
        };
        if news {
            *published = Published::Session(session.clone());
            self.emit(Event::SessionUpserted(session));
        }
    }

    async fn follow(self: Arc<Self>, host: Arc<Host>) {
        let Some(mut events) = host.cdp.events() else {
            return self.lost(&host).await;
        };
        let mut check = tokio::time::interval(CHECK);
        loop {
            tokio::select! {
                event = events.recv() => match event {
                    Ok(event) => self.heed(&host, event),
                    Err(RecvError::Lagged(missed)) => {
                        tracing::warn!(missed, "browser events were dropped");
                    }
                    Err(RecvError::Closed) => return self.lost(&host).await,
                },
                _ = check.tick() => self.reap(),
            }
        }
    }

    async fn lost(&self, host: &Arc<Host>) {
        let current = self.host.lock().await;
        if current.as_ref().is_some_and(|c| Arc::ptr_eq(c, host)) {
            self.clear(current).await;
        }
    }

    pub async fn stop(&self) {
        self.stopping.send_replace(true);
        self.clear(self.host.lock().await).await;
    }

    async fn clear(&self, mut current: tokio::sync::MutexGuard<'_, Option<Arc<Host>>>) {
        let browsers = std::mem::take(&mut *self.open.lock().unwrap());
        let mut stopping = JoinSet::new();
        for browser in browsers.into_values() {
            stopping.spawn(browser.voxl.stop());
            self.forget(&browser);
        }
        stopping.join_all().await;
        if let Some(host) = current.take() {
            host.stop().await;
        }
    }

    fn reap(self: &Arc<Self>) {
        for browser in self.all() {
            if browser.unused_for() < IDLE {
                continue;
            }
            let controller = *browser.control.borrow();
            let ended = match controller {
                Controller::Owner => self.control(&browser.agent, Controller::Agent),
                Controller::Agent => self.close(&browser.agent).map(drop),
            };
            if let Err(error) = ended {
                tracing::warn!(%error, agent = browser.agent, "could not release a browser");
            }
        }
    }

    fn heed(self: &Arc<Self>, host: &Arc<Host>, event: cdp::Event) {
        let info = &event.params["targetInfo"];
        match event.method.as_str() {
            "Target.targetCreated" if info["type"] == "page" => {
                let target = string(&info["targetId"]);
                if self.showing(|page| page.target == target).is_none() {
                    let opener = info["openerId"].as_str().map(str::to_owned);
                    tokio::spawn(self.clone().adopt(host.clone(), target, opener));
                }
            }
            "Target.targetInfoChanged" => {
                let target = string(&info["targetId"]);
                if let Some(browser) = self.showing(|page| page.target == target) {
                    browser.describe(&target, string(&info["url"]), string(&info["title"]));
                    self.publish(&browser);
                }
            }
            "Target.targetDestroyed" => {
                let target = string(&event.params["targetId"]);
                if let Some(browser) = self.showing(|page| page.target == target) {
                    tokio::spawn(self.clone().left(browser, target));
                }
            }
            "Page.javascriptDialogOpening" => self.dialog_opened(event),
            "Page.javascriptDialogClosed" => self.dialog_closed(event),
            _ => {}
        }
    }

    async fn filter(
        self: Arc<Self>,
        host: Arc<Host>,
        mut requests: mpsc::UnboundedReceiver<Value>,
    ) {
        while let Some(paused) = requests.recv().await {
            tokio::spawn(self.clone().judge(host.clone(), paused));
        }
    }

    async fn judge(self: Arc<Self>, host: Arc<Host>, paused: Value) {
        let id = &paused["requestId"];
        let (method, params) = if self.lets_through(&host, &paused).await {
            ("Fetch.continueRequest", json!({ "requestId": id }))
        } else {
            tracing::info!(kind = %paused["resourceType"], "refused a request to Slack");
            let reason = "BlockedByClient";
            (
                "Fetch.failRequest",
                json!({ "requestId": id, "errorReason": reason }),
            )
        };
        if let Err(error) = host.cdp.call(None, method, params).await {
            tracing::debug!(%error, "a paused request went away");
        }
    }

    async fn lets_through(&self, host: &Host, paused: &Value) -> bool {
        let request = &paused["request"];
        let [url, method, frame] =
            [&request["url"], &request["method"], &paused["frameId"]].map(string);
        if slack::is_elsewhere(&url) {
            return true;
        }
        let reads = method == "GET" && !slack::calls_api(&url);
        let from_slack = match slack::sender(&request["headers"]) {
            Some(sender) => slack::is_slack(sender),
            None => reads && self.shows_slack(host, &frame).await,
        };
        if paused["resourceType"] != "Document" {
            return from_slack;
        }
        if reads && (from_slack || is_tab(host, &frame).await) {
            return true;
        }
        (from_slack || !slack::calls_api(&url)) && self.owner_drives(host, &frame).await
    }

    async fn shows_slack(&self, host: &Host, id: &str) -> bool {
        let place = match self.frame(id).await {
            Some((_, frame)) => string(&frame["securityOrigin"]),
            None => match target_info(host, id).await {
                Some(worker) => string(&worker["url"]),
                None => return false,
            },
        };
        slack::is_slack(&place)
    }

    async fn frame(&self, id: &str) -> Option<(Arc<Browser>, Value)> {
        let mut looking = JoinSet::new();
        for browser in self.all() {
            for tab in browser.tabs() {
                let (browser, id) = (browser.clone(), id.to_owned());
                looking.spawn(async move {
                    let frames = tab.page.frames().await.ok()?;
                    let frame = frames.into_iter().find(|frame| frame["id"] == id)?;
                    Some((browser, frame))
                });
            }
        }
        let found = async {
            while let Some(looked) = looking.join_next().await {
                if let Ok(Some(found)) = looked {
                    return Some(found);
                }
            }
            None
        };
        tokio::time::timeout(LOOKING, found).await.ok().flatten()
    }

    async fn owner_drives(&self, host: &Host, frame: &str) -> bool {
        let opener = target_info(host, frame).await;
        let opener = opener.map(|info| string(&info["openerId"]));
        let browser =
            self.showing(|page| page.target == frame || Some(&page.target) == opener.as_ref());
        let browser = match browser {
            Some(browser) => Some(browser),
            None => self.frame(frame).await.map(|(browser, _)| browser),
        };
        browser.is_some_and(|browser| *browser.control.borrow() == Controller::Owner)
    }

    fn showing(&self, matches: impl Fn(&Page) -> bool) -> Option<Arc<Browser>> {
        self.all().into_iter().find(|b| b.has(&matches))
    }

    fn dialog_opened(&self, event: cdp::Event) {
        let Some(session) = event.session else { return };
        if let Some(browser) = self.showing(|page| page.session == session) {
            let (url, says) = (string(&event.params["url"]), says(&event.params));
            browser
                .dialog
                .send_replace(Some(Dialog { session, url, says }));
        }
    }

    fn dialog_closed(&self, event: cdp::Event) {
        let Some(session) = event.session else { return };
        if let Some(browser) = self.showing(|page| page.session == session) {
            browser.forget_dialog(&session);
        }
    }

    async fn adopt(self: Arc<Self>, host: Arc<Host>, target: String, opener: Option<String>) {
        let browser = match &opener {
            Some(opener) => self.showing(|page| page.target == *opener),
            None => match window_of(&host, &target).await {
                Ok(window) => self.showing(|page| page.window == window),
                Err(_) => None,
            },
        };
        let Some(browser) = browser else { return };
        browser.joining.send_modify(|count| *count += 1);
        let joined = async {
            let page = Page::attach(host, target).await?;
            page.place(browser.slot).await?;
            let [url, title] = page.identity().await?;
            let tab = Tab { page, url, title };
            browser.add(tab.clone());
            if !self.holds(&browser) {
                return tab.page.close().await;
            }
            self.publish(&browser);
            Ok::<_, Error>(())
        };
        if let Err(error) = joined.await {
            tracing::debug!(%error, agent = browser.agent, "a new tab went away");
        }
        browser.joining.send_modify(|count| *count -= 1);
    }

    async fn left(self: Arc<Self>, browser: Arc<Browser>, target: String) {
        if browser.remove(&target) == 0 {
            return self.end(&browser).await;
        }
        self.publish(&browser);
        let shown = async { browser.page()?.show().await };
        if let Err(error) = shown.await {
            tracing::debug!(%error, agent = browser.agent, "a tab closed with its browser");
        }
    }
}

fn is_visible_in(folder: &Path, file: &Path) -> bool {
    file.strip_prefix(folder).is_ok_and(|inside| {
        let mut names = inside.iter().map(|name| name.as_encoded_bytes());
        names.all(|name| !name.starts_with(b"."))
    })
}

fn under_home(path: &str) -> PathBuf {
    match (path.strip_prefix("~/"), std::env::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => path.into(),
    }
}

async fn target_info(host: &Host, target: &str) -> Option<Value> {
    let target = json!({ "targetId": target });
    let answer = host.cdp.call(None, "Target.getTargetInfo", target).await;
    Some(answer.ok()?["targetInfo"].take())
}

async fn is_tab(host: &Host, frame: &str) -> bool {
    let info = target_info(host, frame).await;
    info.is_some_and(|info| info["type"] == "page")
}

fn says(dialog: &Value) -> String {
    format!(
        "{} {:?}",
        dialog["type"].as_str().unwrap_or("dialog"),
        dialog["message"].as_str().unwrap_or_default()
    )
}
