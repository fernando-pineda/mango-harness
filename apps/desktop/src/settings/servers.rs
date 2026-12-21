use mh_protocol::connectors::{CUSTOM_SERVER, Command, Server, Tool, Transport};
use rune::{Cursor, El, GridTrack, TextEdit, Tx, col, el, icon, row, spacer};
use url::Url;

use super::parts::{head, line, note, toggle};
use super::{brands, login};
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{
    Button, ButtonKind, dot, icons, mono, sans, search_field, switch, tab, text_button, text_field,
};

const SEARCH: &str = "Buscar servidor o herramienta...";
const TARGET: &str = "URL remota o comando stdio";

pub fn view(s: &AppState, t: &Tokens) -> El {
    let state = &s.client.state().connectors;
    let open = s.settings.tools_of.as_ref();
    if let Some(server) = state.servers.iter().find(|x| Some(&x.id) == open) {
        return tools(t, server);
    }
    let needle = s.settings.query.text.trim().to_lowercase();
    let added = added(s);
    let shown: Vec<&Server> = state
        .servers
        .iter()
        .chain(&added)
        .filter(|x| x.connected || !s.settings.only_connected)
        .filter(|x| haystack(x).contains(&needle))
        .collect();
    let mut page = col()
        .child(head(
            t,
            "Conectores",
            "MCPJungle · un solo endpoint global compartido por todos los agentes",
            Some(endpoint(t, &state.gateway_url)),
        ))
        .child(toolbar(s, t, shown.len()))
        .children(authorizations(s));
    if s.settings.add_server {
        page = page.child(add_form(s, t));
    }
    if shown.is_empty() {
        return page.child(empty(t));
    }
    page.child(
        col()
            .mt(8.0)
            .grid_columns(&[GridTrack::new(0.0, 1.0), GridTrack::new(0.0, 1.0)])
            .gaps(2.0, 22.0)
            .children(shown.into_iter().map(|x| server(s, t, x))),
    )
}

pub struct Awaited {
    command: Command,
    known: Vec<String>,
}

impl Awaited {
    fn is(&self, server: &Server) -> bool {
        match &self.command {
            Command::Connect { server: id } => *id == server.id,
            _ => !self.known.contains(&server.id),
        }
    }
}

fn awaits(s: &AppState, server: &Server) -> bool {
    s.settings.awaiting.iter().any(|x| x.is(server))
}

pub fn forget_connected(s: &mut AppState) {
    let servers = &s.client.state().connectors.servers;
    s.settings.awaiting.retain(|x| {
        !servers
            .iter()
            .any(|server| server.connected && x.is(server))
    });
}

pub fn restore(s: &mut AppState, rejected: &Command) {
    s.settings.awaiting.retain(|x| x.command != *rejected);
    if let Command::AddServer { name, target } = rejected
        && s.settings.server_target.text.is_empty()
    {
        s.settings.add_server = true;
        s.settings.server_name = TextEdit::new(name.clone().unwrap_or_default());
        s.settings.server_target = TextEdit::new(target.clone());
    }
}

fn authorizations(s: &AppState) -> impl Iterator<Item = El> {
    let servers = s.client.state().connectors.servers.iter();
    servers.filter(|x| awaits(s, x)).filter_map(|server| {
        let url = server.authorization_url.clone()?;
        let key = format!("authorize-{}", server.id);
        let server = server.clone();
        Some(
            el().key(key)
                .a11y_hidden()
                .on_mount(move |s: &mut AppState, tx: &mut Tx| {
                    s.settings.awaiting.retain(|x| !x.is(&server));
                    authorize(s, &url, tx);
                }),
        )
    })
}

fn counted(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn send(s: &mut AppState, command: Command) {
    s.client.send(mh_protocol::Command::Connectors(command));
}

fn request(s: &mut AppState, command: Command) {
    let servers = &s.client.state().connectors.servers;
    let known = servers.iter().map(|x| x.id.clone()).collect();
    s.settings.awaiting.push(Awaited {
        command: command.clone(),
        known,
    });
    send(s, command);
}

fn added(s: &AppState) -> Vec<Server> {
    let servers = &s.client.state().connectors.servers;
    let missing = s.settings.awaiting.iter().filter_map(|awaited| {
        let Command::AddServer { name, target } = &awaited.command else {
            return None;
        };
        (!servers.iter().any(|x| awaited.is(x))).then(|| Server {
            id: format!("added-{target}"),
            name: name.clone().unwrap_or_else(|| "Custom MCP".into()),
            endpoint: target.clone(),
            transport: Transport::Remote,
            connected: false,
            exposed: true,
            summary: String::new(),
            tools: Vec::new(),
            authorization_url: None,
        })
    });
    missing.collect()
}

pub fn forward_logins(s: &mut AppState) {
    while let Some(callback_url) = s.settings.logins.returned() {
        send(s, Command::CompleteAuthorization { callback_url });
    }
    let servers = &s.client.state().connectors.servers;
    s.settings.logins.keep(|authorization| {
        servers
            .iter()
            .any(|x| x.authorization_url.as_deref() == Some(authorization))
    });
}

fn authorize(s: &mut AppState, url: &str, tx: &mut Tx) {
    let endpoint = s.client.endpoint().and_then(|e| Url::parse(&e.url).ok());
    let remote = endpoint.is_some_and(|daemon| !login::is_loopback(&daemon));
    log_in(s, url, remote, tx);
}

pub fn log_in(s: &mut AppState, url: &str, remote: bool, tx: &mut Tx) {
    const FAILED: &str = "No se pudo abrir el navegador";
    if let Err(unavailable) = s.settings.logins.expect(url, login::LIFETIME)
        && remote
    {
        s.notify(unavailable.to_string(), tx);
        return;
    }
    let opened = tx.open_url_redacted_then(url, |s: &mut AppState, result, tx| {
        if result.is_err() {
            s.notify(FAILED, tx);
        }
    });
    if opened.is_err() {
        s.notify(FAILED, tx);
    }
}

fn haystack(server: &Server) -> String {
    let mut text = format!("{} {} {}", server.name, server.endpoint, server.summary);
    for tool in &server.tools {
        text.push_str(&format!(" {} {}", tool.name, tool.description));
    }
    text.to_lowercase()
}

fn endpoint(t: &Tokens, url: &str) -> El {
    let copied = url.to_string();
    row()
        .key("mcp-endpoint")
        .role("button")
        .label("Copiar endpoint MCPJungle")
        .help("Copiar endpoint")
        .h(30.0)
        .pl(11.0)
        .pr(9.0)
        .gap(8.0)
        .center_y()
        .radius(8.0)
        .border(1.0, t.line)
        .hover(t.hover)
        .hover_border(t.line_strong)
        .hover_group()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 2.0, t.blue)
        .child(
            line(url, mono(9.8, 400.0, 14.2, -0.02), t.text_2)
                .group_color(t.text)
                .a11y_hidden(),
        )
        .child(icon(&icons::COPY_FIELD, 13.0).color(t.muted).a11y_hidden())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            tx.copy(copied.clone());
            s.notify("Endpoint copiado", tx);
        })
}

fn toolbar(s: &AppState, t: &Tokens, shown: usize) -> El {
    let filter = |key: &str, name: &str, only_connected: bool| {
        let active = s.settings.only_connected == only_connected;
        tab(t, key, name, active, 32.0, 11.5)
            .px(9.0)
            .on_press(move |s: &mut AppState| s.settings.only_connected = only_connected)
    };
    row()
        .mt(12.0)
        .h(32.0)
        .center_y()
        .gap(10.0)
        .child(el().w(300.0).child(search_field(
            t,
            "connector-search",
            &s.settings.query,
            SEARCH,
            32.0,
            |s: &mut AppState| &mut s.settings.query,
        )))
        .child(
            row()
                .role("tablist")
                .label("Filtrar servidores")
                .gap(2.0)
                .child(filter("connectors-active", "Activos", true))
                .child(filter("connectors-all", "Todos", false)),
        )
        .child(
            Button::new("connector-add", "+ Agregar servidor")
                .kind(ButtonKind::Outline)
                .large()
                .padding(11.0)
                .build(t)
                .on_press(|s: &mut AppState, tx: &mut Tx| {
                    if s.settings.add_server {
                        s.settings.add_server = false;
                    } else {
                        open_form(s, tx);
                    }
                }),
        )
        .child(spacer())
        .child(line(
            counted(shown, "servidor", "servidores"),
            mono(10.0, 400.0, 14.5, -0.02),
            t.muted,
        ))
}

fn open_form(s: &mut AppState, tx: &mut Tx) {
    s.settings.add_server = true;
    tx.focus("server-target", true);
}

fn add_form(s: &AppState, t: &Tokens) -> El {
    row()
        .key("server-form")
        .role("form")
        .label("Agregar servidor")
        .mt(10.0)
        .center_y()
        .gap(8.0)
        .child(
            text_field(
                t,
                "server-name",
                &s.settings.server_name,
                "Nombre del servidor",
                "Nombre (opcional)",
                false,
                |s: &mut AppState| &mut s.settings.server_name,
            )
            .w(150.0)
            .on_submit(submit),
        )
        .child(
            el().grow(1.0).min_w(0.0).child(
                text_field(
                    t,
                    "server-target",
                    &s.settings.server_target,
                    TARGET,
                    TARGET,
                    true,
                    |s: &mut AppState| &mut s.settings.server_target,
                )
                .on_submit(submit),
            ),
        )
        .child(
            Button::new("server-cancel", "Cancelar")
                .kind(ButtonKind::Outline)
                .large()
                .padding(10.0)
                .build(t)
                .on_press(|s: &mut AppState| s.settings.add_server = false),
        )
        .child(
            Button::new("server-submit", "Agregar")
                .large()
                .build(t)
                .on_press(submit),
        )
}

fn submit(s: &mut AppState, tx: &mut Tx) {
    let target = s.settings.server_target.text.trim().to_string();
    if target.is_empty() {
        tx.focus("server-target", true);
        return;
    }
    let name = s.settings.server_name.text.trim().to_string();
    let name = (!name.is_empty()).then_some(name);
    s.settings.add_server = false;
    s.settings.only_connected = false;
    s.settings.query = Default::default();
    s.settings.server_name = Default::default();
    s.settings.server_target = Default::default();
    s.notify(
        format!("Conectando {}", name.as_deref().unwrap_or("servidor")),
        tx,
    );
    request(s, Command::AddServer { name, target });
}

fn server(s: &AppState, t: &Tokens, server: &Server) -> El {
    let waiting = awaits(s, server);
    let id = server.id.clone();
    let name = server.name.clone();
    let connect = |label: &str| {
        Button::new(format!("connect-{id}"), label)
            .kind(ButtonKind::Outline)
            .small()
            .padding(11.0)
    };
    let action = if server.connected {
        text_button(t, format!("manage-{id}"), "Gestionar", 11.0)
            .label(format!("Gestionar {name}"))
            .h(26.0)
            .px(6.0)
            .center()
            .on_press(move |s: &mut AppState| {
                s.settings.add_server = false;
                s.settings.tools_of = Some(id.clone());
            })
    } else if let Some(url) = server.authorization_url.clone() {
        connect("Autorizar")
            .build(t)
            .label(format!("Autorizar {name}"))
            .on_press(move |s: &mut AppState, tx: &mut Tx| authorize(s, &url, tx))
    } else if waiting {
        connect("Conectar").disabled(true).build(t)
    } else {
        connect("Conectar")
            .build(t)
            .label(format!("Conectar {name}"))
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                if id == CUSTOM_SERVER {
                    open_form(s, tx);
                } else {
                    s.notify(format!("Conectando {name}"), tx);
                    request(s, Command::Connect { server: id.clone() });
                }
            })
    };
    let detail = match (server.connected, &server.authorization_url) {
        (false, Some(_)) => "Autoriza el acceso en tu navegador",
        (false, None) if waiting => "Conectando",
        _ => &server.summary,
    };
    let mut status = row().min_h(22.0).center_y().gap(8.0);
    if server.connected {
        status = status.child(
            row()
                .center_y()
                .gap(6.0)
                .child(dot(t.green, 5.0))
                .child(line("Activo", sans(11.0, 500.0, 16.0, 0.0), t.green)),
        );
    }
    col()
        .key(format!("server-{}", server.id))
        .min_w(0.0)
        .min_h(84.0)
        .px(8.0)
        .py(9.0)
        .gap(8.0)
        .justify_between()
        .radius(10.0)
        .hover(t.hover)
        .child(
            row()
                .center_y()
                .gap(9.0)
                .child(brands::tile(t, &server.id))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(1.0)
                        .child(
                            line(&server.name, sans(12.5, 600.0, 16.0, -0.006), t.text).truncate(),
                        )
                        .child(
                            line(&server.endpoint, mono(9.8, 400.0, 14.0, -0.02), t.muted)
                                .truncate(),
                        ),
                )
                .child(action),
        )
        .child(
            status.child(
                line(detail, sans(10.5, 400.0, 16.0, 0.0), t.muted)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            ),
        )
}

fn empty(t: &Tokens) -> El {
    col()
        .mt(48.0)
        .gap(4.0)
        .items_center()
        .child(line(
            "Sin servidores que coincidan",
            sans(12.5, 600.0, 18.1, 0.0),
            t.text,
        ))
        .child(line(
            "Prueba con otro nombre o cambia el filtro.",
            sans(12.0, 400.0, 17.4, 0.0),
            t.muted,
        ))
}

fn tools(t: &Tokens, server: &Server) -> El {
    let dot = || line("·", sans(12.0, 400.0, 17.4, 0.0), t.muted.alpha(0.7)).a11y_hidden();
    let back = row()
        .key("connector-back")
        .role("button")
        .label("Conectores")
        .h(28.0)
        .pl(4.0)
        .pr(7.0)
        .gap(4.0)
        .center_y()
        .radius(7.0)
        .hover(t.hover)
        .hover_group()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(2.0, 0.0, t.blue)
        .child(
            icon(&icons::BACK_SMALL, 13.0)
                .color(t.text_2)
                .group_color(t.text)
                .a11y_hidden(),
        )
        .child(
            line("Conectores", sans(11.5, 500.0, 16.7, 0.0), t.text_2)
                .group_color(t.text)
                .a11y_hidden(),
        )
        .on_press(|s: &mut AppState| s.settings.tools_of = None);
    let global = el()
        .h(22.0)
        .px(7.0)
        .center()
        .radius(6.0)
        .fill(t.chip)
        .child(line("Global", sans(10.0, 600.0, 14.5, 0.0), t.text_2));
    let (id, exposed) = (server.id.clone(), server.exposed);
    let exposure = row()
        .mt(14.0)
        .pt(13.0)
        .pb(14.0)
        .center_y()
        .justify_between()
        .gap(22.0)
        .border_sides([1.0, 0.0, 1.0, 0.0], t.line_soft)
        .border_layout()
        .child(
            col()
                .min_w(0.0)
                .gap(3.0)
                .child(line(EXPOSED, sans(12.5, 600.0, 18.1, 0.0), t.text))
                .child(note(
                    "MCPJungle expone las herramientas permitidas de este servidor a todos los agentes del workspace.",
                    16.5,
                    t,
                )),
        )
        .child(toggle(t, "server-exposed", EXPOSED, exposed, move |s| {
            send(
                s,
                Command::SetExposed {
                    server: id.clone(),
                    exposed: !exposed,
                },
            );
        }));
    let mut list = col()
        .mt(6.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], t.line_soft)
        .border_layout();
    for x in &server.tools {
        list = list.child(tool(t, &server.id, x));
    }
    col()
        .child(
            row()
                .min_h(30.0)
                .center_y()
                .gap(9.0)
                .child(back)
                .child(dot())
                .child(line(&server.name, sans(19.0, 600.0, 24.0, -0.022), t.text).role("heading"))
                .child(dot())
                .child(line(
                    &server.endpoint,
                    mono(10.5, 400.0, 15.2, -0.02),
                    t.muted,
                ))
                .child(dot())
                .child(global),
        )
        .child(exposure)
        .child(line("HERRAMIENTAS", sans(9.5, 600.0, 13.8, 0.09), t.muted).mt(18.0))
        .child(list)
}

const EXPOSED: &str = "Expuesto a todos los agentes";

fn tool(t: &Tokens, server: &str, tool: &Tool) -> El {
    let name = format!("Permitir {}", tool.name);
    let key = format!("tool-{}", tool.name);
    let mut main =
        col()
            .min_w(0.0)
            .gap(3.0)
            .child(line(&tool.name, mono(11.5, 600.0, 16.0, -0.02), t.text));
    if !tool.description.is_empty() {
        main = main.child(line(
            &tool.description,
            sans(11.0, 400.0, 15.0, 0.0),
            t.muted,
        ));
    }
    let control = if tool.blocked {
        switch(t, key, name, false)
            .cursor(Cursor::NotAllowed)
            .disabled(true)
    } else {
        let command = Command::SetToolEnabled {
            server: server.into(),
            tool: tool.name.clone(),
            enabled: !tool.enabled,
        };
        toggle(t, &key, &name, tool.enabled, move |s| {
            send(s, command.clone());
        })
    };
    row()
        .min_h(50.0)
        .px(2.0)
        .py(10.0)
        .center_y()
        .justify_between()
        .gap(18.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], t.line_soft)
        .border_layout()
        .child(main)
        .child(control)
}
