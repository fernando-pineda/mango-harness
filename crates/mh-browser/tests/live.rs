mod support;

use std::path::Path;

use axum::Router;
use axum::http::header::SET_COOKIE;
use axum::response::{AppendHeaders, Html};
use axum::routing::get;
use mh_core::{Domain, Hub};
use mh_h264::{Button, Input};
use mh_protocol::browser::{Command, Controller, Event, Navigation};
use serde_json::{Value, json};

use support::{Daemon, frame_where, press, reference, serve};

const HOME: &str = r#"<!doctype html><title>Home</title>
<style>
  body { margin: 0; font: 20px sans-serif }
  #left, #right { position: absolute; top: 0; width: 50%; height: 400px }
  #left { left: 0; background: rgb(255, 0, 0) }
  #right { right: 0; background: rgb(0, 0, 255) }
  main { position: absolute; top: 420px; left: 20px }
</style>
<div id="left"></div><div id="right"></div>
<main>
  <label>Email <input id="email" type="email"></label>
  <select id="plan" aria-label="Plan"><option>Free</option><option>Pro</option></select>
  <button id="save">Save</button>
  <a href="/second" target="_blank">Second page</a>
  <p id="log">clicks 0</p><p id="held"></p><p id="typed"></p><p id="saved"></p>
</main>
<script>
  localStorage.setItem('login', 'nico');
  const $ = id => document.getElementById(id);
  let clicks = 0;
  $('left').onclick = () => { $('log').textContent = 'clicks ' + ++clicks };
  $('save').onclick = () => { $('saved').textContent = 'saved ' + $('email').value + ' ' + $('plan').value };
  const held = new Set();
  const show = () => { $('held').textContent = 'held ' + [...held].sort().join(' ') + ';' };
  onkeydown = e => { held.add(e.key); show(); $('typed').textContent = 'typed ' + (e.ctrlKey ? 'Control+' : '') + e.key };
  onkeyup = e => { held.delete(e.key); show() };
  $('right').onmousedown = () => { held.add('mouse'); show() };
  onmouseup = () => { held.delete('mouse'); show() };
</script>"#;

const SECOND: &str = r#"<!doctype html><title>Second</title>
<p id="who"></p>
<script>
  document.getElementById('who').textContent = document.cookie + ' ' + localStorage.getItem('login');
</script>"#;

const ALERT: &str = r#"<!doctype html><title>Alert</title>
<p id="typed">nothing typed</p>
<script>
  onkeydown = e => { document.getElementById('typed').textContent = 'typed ' + e.key };
  alert('hi');
</script>"#;

async fn site() -> String {
    let cookies = [
        (SET_COOKIE, "kept=yes; Max-Age=86400"),
        (SET_COOKIE, "session=open"),
    ];
    let home = get(async move || (AppendHeaders(cookies), Html(HOME)));
    let site = Router::new()
        .route("/", home)
        .route("/second", get(async || Html(SECOND)))
        .route("/alert", get(async || Html(ALERT)));
    format!("http://{}", serve(site).await)
}

fn near(actual: [u8; 3], expected: [u8; 3]) -> bool {
    actual.iter().zip(expected).all(|(a, e)| a.abs_diff(e) <= 8)
}

fn processes_of(dir: &Path) -> Vec<(String, String)> {
    let dir = dir.to_str().unwrap();
    let read = |path| Some(String::from_utf8_lossy(&std::fs::read(path).ok()?).into_owned());
    let processes = std::fs::read_dir("/proc").unwrap();
    processes
        .filter_map(|entry| {
            let process = entry.ok()?;
            let command = read(process.path().join("cmdline"))?;
            let environment = read(process.path().join("environ"))?;
            let ours = command.contains(dir) || environment.contains(dir);
            ours.then(|| (process.file_name().into_string().unwrap(), command))
        })
        .collect()
}

fn kill_voxl(dir: &Path, slot: usize) {
    let region = format!("--region={},", slot * 1_600);
    let voxl = processes_of(dir)
        .into_iter()
        .find(|(_, command)| command.contains(&region) && !command.starts_with("sh"))
        .unwrap();
    let kill = format!("kill -s KILL {}", voxl.0);
    let killed = std::process::Command::new("sh")
        .args(["-c", &kill])
        .status();
    assert!(killed.unwrap().success());
}

fn orphaned_framebuffers() -> usize {
    let screen = 25_600 * 1_008 * 4;
    let segments = std::fs::read_to_string("/proc/sysvipc/shm").unwrap();
    let orphaned = |line: &&str| {
        let fields: Vec<usize> = line.split_whitespace().flat_map(str::parse).collect();
        (screen..screen + 4_096).contains(&fields[3]) && fields[6] == 0
    };
    segments.lines().skip(1).filter(orphaned).count()
}

fn keep_evidence(name: &str, bytes: &[u8]) {
    if let Some(dir) = std::env::var_os("MANGO_HARNESS_EVIDENCE") {
        std::fs::write(Path::new(&dir).join(name), bytes).unwrap();
    }
}

fn png(width: u32, height: u32, rgb: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(rgb)
        .unwrap();
    out
}

async fn closed(daemon: &Daemon, agent: &str, close: impl Future<Output = ()>) {
    let mut events = daemon.hub.subscribe();
    let closed = |event: &mh_protocol::Event| matches!(event, mh_protocol::Event::Browser(Event::SessionClosed { agent: a }) if a == agent);
    close.await;
    while !closed(&events.recv().await.unwrap().1) {}
}

async fn close(daemon: &Daemon, agent: &str) {
    let command = Command::Close {
        agent: agent.into(),
    };
    closed(daemon, agent, daemon.command(command)).await;
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs Xvfb, Chromium and voxl; see docs/browser.md"]
async fn an_agent_browses_and_the_owner_steps_in() {
    let orphans = orphaned_framebuffers();
    let data_dir = std::env::temp_dir().join(format!("mh-live-{}", std::process::id()));
    let daemon = Daemon::start(data_dir, site().await).await;
    let greeting = daemon.rpc("nico", "initialize", json!({})).await;
    assert_eq!(greeting["serverInfo"]["name"], "browser");
    assert!(daemon.session("nico").is_none());

    let opened = daemon
        .tool("nico", "browser_navigate", json!({ "url": daemon.site }))
        .await
        .unwrap();
    assert!(opened.starts_with("Page: Home"), "{opened}");
    let session = daemon.session("nico").unwrap();
    assert_eq!((session.width, session.height), (1440, 848));
    assert_eq!(session.controller, Controller::Agent);

    let shot = daemon.get("nico", "screenshot").await;
    let shot = shot.bytes().await.unwrap();
    keep_evidence("screenshot.png", &shot);
    let mut reader = png::Decoder::new(std::io::Cursor::new(&shot[..]))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!((info.width, info.height), (1440, 848));
    let pixel = |x: usize, y: usize| &pixels[(y * 1440 + x) * 3..][..3];
    assert_eq!(pixel(100, 100), [255, 0, 0]);
    assert_eq!(pixel(1300, 100), [0, 0, 255]);

    let (stream, mut frames) = daemon.watch("nico");
    let frame = frame_where(&mut frames, |f| near(f.rgb(100, 100), [255, 0, 0])).await;
    assert_eq!((frame.width, frame.height), (1440, 848));
    assert!(near(frame.rgb(1300, 100), [0, 0, 255]));
    keep_evidence("stream-frame.png", &png(1440, 848, &frame.to_rgb()));

    loop {
        let changes = daemon.changes_once_still("nico", 1_000).await;
        let mut late = daemon.view("nico").await;
        late.picture(true).await;
        late.picture(false).await;
        if daemon.changes_once_still("nico", 0).await == changes {
            break;
        }
    }

    daemon.input_from_a_viewer("nico", "b,1,1", "b,1,0").await;
    let refused = daemon
        .service
        .handle(Command::Navigate {
            agent: "nico".into(),
            action: Navigation::Reload,
        })
        .await;
    assert!(refused.is_err());

    daemon
        .command(Command::TakeControl {
            agent: "nico".into(),
        })
        .await;
    assert_eq!(
        daemon.session("nico").unwrap().controller,
        Controller::Owner
    );
    let [h, ene, e] = ['h', 'ñ', 'e'].map(mh_h264::keysym::from_char);
    press(&stream, h, true);
    daemon.sees("nico", "held h;").await;
    let alert = json!({ "url": format!("{}/alert", daemon.site) });
    let blocked = daemon.tool("lia", "browser_navigate", alert).await;
    assert_eq!(blocked.unwrap_err(), "a page dialog is open: alert \"hi\"");
    let accept = json!({ "accept": true });
    let answered = daemon.tool("lia", "browser_dialog", accept.clone()).await;
    answered.unwrap();
    press(&stream, h, false);
    daemon.sees("nico", "held ;").await;
    for down in [true, false] {
        press(&stream, ene, down);
    }
    daemon.sees("nico", "typed ñ").await;
    let other = daemon.tool("lia", "browser_snapshot", json!({})).await;
    assert!(other.unwrap().contains("nothing typed"));

    daemon
        .command(Command::TakeControl {
            agent: "lia".into(),
        })
        .await;
    let (second, mut pictures) = daemon.watch("lia");
    frame_where(&mut pictures, |_| true).await;
    press(&second, mh_h264::keysym::CONTROL, true);
    daemon.sees("lia", "typed Control").await;
    close(&daemon, "lia").await;
    for down in [true, false] {
        press(&stream, e, down);
    }
    daemon.sees("nico", "typed e").await;

    let reopened = daemon.tool("lia", "browser_dialog", accept).await;
    assert!(reopened.unwrap().starts_with("Page: Alert"));
    closed(&daemon, "lia", async { kill_voxl(&daemon.data_dir, 1) }).await;

    stream.send(Input::Move { x: 100, y: 100 });
    for down in [true, false] {
        let button = Button::Left;
        stream.send(Input::Button { button, down });
    }
    daemon.sees("nico", "clicks 1").await;
    for (tool, arguments) in [
        ("browser_navigate", json!({ "url": "about:blank" })),
        ("browser_click", json!({ "x": 100, "y": 100 })),
        ("browser_type", json!({ "text": "agent" })),
        (
            "browser_evaluate",
            json!({ "expression": "onkeydown({ key: 'agent' })" }),
        ),
    ] {
        let refused = daemon.tool("nico", tool, arguments).await;
        assert!(
            refused.unwrap_err().contains("agent input is refused"),
            "{tool}"
        );
    }

    stream.send(Input::Move { x: 1300, y: 100 });
    stream.send(Input::Button {
        button: Button::Left,
        down: true,
    });
    press(&stream, mh_h264::keysym::from_char('q'), true);
    daemon.sees("nico", "held mouse q;").await;
    daemon
        .command(Command::ReleaseControl {
            agent: "nico".into(),
        })
        .await;
    daemon.sees("nico", "held ;").await;

    let outline = daemon
        .tool("nico", "browser_snapshot", json!({}))
        .await
        .unwrap();
    keep_evidence("snapshot.txt", outline.as_bytes());
    assert!(outline.contains("\"clicks 1\""), "{outline}");
    for (tool, arguments) in [
        (
            "browser_type",
            json!({ "ref": reference(&outline, "textbox"), "text": "nico@kinal.mx" }),
        ),
        (
            "browser_select",
            json!({ "ref": reference(&outline, "\"Plan\""), "values": ["Pro"] }),
        ),
        (
            "browser_click",
            json!({ "ref": reference(&outline, "button \"Save\"") }),
        ),
    ] {
        daemon.tool("nico", tool, arguments).await.unwrap();
    }
    daemon.sees("nico", "saved nico@kinal.mx Pro").await;

    let settled = daemon.get("nico", "wait?idle=300").await;
    let settled: Value = serde_json::from_slice(&settled.bytes().await.unwrap()).unwrap();
    assert_eq!(settled["timed_out"], false);

    let link = json!({ "ref": reference(&outline, "link \"Second page\"") });
    let followed = daemon.tool("nico", "browser_click", link).await.unwrap();
    assert!(followed.starts_with("Page: Second"), "{followed}");
    let tabs = daemon
        .tool("nico", "browser_tabs", json!({ "action": "list" }))
        .await
        .unwrap();
    assert_eq!(tabs.lines().count(), 2, "{tabs}");

    let second = json!({ "url": format!("{}/second", daemon.site) });
    daemon
        .tool("paco", "browser_navigate", second.clone())
        .await
        .unwrap();
    daemon.sees("paco", "kept=yes; session=open nico").await;

    let recording = daemon.get("nico", "record?seconds=2");
    let motion = async {
        for y in [300, -300, 300] {
            let home = json!({ "url": format!("{}/?{y}", daemon.site) });
            daemon.tool("nico", "browser_navigate", home).await.unwrap();
        }
    };
    let (recording, ()) = tokio::join!(recording, motion);
    assert_eq!(recording.headers()["content-type"], "video/mp4");
    let mp4 = recording.bytes().await.unwrap();
    assert_eq!(&mp4[4..8], b"ftyp");
    keep_evidence("record.mp4", &mp4);

    for agent in ["nico", "paco"] {
        close(&daemon, agent).await;
    }
    assert_eq!(daemon.get("nico", "screenshot").await.status(), 404);

    daemon
        .tool("paco", "browser_navigate", second)
        .await
        .unwrap();
    daemon.sees("paco", "kept=yes; session=open nico").await;
    daemon.service.stop().await;
    assert!(daemon.session("paco").is_none());
    let left = processes_of(&daemon.data_dir);
    assert!(left.is_empty(), "{left:?}");
    assert_eq!(orphaned_framebuffers(), orphans);
    std::fs::remove_dir_all(&daemon.data_dir).unwrap();
}
