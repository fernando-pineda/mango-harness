use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use mh_protocol::browser::Navigation;
use serde_json::{Value, json};
use tokio::sync::broadcast::error::RecvError;
use url::Url;

use crate::cdp::Event;
use crate::error::{Error, Result};
use crate::host::Host;
use crate::keys::Key;
use crate::layout::{HEIGHT, Slot, WIDTH};
use crate::outline::{self, Node};
use crate::slack::{REFUSE_SCRIPT, is_slack};

const LOADING: Duration = Duration::from_secs(30);
const PLACING: Duration = Duration::from_secs(10);
const SCHEMES: [&str; 5] = ["http", "https", "about", "data", "blob"];
pub const RETRY: Duration = Duration::from_millis(50);

const FRAME: &str = "new Promise(done => requestAnimationFrame(() => done([
    Math.round(outerWidth - innerWidth * devicePixelRatio),
    Math.round(outerHeight - innerHeight * devicePixelRatio),
    Math.round(innerWidth * devicePixelRatio),
    Math.round(innerHeight * devicePixelRatio),
    screenX, screenY
])))";

const SELECT: &str = "function (wanted) {
    const chosen = [...this.options].filter(o => wanted.includes(o.value) || wanted.includes(o.label));
    if (!chosen.length) return false;
    for (const option of this.options) option.selected = chosen.includes(option);
    this.dispatchEvent(new Event('input', { bubbles: true }));
    this.dispatchEvent(new Event('change', { bubbles: true }));
    return true;
}";

#[derive(Clone)]
pub struct Page {
    host: Arc<Host>,
    pub target: String,
    pub session: String,
    pub window: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Page {
    pub async fn attach(host: Arc<Host>, target: String) -> Result<Self> {
        let window = window_of(&host, &target).await?;
        let attached = host
            .cdp
            .call(
                None,
                "Target.attachToTarget",
                json!({ "targetId": target, "flatten": true }),
            )
            .await?;
        let page = Self {
            host,
            target,
            session: string(&attached["sessionId"]),
            window,
        };
        page.call("Page.enable", json!({})).await?;
        page.call(
            "Emulation.setFocusEmulationEnabled",
            json!({ "enabled": true }),
        )
        .await?;
        Ok(page)
    }

    pub async fn call(&self, method: &str, params: Value) -> Result<Value> {
        self.host
            .cdp
            .call(Some(&self.session), method, params)
            .await
    }

    async fn call_both(&self, method: &str, params: [Value; 2]) -> Result<()> {
        self.unless_slack().await?;
        self.host
            .cdp
            .call_both(Some(&self.session), method, params)
            .await
    }

    pub async fn frames(&self) -> Result<Vec<Value>> {
        let mut answer = self.call("Page.getFrameTree", json!({})).await?;
        Ok(frames_of(answer["frameTree"].take()))
    }

    pub async fn origin(&self) -> Result<String> {
        let frame = json!({ "frameId": self.target });
        match self.call("Storage.getStorageKey", frame).await {
            Ok(key) => Ok(string(&key["storageKey"])),
            Err(Error::Protocol { message, .. }) if message.contains("opaque origin") => {
                Ok(String::new())
            }
            Err(error) => Err(error),
        }
    }

    async fn unless_slack(&self) -> Result<()> {
        let embedded = json!({ "filter": [{ "type": "iframe" }] });
        let (origin, frames, embedded) = tokio::try_join!(
            self.origin(),
            self.frames(),
            self.host.cdp.call(None, "Target.getTargets", embedded),
        )?;
        let embedded = embedded["targetInfos"].as_array().into_iter().flatten();
        let mut places = frames
            .iter()
            .flat_map(|frame| [&frame["url"], &frame["securityOrigin"]])
            .chain(embedded.map(|target| &target["url"]));
        if is_slack(&origin) || places.any(|place| place.as_str().is_some_and(is_slack)) {
            return Err(Error::Slack);
        }
        Ok(())
    }

    pub async fn place(&self, slot: Slot) -> Result<()> {
        let settle = async {
            loop {
                let seen = match self.evaluate(FRAME).await {
                    Err(Error::Protocol { .. }) => {
                        self.identity().await?;
                        tokio::time::sleep(RETRY).await;
                        continue;
                    }
                    seen => seen?,
                };
                let [frame_w, frame_h, width, height, left, top] =
                    [0, 1, 2, 3, 4, 5].map(|i| seen[i].as_i64().unwrap_or_default());
                let wanted = slot.window(frame_w, frame_h);
                if (width, height) == (i64::from(WIDTH), i64::from(HEIGHT))
                    && (left, top) == (wanted.left, wanted.top)
                {
                    return Ok(());
                }
                self.host
                    .cdp
                    .call(
                        None,
                        "Browser.setWindowBounds",
                        json!({ "windowId": self.window, "bounds": {
                            "left": wanted.left,
                            "top": wanted.top,
                            "width": wanted.width,
                            "height": wanted.height,
                        }}),
                    )
                    .await?;
            }
        };
        tokio::time::timeout(PLACING, settle)
            .await
            .map_err(|_| Error::Timeout("the window placement".into()))?
    }

    pub async fn identity(&self) -> Result<[String; 2]> {
        let answer = self
            .host
            .cdp
            .call(
                None,
                "Target.getTargetInfo",
                json!({ "targetId": self.target }),
            )
            .await?;
        Ok(["url", "title"].map(|field| string(&answer["targetInfo"][field])))
    }

    pub async fn show(&self) -> Result<()> {
        self.host
            .cdp
            .call(
                None,
                "Target.activateTarget",
                json!({ "targetId": self.target }),
            )
            .await?;
        Ok(())
    }

    pub async fn close(&self) -> Result<()> {
        self.host
            .cdp
            .call(
                None,
                "Target.closeTarget",
                json!({ "targetId": self.target }),
            )
            .await?;
        Ok(())
    }

    pub async fn evaluate(&self, expression: &str) -> Result<Value> {
        let answer = self
            .call(
                "Runtime.evaluate",
                json!({
                    "expression": expression,
                    "awaitPromise": true,
                    "returnByValue": true,
                    "userGesture": true,
                }),
            )
            .await?;
        value_of(answer)
    }

    pub async fn run(&self, script: &str) -> Result<Value> {
        self.unless_slack().await?;
        self.evaluate(&format!("{REFUSE_SCRIPT}{script}")).await
    }

    pub async fn navigate(&self, url: &str) -> Result<()> {
        let url = with_scheme(url)?;
        self.loading(async {
            let answer = self.call("Page.navigate", json!({ "url": url })).await?;
            if let Some(error) = answer["errorText"].as_str() {
                return Err(Error::Page(error.to_owned()));
            }
            Ok(answer["loaderId"].is_string())
        })
        .await
    }

    pub async fn go(&self, to: Navigation) -> Result<()> {
        self.loading(self.step(to)).await
    }

    pub async fn step(&self, to: Navigation) -> Result<bool> {
        let step = match to {
            Navigation::Reload => {
                self.call("Page.reload", json!({})).await?;
                return Ok(true);
            }
            Navigation::Back => -1,
            Navigation::Forward => 1,
        };
        let history = self.call("Page.getNavigationHistory", json!({})).await?;
        let index = history["currentIndex"].as_i64().unwrap_or_default() + step;
        let entry = usize::try_from(index)
            .ok()
            .and_then(|index| history["entries"].get(index))
            .ok_or(Error::NoPageThere)?;
        self.call(
            "Page.navigateToHistoryEntry",
            json!({ "entryId": entry["id"] }),
        )
        .await?;
        Ok(false)
    }

    async fn loading(&self, start: impl Future<Output = Result<bool>>) -> Result<()> {
        let mut events = self.host.cdp.events().ok_or(Error::Gone)?;
        if !start.await? {
            return Ok(());
        }
        let loaded = async {
            loop {
                match events.recv().await {
                    Ok(event) if self.sent(&event, "Page.loadEventFired") => return Ok(()),
                    Ok(_) | Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => return Err(Error::Gone),
                }
            }
        };
        tokio::time::timeout(LOADING, loaded)
            .await
            .map_err(|_| Error::Page("the page is still loading after 30 s".into()))?
    }

    fn sent(&self, event: &Event, method: &str) -> bool {
        event.method == method && event.session.as_deref() == Some(&self.session)
    }

    pub async fn outline(&self) -> Result<String> {
        let embedded = self.frames().await?.split_off(1);
        let main = self.nodes(json!({})).await?;
        let mut frames = Vec::new();
        for frame in embedded.iter().map(|frame| &frame["id"]) {
            let owner = self
                .call("DOM.getFrameOwner", json!({ "frameId": frame }))
                .await;
            let nodes = self.nodes(json!({ "frameId": frame })).await;
            if let (Ok(owner), Ok(nodes)) = (owner, nodes)
                && let Some(owner) = owner["backendNodeId"].as_i64()
            {
                frames.push((owner, nodes));
            }
        }
        Ok(outline::render(&main, &frames.into_iter().collect()))
    }

    async fn nodes(&self, params: Value) -> Result<Vec<Node>> {
        let mut answer = self.call("Accessibility.getFullAXTree", params).await?;
        serde_json::from_value(answer["nodes"].take())
            .map_err(|error| Error::Page(format!("unreadable page outline: {error}")))
    }

    pub async fn center(&self, node: i64) -> Result<Point> {
        let target = json!({ "backendNodeId": node });
        self.call("DOM.scrollIntoViewIfNeeded", target.clone())
            .await?;
        let quads = self.call("DOM.getContentQuads", target).await?;
        let quad = quads["quads"][0]
            .as_array()
            .ok_or_else(|| Error::Page("that element is not visible".into()))?;
        let mean = |offset: usize| {
            let corners = quad.iter().skip(offset).step_by(2);
            corners.filter_map(Value::as_f64).sum::<f64>() / 4.0
        };
        Ok(Point {
            x: mean(0),
            y: mean(1),
        })
    }

    pub async fn hover(&self, at: Point) -> Result<()> {
        self.mouse(json!({ "type": "mouseMoved", "x": at.x, "y": at.y }))
            .await
    }

    pub async fn click(&self, at: Point, button: &str, count: u8) -> Result<()> {
        self.hover(at).await?;
        for click in 1..=count {
            let events = ["mousePressed", "mouseReleased"].map(|kind| {
                json!({
                    "type": kind, "x": at.x, "y": at.y, "button": button, "clickCount": click,
                })
            });
            self.call_both("Input.dispatchMouseEvent", events).await?;
        }
        Ok(())
    }

    pub async fn scroll(&self, at: Point, dx: f64, dy: f64) -> Result<()> {
        self.mouse(json!({
            "type": "mouseWheel", "x": at.x, "y": at.y, "deltaX": dx, "deltaY": dy,
        }))
        .await
    }

    async fn mouse(&self, params: Value) -> Result<()> {
        self.call("Input.dispatchMouseEvent", params).await?;
        Ok(())
    }

    pub async fn focus(&self, node: i64) -> Result<()> {
        self.unless_slack().await?;
        self.call("DOM.focus", json!({ "backendNodeId": node }))
            .await?;
        Ok(())
    }

    pub async fn insert(&self, text: &str) -> Result<()> {
        self.unless_slack().await?;
        self.call("Input.insertText", json!({ "text": text }))
            .await?;
        Ok(())
    }

    pub async fn select_all(&self) -> Result<()> {
        self.press(&Key::parse("Control+a")?, &["selectAll"]).await
    }

    pub async fn press(&self, key: &Key, commands: &[&str]) -> Result<()> {
        let events = ["keyDown", "keyUp"].map(|kind| key.event(kind, commands));
        self.call_both("Input.dispatchKeyEvent", events).await
    }

    pub async fn choose(&self, node: i64, values: &[String]) -> Result<()> {
        let object = self
            .call("DOM.resolveNode", json!({ "backendNodeId": node }))
            .await?;
        self.unless_slack().await?;
        let answer = self
            .call(
                "Runtime.callFunctionOn",
                json!({
                    "objectId": object["object"]["objectId"],
                    "functionDeclaration": SELECT,
                    "arguments": [{ "value": values }],
                    "returnByValue": true,
                    "userGesture": true,
                }),
            )
            .await?;
        if value_of(answer)? == Value::Bool(true) {
            Ok(())
        } else {
            Err(Error::Page("that list has none of those options".into()))
        }
    }

    pub async fn upload(&self, node: i64, files: &[PathBuf]) -> Result<()> {
        self.unless_slack().await?;
        self.call(
            "DOM.setFileInputFiles",
            json!({ "backendNodeId": node, "files": files }),
        )
        .await?;
        Ok(())
    }

    pub async fn answer_dialog(&self, accept: bool, text: Option<&str>) -> Result<()> {
        self.call(
            "Page.handleJavaScriptDialog",
            json!({ "accept": accept, "promptText": text.unwrap_or_default() }),
        )
        .await?;
        Ok(())
    }
}

pub async fn window_of(host: &Host, target: &str) -> Result<i64> {
    let answer = host
        .cdp
        .call(
            None,
            "Browser.getWindowForTarget",
            json!({ "targetId": target }),
        )
        .await?;
    answer["windowId"].as_i64().ok_or(Error::Gone)
}

fn frames_of(mut tree: Value) -> Vec<Value> {
    let children = tree["childFrames"].take();
    let mut frames = vec![tree["frame"].take()];
    if let Value::Array(children) = children {
        frames.extend(children.into_iter().flat_map(frames_of));
    }
    frames
}

fn value_of(mut answer: Value) -> Result<Value> {
    if let Some(details) = answer.get("exceptionDetails") {
        let thrown = details["exception"]["description"]
            .as_str()
            .or_else(|| details["text"].as_str());
        return Err(Error::Page(thrown.unwrap_or("the script failed").into()));
    }
    Ok(answer["result"]["value"].take())
}

pub fn string(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

pub fn with_scheme(url: &str) -> Result<String> {
    let complete = url.contains("://") || url.starts_with("about:") || url.starts_with("data:");
    let url = if complete {
        url.to_owned()
    } else if url.starts_with("localhost") || url.starts_with("127.") {
        format!("http://{url}")
    } else {
        format!("https://{url}")
    };
    match Url::parse(&url) {
        Ok(parsed) if SCHEMES.contains(&parsed.scheme()) => Ok(url),
        _ => Err(Error::Page("that is not the address of a page".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bare_addresses_get_a_scheme() {
        for (given, complete) in [
            ("example.com/a", "https://example.com/a"),
            ("localhost:3000", "http://localhost:3000"),
            ("http://example.com", "http://example.com"),
            ("about:blank", "about:blank"),
        ] {
            assert_eq!(with_scheme(given).unwrap(), complete);
        }
    }

    #[test]
    fn an_address_cannot_be_a_script_or_a_view_of_the_source() {
        for url in [
            "javascript:alert(1)",
            "javascript://%0aalert(1)",
            " Java\tScript://%0aalert(1)",
            "view-source:https://app.slack.com/",
            "file:///etc/hostname",
            "chrome://settings",
        ] {
            assert!(with_scheme(url).is_err(), "{url}");
        }
    }

    #[test]
    fn nested_frames_are_listed_depth_first() {
        let tree = json!({ "frame": { "id": "main" }, "childFrames": [
            { "frame": { "id": "a" }, "childFrames": [{ "frame": { "id": "b" } }] },
            { "frame": { "id": "c" } },
        ]});
        let frames = frames_of(tree);
        let ids: Vec<_> = frames.iter().map(|frame| &frame["id"]).collect();
        assert_eq!(ids, ["main", "a", "b", "c"]);
    }

    #[test]
    fn script_errors_carry_the_thrown_message() {
        let answer = json!({ "result": {}, "exceptionDetails": {
            "text": "Uncaught", "exception": { "description": "TypeError: x is null" },
        }});
        assert_eq!(
            value_of(answer).unwrap_err().to_string(),
            "TypeError: x is null"
        );
    }
}
