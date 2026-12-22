use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use mh_protocol::browser::{Controller, Navigation};
use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::fs::File;
use tokio::io::AsyncWriteExt;
use tokio::time::Instant;

use crate::browser::Browser;
use crate::browsers::Browsers;
use crate::error::{Error, Result};
use crate::keys::Key;
use crate::layout::{HEIGHT, WIDTH};
use crate::page::{Page, Point, RETRY, with_scheme};
use crate::voxl::LONGEST_RECORDING;

const LONGEST_WAIT: u64 = 50_000;
const LONGEST_LOOK: Duration = Duration::from_secs(1);

const HAS_TEXT: &str = "new Promise(done => {
    const found = () => !!document.body?.innerText.includes(TEXT);
    if (found()) return done(true);
    const watch = new MutationObserver(() => found() && finish(true));
    const timer = setTimeout(() => finish(found()), LIMIT);
    const finish = seen => { watch.disconnect(); clearTimeout(timer); done(seen); };
    watch.observe(document, { subtree: true, childList: true, characterData: true, attributes: true });
})";

#[derive(Debug, PartialEq)]
pub enum Content {
    Text(String),
    Png(Vec<u8>),
}

#[derive(Debug, Default, Deserialize)]
pub struct Place {
    r#ref: Option<i64>,
    x: Option<f64>,
    y: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseButton {
    #[default]
    Left,
    Right,
    Middle,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TabAction {
    List,
    New,
    Select,
    Close,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordAction {
    Start,
    Stop,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "name", content = "arguments")]
pub enum Call {
    #[serde(rename = "browser_navigate")]
    Navigate { url: String },
    #[serde(rename = "browser_history")]
    History { to: Navigation },
    #[serde(rename = "browser_snapshot")]
    Snapshot {},
    #[serde(rename = "browser_click")]
    Click {
        #[serde(flatten)]
        at: Place,
        #[serde(default)]
        button: MouseButton,
        #[serde(default)]
        double: bool,
    },
    #[serde(rename = "browser_hover")]
    Hover {
        #[serde(flatten)]
        at: Place,
    },
    #[serde(rename = "browser_type")]
    Type {
        r#ref: Option<i64>,
        text: String,
        #[serde(default)]
        append: bool,
        #[serde(default)]
        submit: bool,
    },
    #[serde(rename = "browser_press")]
    Press { key: String },
    #[serde(rename = "browser_select")]
    Select { r#ref: i64, values: Vec<String> },
    #[serde(rename = "browser_upload")]
    Upload { r#ref: i64, files: Vec<String> },
    #[serde(rename = "browser_scroll")]
    Scroll {
        #[serde(flatten)]
        at: Place,
        #[serde(default)]
        dx: f64,
        #[serde(default)]
        dy: f64,
    },
    #[serde(rename = "browser_evaluate")]
    Evaluate { expression: String },
    #[serde(rename = "browser_dialog")]
    Dialog { accept: bool, text: Option<String> },
    #[serde(rename = "browser_tabs")]
    Tabs {
        action: TabAction,
        tab: Option<String>,
        url: Option<String>,
    },
    #[serde(rename = "browser_wait")]
    Wait {
        idle_ms: Option<u64>,
        text: Option<String>,
        #[serde(default)]
        control: bool,
        timeout_ms: Option<u64>,
    },
    #[serde(rename = "browser_screenshot")]
    Screenshot { path: Option<PathBuf> },
    #[serde(rename = "browser_record")]
    Record {
        action: RecordAction,
        path: Option<PathBuf>,
    },
    #[serde(rename = "browser_close")]
    Close {},
}

impl Call {
    fn admit(&self, controller: Controller) -> Result<()> {
        let reads = matches!(
            self,
            Self::Snapshot {}
                | Self::Wait { .. }
                | Self::Screenshot { .. }
                | Self::Record { .. }
                | Self::Tabs {
                    action: TabAction::List,
                    ..
                }
        );
        if reads || controller == Controller::Agent {
            Ok(())
        } else {
            Err(Error::OwnerInControl)
        }
    }
}

pub async fn run(browsers: &Arc<Browsers>, agent: &str, call: Call) -> Result<Vec<Content>> {
    let browser = match (&call, browsers.get(agent)) {
        (_, Ok(browser)) => browser,
        (Call::Close {}, Err(_)) => return text("No browser was open."),
        (_, Err(_)) => browsers.open(agent).await?,
    };
    call.admit(*browser.control.borrow())?;
    browser.touch();
    match call {
        Call::Close {} => {}
        Call::Navigate { .. } => browser.start_over().await,
        _ => browser.resume().await,
    }
    match call {
        Call::Close {} => {
            browsers.close(agent)?.await.map_err(|_| Error::Gone)?;
            return text("Browser closed.");
        }
        Call::Dialog { accept, text } => browser.answer_dialog(accept, text.as_deref()).await?,
        Call::Snapshot {} => {
            let page = browser.page()?;
            let outline = browser.act(page.outline()).await?;
            return text(format!("{}\n{outline}", whereabouts(&page).await?));
        }
        Call::Evaluate { expression } => {
            let page = browser.page()?;
            let value = browser.drive(page.run(&expression)).await?;
            return text(value.to_string());
        }
        Call::Wait {
            idle_ms,
            text: wanted,
            control,
            timeout_ms,
        } => {
            let limit = timeout_ms.unwrap_or(10_000).min(LONGEST_WAIT);
            return text(wait(&browser, idle_ms, wanted, control, limit).await?);
        }
        Call::Screenshot { path } => return screenshot(&browser, path).await,
        Call::Record { action, path } => return text(record(&browser, action, path).await?),
        Call::Tabs { action, tab, url } => {
            if matches!(action, TabAction::List) {
                return text(tab_list(&browser)?);
            }
            browser.drive(tabs(&browser, action, tab, url)).await?;
        }
        input => browser.drive(drive(browsers, &browser, input)).await?,
    }
    browser.act(browser.settle()).await?;
    text(whereabouts(&browser.page()?).await?)
}

async fn drive(browsers: &Browsers, browser: &Browser, call: Call) -> Result<()> {
    let page = browser.page()?;
    match call {
        Call::Navigate { url } => {
            page.navigate(&url).await?;
            return page.place(browser.slot).await;
        }
        Call::History { to } => {
            page.go(to).await?;
            return page.place(browser.slot).await;
        }
        _ => page.place(browser.slot).await?,
    }
    match call {
        Call::Click { at, button, double } => {
            let button = match button {
                MouseButton::Left => "left",
                MouseButton::Right => "right",
                MouseButton::Middle => "middle",
            };
            let point = locate(&page, at).await?;
            page.click(point, button, 1 + u8::from(double)).await
        }
        Call::Hover { at } => page.hover(locate(&page, at).await?).await,
        Call::Type {
            r#ref,
            text,
            append,
            submit,
        } => {
            if let Some(node) = r#ref {
                page.focus(node).await?;
            }
            if !append {
                page.select_all().await?;
            }
            page.insert(&text).await?;
            if submit {
                page.press(&Key::parse("Enter")?, &[]).await?;
            }
            Ok(())
        }
        Call::Press { key } => page.press(&Key::parse(&key)?, &[]).await,
        Call::Select { r#ref, values } => page.choose(r#ref, &values).await,
        Call::Upload { r#ref, files } => {
            let files = browsers.uploadable(&files).await?;
            page.upload(r#ref, &files).await
        }
        Call::Scroll { at, dx, dy } => {
            let middle = Point {
                x: f64::from(WIDTH) / 2.0,
                y: f64::from(HEIGHT) / 2.0,
            };
            let from = match at {
                Place {
                    r#ref: None,
                    x: None,
                    y: None,
                } => middle,
                at => locate(&page, at).await?,
            };
            page.scroll(from, dx, dy).await
        }
        Call::Navigate { .. }
        | Call::History { .. }
        | Call::Close {}
        | Call::Dialog { .. }
        | Call::Snapshot {}
        | Call::Evaluate { .. }
        | Call::Wait { .. }
        | Call::Screenshot { .. }
        | Call::Record { .. }
        | Call::Tabs { .. } => unreachable!("answered before driving the page"),
    }
}

async fn locate(page: &Page, at: Place) -> Result<Point> {
    match at {
        Place {
            r#ref: Some(node), ..
        } => page.center(node).await,
        Place {
            x: Some(x),
            y: Some(y),
            ..
        } => Ok(Point { x, y }),
        _ => Err(Error::Page("give a ref, or both x and y".into())),
    }
}

async fn whereabouts(page: &Page) -> Result<String> {
    let [url, title] = page.identity().await?;
    Ok(format!("Page: {title} ({url})"))
}

async fn tabs(
    browser: &Browser,
    action: TabAction,
    tab: Option<String>,
    url: Option<String>,
) -> Result<()> {
    let named = || tab.ok_or_else(|| Error::Page("name the tab".into()));
    match action {
        TabAction::List => {}
        TabAction::New => {
            let url = json!(with_scheme(url.as_deref().unwrap_or("about:blank"))?);
            let open = format!("void window.open({url}, '_blank')");
            browser.page()?.evaluate(&open).await?;
        }
        TabAction::Select => browser.switch(&named()?).await?,
        TabAction::Close => {
            let wanted = named()?;
            let tab = browser.tabs().into_iter().find(|t| t.page.target == wanted);
            tab.ok_or_else(|| Error::Page("there is no such tab".into()))?
                .page
                .close()
                .await?;
        }
    }
    Ok(())
}

fn tab_list(browser: &Browser) -> Result<String> {
    let current = browser.page()?.target;
    let lines = browser.tabs().into_iter().map(|t| {
        let mark = if t.page.target == current { "*" } else { "-" };
        format!("{mark} {} {:?} ({})", t.page.target, t.title, t.url)
    });
    Ok(lines.collect::<Vec<_>>().join("\n"))
}

async fn wait(
    browser: &Browser,
    idle_ms: Option<u64>,
    wanted: Option<String>,
    control: bool,
    limit: u64,
) -> Result<String> {
    if control {
        let mut controller = browser.control.subscribe();
        let returned = controller.wait_for(|c| *c == Controller::Agent);
        let returned = tokio::time::timeout(Duration::from_millis(limit), returned).await;
        return Ok(match returned {
            Ok(_) => "You have control.".into(),
            Err(_) => "The owner still has control.".into(),
        });
    }
    if let Some(wanted) = wanted {
        return Ok(if appears(browser, &wanted, limit).await? {
            format!("{wanted:?} is on the page.")
        } else {
            format!("{wanted:?} did not appear.")
        });
    }
    let idle = idle_ms.unwrap_or(300);
    let path = format!("/wait?idle={idle}&timeout={limit}");
    let answer = browser.voxl.request(Method::GET, &path).send().await?;
    let answer: Value = serde_json::from_slice(&answer.error_for_status()?.bytes().await?)
        .map_err(|error| Error::Page(error.to_string()))?;
    Ok(if answer["timed_out"] == true {
        format!("The page was still changing after {limit} ms.")
    } else {
        format!("The page has been still for {idle} ms.")
    })
}

async fn appears(browser: &Browser, wanted: &str, limit: u64) -> Result<bool> {
    let deadline = Instant::now() + Duration::from_millis(limit);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let look = left.min(LONGEST_LOOK);
        let script = HAS_TEXT
            .replacen("LIMIT", &look.as_millis().to_string(), 1)
            .replacen("TEXT", &json!(wanted).to_string(), 1);
        let page = browser.page()?;
        let seen = browser.act(page.evaluate(&script));
        match tokio::time::timeout(look + LONGEST_LOOK, seen).await {
            Ok(Ok(Value::Bool(true))) => return Ok(true),
            Ok(Ok(_)) | Err(_) => {}
            Ok(Err(Error::Protocol { .. })) => tokio::time::sleep(RETRY).await,
            Ok(Err(error)) => return Err(error),
        }
        if left.is_zero() {
            return Ok(false);
        }
    }
}

fn absolute(path: PathBuf) -> Result<PathBuf> {
    if path.is_absolute() {
        Ok(path)
    } else {
        Err(Error::Page("the path must be absolute".into()))
    }
}

async fn screenshot(browser: &Browser, path: Option<PathBuf>) -> Result<Vec<Content>> {
    let path = path.map(absolute).transpose()?;
    let answer = browser
        .voxl
        .request(Method::GET, "/screenshot")
        .send()
        .await?;
    let png = answer.error_for_status()?.bytes().await?.to_vec();
    let mut content = Vec::new();
    if let Some(path) = path {
        tokio::fs::write(&path, &png).await?;
        content.push(Content::Text(format!("Saved {}", path.display())));
    }
    content.push(Content::Png(png));
    Ok(content)
}

async fn record(browser: &Browser, action: RecordAction, path: Option<PathBuf>) -> Result<String> {
    let mut recording = browser.recording.lock().await;
    match action {
        RecordAction::Start => {
            if recording.is_some() {
                return Err(Error::Page("a recording is already running".into()));
            }
            let answer = browser
                .voxl
                .request(Method::POST, "/record/start")
                .send()
                .await?;
            let started: Value = serde_json::from_slice(&answer.error_for_status()?.bytes().await?)
                .map_err(|error| Error::Page(error.to_string()))?;
            *recording = started["id"].as_u64();
            browser.keep(LONGEST_RECORDING);
            Ok("Recording.".into())
        }
        RecordAction::Stop => {
            let path = path.ok_or_else(|| Error::Page("give a path for the MP4".into()))?;
            let path = absolute(path)?;
            let id = recording.ok_or_else(|| Error::Page("nothing is being recorded".into()))?;
            let mut file = File::options()
                .write(true)
                .create(true)
                .truncate(false)
                .open(&path)
                .await?;
            *recording = None;
            let answer = browser
                .voxl
                .request(Method::POST, &format!("/record/stop?id={id}"))
                .send()
                .await?;
            let mp4 = answer.error_for_status()?.bytes().await?;
            file.set_len(0).await?;
            file.write_all(&mp4).await?;
            file.flush().await?;
            Ok(format!("Saved {} ({} bytes)", path.display(), mp4.len()))
        }
    }
}

fn text(text: impl Into<String>) -> Result<Vec<Content>> {
    Ok(vec![Content::Text(text.into())])
}

pub fn list() -> Value {
    let node =
        json!({ "type": "integer", "description": "Number in brackets from browser_snapshot" });
    let x = json!({ "type": "number", "description": "Pixels from the left of the page view" });
    let y = json!({ "type": "number", "description": "Pixels from the top of the page view" });
    let string = |about: &str| json!({ "type": "string", "description": about });
    let flag = |about: &str| json!({ "type": "boolean", "description": about });
    let choice = |options: &[&str]| json!({ "type": "string", "enum": options });
    let tool = |name: &str, about: &str, properties: Value, required: &[&str]| {
        json!({
            "name": name,
            "description": about,
            "inputSchema": { "type": "object", "properties": properties, "required": required },
        })
    };
    json!([
        tool(
            "browser_navigate",
            "Opens an address and returns when it has loaded.",
            json!({ "url": string("Address to open") }),
            &["url"],
        ),
        tool(
            "browser_history",
            "Goes back or forward in the tab's history, or reloads the page.",
            json!({ "to": choice(&["back", "forward", "reload"]) }),
            &["to"],
        ),
        tool(
            "browser_snapshot",
            "Returns the page as an outline of roles, names and values. The number in brackets after an element is its ref. Refs belong to the page as it was when the outline was made.",
            json!({}),
            &[],
        ),
        tool(
            "browser_click",
            "Clicks an element by ref, or a point of the 1440x848 page view.",
            json!({
                "ref": node, "x": x, "y": y, "button": choice(&["left", "right", "middle"]),
                "double": flag("Double click"),
            }),
            &[],
        ),
        tool(
            "browser_hover",
            "Moves the pointer over an element or a point.",
            json!({ "ref": node, "x": x, "y": y }),
            &[],
        ),
        tool(
            "browser_type",
            "Types into a field and replaces what it holds. Without a ref it types into the focused field.",
            json!({
                "ref": node, "text": string("Text to type"),
                "append": flag("Keep the current text and add to it"),
                "submit": flag("Press Enter afterwards"),
            }),
            &["text"],
        ),
        tool(
            "browser_press",
            "Presses a key or a chord, such as Enter, ArrowDown or Control+a.",
            json!({ "key": string("Key name or chord") }),
            &["key"],
        ),
        tool(
            "browser_select",
            "Chooses options of a select element by value or label.",
            json!({ "ref": node, "values": { "type": "array", "items": { "type": "string" } } }),
            &["ref", "values"],
        ),
        tool(
            "browser_upload",
            "Sets the files of a file input.",
            json!({ "ref": node, "files": {
                "type": "array", "items": { "type": "string" },
                "description": "Absolute paths of visible files in a project or in the temporary folder",
            }}),
            &["ref", "files"],
        ),
        tool(
            "browser_scroll",
            "Scrolls the page, or the area under an element or point.",
            json!({
                "ref": node, "x": x, "y": y,
                "dx": { "type": "number", "description": "Pixels to the right" },
                "dy": { "type": "number", "description": "Pixels down" },
            }),
            &[],
        ),
        tool(
            "browser_evaluate",
            "Runs a JavaScript expression in the page and returns its JSON value.",
            json!({ "expression": string("Expression; promises are awaited") }),
            &["expression"],
        ),
        tool(
            "browser_dialog",
            "Answers an open alert, confirm or prompt.",
            json!({ "accept": flag("Accept or dismiss"), "text": string("Answer for a prompt") }),
            &["accept"],
        ),
        tool(
            "browser_tabs",
            "Lists, opens, selects or closes tabs. A tab that a page opens becomes the selected one.",
            json!({
                "action": choice(&["list", "new", "select", "close"]),
                "tab": string("Tab id from the list"), "url": string("Address for a new tab"),
            }),
            &["action"],
        ),
        tool(
            "browser_wait",
            "Returns when the page is still, a text appears, or the owner returns control. Gives up after timeout_ms: 10000 by default, 50000 at most.",
            json!({
                "idle_ms": { "type": "integer", "description": "How long the page must be still (300 by default)" },
                "text": string("Text to wait for"),
                "control": flag("Return when the owner returns control"),
                "timeout_ms": { "type": "integer" },
            }),
            &[],
        ),
        tool(
            "browser_screenshot",
            "Returns the page view as an image, and saves it as a PNG when given a path.",
            json!({ "path": string("Absolute path for the PNG") }),
            &[],
        ),
        tool(
            "browser_record",
            "Records the page view, for 10 minutes at most. Stop saves the recording as an MP4 at the given path. A recording that reached 10 minutes is kept for one more minute.",
            json!({
                "action": choice(&["start", "stop"]), "path": string("Absolute path for the MP4"),
            }),
            &["action"],
        ),
        tool(
            "browser_close",
            "Closes this browser. The shared profile keeps its cookies and storage.",
            json!({}),
            &[],
        ),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(name: &str, arguments: Value) -> serde_json::Result<Call> {
        serde_json::from_value(json!({ "name": name, "arguments": arguments }))
    }

    #[test]
    fn every_listed_tool_is_known() {
        for tool in list().as_array().unwrap() {
            let name = tool["name"].as_str().unwrap();
            if let Err(error) = call(name, json!({})) {
                assert!(!error.to_string().contains("unknown variant"), "{name}");
            }
        }
    }

    #[test]
    fn required_arguments_are_required() {
        for tool in list().as_array().unwrap() {
            let name = tool["name"].as_str().unwrap();
            let required = !tool["inputSchema"]["required"]
                .as_array()
                .unwrap()
                .is_empty();
            assert_eq!(call(name, json!({})).is_err(), required, "{name}");
        }
    }

    fn example(name: &str) -> Value {
        match name {
            "browser_navigate" => json!({ "url": "kinal.mx" }),
            "browser_history" => json!({ "to": "back" }),
            "browser_click" | "browser_hover" => json!({ "ref": 4 }),
            "browser_type" => json!({ "text": "hola" }),
            "browser_press" => json!({ "key": "Enter" }),
            "browser_select" => json!({ "ref": 4, "values": ["Pro"] }),
            "browser_upload" => json!({ "ref": 4, "files": ["/a.png"] }),
            "browser_scroll" => json!({ "dy": 200 }),
            "browser_evaluate" => json!({ "expression": "1" }),
            "browser_dialog" => json!({ "accept": true }),
            "browser_tabs" => json!({ "action": "close", "tab": "T" }),
            "browser_record" => json!({ "action": "start" }),
            _ => json!({}),
        }
    }

    #[test]
    fn the_agent_can_only_read_while_the_owner_has_control() {
        let mut allowed = Vec::new();
        let tools = list();
        for tool in tools.as_array().unwrap() {
            let name = tool["name"].as_str().unwrap();
            let call = call(name, example(name)).unwrap();
            assert!(call.admit(Controller::Agent).is_ok(), "{name}");
            match call.admit(Controller::Owner) {
                Ok(()) => allowed.push(name),
                Err(error) => assert!(matches!(error, Error::OwnerInControl), "{name}"),
            }
        }
        assert_eq!(
            allowed,
            [
                "browser_snapshot",
                "browser_wait",
                "browser_screenshot",
                "browser_record"
            ]
        );
        let tabs = call("browser_tabs", json!({ "action": "list" })).unwrap();
        assert!(tabs.admit(Controller::Owner).is_ok());
    }
}
