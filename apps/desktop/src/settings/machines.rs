use std::sync::mpsc::{self, Receiver};

use mh_protocol::UnixMs;
use mh_protocol::envelope::ClientKind;
use mh_protocol::settings::Device;
use rune::{Cx, El, Waker, col, el, icon, row};
use serde::Deserialize;

use super::mobile;
use super::parts::{head, help, item, line, list, page, secondary, section, value};
use super::texts;
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{DotTone, body_regular, icons, status_dot};

const MAX_BYTES: usize = 512 * 1024;

#[derive(Clone, Debug, Deserialize)]
pub struct DaemonHostInfo {
    pub hostname: String,
    pub os: String,
    pub arch: String,
    pub build: String,
    pub addrs: Vec<String>,
    pub public_url: Option<String>,
    pub data_dir: String,
    #[allow(dead_code)]
    pub started_at: UnixMs,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ConnectedClient {
    pub client_id: String,
    pub kind: ClientKind,
    pub device: Option<String>,
    pub active: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct MachinesInfo {
    pub daemon: DaemonHostInfo,
    pub clients: Vec<ConnectedClient>,
    #[allow(dead_code)]
    pub devices: Vec<Device>,
}

#[derive(Default)]
pub struct MachinesState {
    waker: Option<Waker>,
    loading: bool,
    error: Option<String>,
    info: Option<MachinesInfo>,
    pending: Option<Receiver<Result<MachinesInfo, String>>>,
}

impl MachinesState {
    pub fn wake_with(&mut self, waker: Waker) {
        self.waker = Some(waker);
    }

    pub fn poll(&mut self) -> bool {
        let Some(rx) = &self.pending else {
            return false;
        };
        match rx.try_recv() {
            Ok(Ok(info)) => {
                self.info = Some(info);
                self.error = None;
                self.loading = false;
                self.pending = None;
                true
            }
            Ok(Err(error)) => {
                self.error = Some(error);
                self.loading = false;
                self.pending = None;
                true
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.loading = false;
                self.pending = None;
                true
            }
            Err(mpsc::TryRecvError::Empty) => false,
        }
    }
}

pub fn refresh(s: &mut AppState) {
    if s.client.endpoint().is_none() {
        s.settings.machines.loading = false;
        s.settings.machines.error = None;
        s.settings.machines.info = Some(MachinesInfo {
            daemon: DaemonHostInfo {
                hostname: local_hostname(),
                os: std::env::consts::OS.to_owned(),
                arch: std::env::consts::ARCH.to_owned(),
                build: mh_protocol::envelope::BUILD.to_owned(),
                addrs: vec!["127.0.0.1:4870".to_owned()],
                public_url: None,
                data_dir: "~/.local/share/mango-harness".to_owned(),
                started_at: 0,
            },
            clients: vec![ConnectedClient {
                client_id: "desktop-local".to_owned(),
                kind: ClientKind::Desktop,
                device: None,
                active: true,
            }],
            devices: s.client.state().settings.devices.clone(),
        });
        return;
    }
    let fetch = s.client.fetcher("/v1/machines");
    let waker = s.settings.machines.waker.clone();
    let (tx, rx) = mpsc::channel();
    s.settings.machines.loading = true;
    s.settings.machines.error = None;
    s.settings.machines.pending = Some(rx);
    std::thread::spawn(move || {
        let result = fetch(MAX_BYTES)
            .map_err(|e| e.to_string())
            .and_then(|bytes| {
                serde_json::from_slice::<MachinesInfo>(&bytes).map_err(|e| e.to_string())
            });
        let _ = tx.send(result);
        if let Some(wake) = waker {
            wake();
        }
    });
}

fn local_hostname() -> String {
    std::env::var("HOSTNAME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "local".to_owned())
}

fn format_os(os: &str) -> &str {
    texts::format_os(os)
}

fn client_kind_label(lang: mh_i18n::Lang, kind: &ClientKind) -> &'static str {
    match kind {
        ClientKind::Desktop => texts::CLIENT_DESKTOP.get(lang),
        ClientKind::Mobile => texts::CLIENT_MOBILE.get(lang),
        ClientKind::Cli => texts::CLIENT_CLI.get(lang),
    }
}

fn client_kind_icon(kind: &ClientKind) -> &'static rune::Icon {
    match kind {
        ClientKind::Desktop => &icons::NAV_MACHINES,
        ClientKind::Mobile => &icons::SMARTPHONE,
        ClientKind::Cli => &icons::SERVER,
    }
}

fn daemon_section(s: &AppState, t: &Tokens) -> El {
    let online = s.client.online() || s.client.endpoint().is_none();
    let badge = row()
        .center_y()
        .gap(6.0)
        .child(status_dot(
            t,
            if online {
                DotTone::Green
            } else {
                DotTone::Gray
            },
        ))
        .child(value(
            t,
            if online {
                texts::DAEMON_RUNNING.get(t.lang)
            } else {
                texts::DAEMON_OFFLINE.get(t.lang)
            },
        ));
    let (title, detail) = match &s.settings.machines.info {
        Some(info) => {
            let d = &info.daemon;
            let os_arch = format!("{} · {}", format_os(&d.os), d.arch);
            let mut parts = vec![os_arch, format!("v{}", d.build)];
            if let Some(url) = &d.public_url {
                parts.push(url.clone());
            } else if !d.addrs.is_empty() {
                parts.push(d.addrs.join(", "));
            }
            if let Some(ep) = s.client.endpoint()
                && !parts.iter().any(|p| p.contains(&ep.url))
            {
                parts.push(ep.url.clone());
            }
            parts.push(d.data_dir.clone());
            (d.hostname.clone(), parts.join(" · "))
        }
        None => {
            let endpoint = s
                .client
                .endpoint()
                .map(|e| e.url.clone())
                .unwrap_or_else(|| "127.0.0.1:4870".to_owned());
            let detail = if s.settings.machines.loading {
                texts::LOADING.get(t.lang).to_owned()
            } else {
                endpoint
            };
            ("mango-harnessd".to_owned(), detail)
        }
    };
    let host_row = row()
        .min_h(58.0)
        .py(10.0)
        .center_y()
        .gap(14.0)
        .child(
            el().size(32.0, 32.0)
                .radius(8.0)
                .fill(t.search_bg)
                .center()
                .a11y_hidden()
                .child(icon(&icons::SERVER, 16.0).color(t.board.foreground_icon_primary)),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(line(title, body_regular(), t.board.text_primary))
                .child(help(detail, t)),
        )
        .child(badge);
    col()
        .gap(6.0)
        .child(section(t, texts::DAEMON_HOST.get(t.lang)))
        .child(list(t, [host_row]))
}

fn clients_section(s: &AppState, t: &Tokens) -> El {
    let devices = &s.client.state().settings.devices;
    let clients = s
        .settings
        .machines
        .info
        .as_ref()
        .map(|i| i.clients.as_slice())
        .unwrap_or(&[]);
    let content = if clients.is_empty() {
        let msg = if s.settings.machines.loading {
            texts::LOADING.get(t.lang)
        } else {
            texts::NO_CLIENTS.get(t.lang)
        };
        help(msg, t)
    } else {
        let rows = clients.iter().map(|client| {
            let device_name = client
                .device
                .as_deref()
                .and_then(|id| devices.iter().find(|d| d.id == id))
                .map(|d| d.name.as_str());
            let label = device_name
                .map(|name| format!("{} · {name}", client_kind_label(t.lang, &client.kind)))
                .unwrap_or_else(|| client_kind_label(t.lang, &client.kind).to_owned());
            let short_id = if client.client_id.len() > 16 {
                format!("{}...", &client.client_id[..16])
            } else {
                client.client_id.clone()
            };
            let badge = row()
                .center_y()
                .gap(6.0)
                .child(status_dot(
                    t,
                    if client.active {
                        DotTone::Green
                    } else {
                        DotTone::Gray
                    },
                ))
                .child(value(
                    t,
                    if client.active {
                        texts::CLIENT_ACTIVE.get(t.lang)
                    } else {
                        texts::CLIENT_CONNECTED.get(t.lang)
                    },
                ));
            row()
                .min_h(52.0)
                .py(10.0)
                .center_y()
                .gap(14.0)
                .child(
                    el().size(32.0, 32.0)
                        .radius(8.0)
                        .fill(t.search_bg)
                        .center()
                        .a11y_hidden()
                        .child(
                            icon(client_kind_icon(&client.kind), 16.0)
                                .color(t.board.foreground_icon_primary),
                        ),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(line(label, body_regular(), t.board.text_primary))
                        .child(help(short_id, t)),
                )
                .child(badge)
        });
        list(t, rows)
    };
    col()
        .gap(6.0)
        .child(section(t, texts::CONNECTED_CLIENTS.get(t.lang)))
        .child(content)
}

fn devices_section(s: &AppState, cx: &Cx<AppState>, t: &Tokens) -> El {
    let now = s.now_ms(cx);
    let devices = &s.client.state().settings.devices;
    let rows = std::iter::once(mobile::connect(s, cx, t))
        .chain(devices.iter().map(|d| mobile::device(t, d, now)));
    col()
        .gap(6.0)
        .child(section(t, texts::PAIRED_DEVICES.get(t.lang)))
        .child(list(t, rows))
}

pub fn view(s: &AppState, cx: &Cx<AppState>, t: &Tokens) -> El {
    let action = secondary(t, "machines-refresh", texts::REFRESH.get(t.lang))
        .on_press(|s: &mut AppState| refresh(s));
    let mut body = col()
        .gap(22.0)
        .child(daemon_section(s, t))
        .child(clients_section(s, t))
        .child(devices_section(s, cx, t));
    if let Some(error) = &s.settings.machines.error {
        body = body.child(item(
            t,
            texts::ERROR.get(t.lang),
            Some(error.clone()),
            el().a11y_hidden(),
        ));
    }
    page(
        "settings-machines",
        head(
            t,
            texts::MACHINES.get(t.lang),
            texts::MACHINES_ABOUT.get(t.lang),
            Some(action),
        ),
        body,
    )
}
