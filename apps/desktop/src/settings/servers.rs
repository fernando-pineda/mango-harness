use mh_i18n::Lang;
use mh_protocol::Event;
use mh_protocol::connectors::{self, CUSTOM_SERVER, Command, Credentials, Server, Tool, Transport};
use rune::{Color, Cursor, El, GridTrack, TextEdit, Tx, col, el, icon, row, spacer};

use super::parts::{head, line, note, toggle};
use super::{brands, credentials, login, texts};
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{
    Button, ButtonKind, ButtonSize, LinkButton, LinkKind, dot, icons, mono, sans, search_field,
    switch, tab, text_field,
};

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
        .filter(|x| {
            let listed = x.connected || !s.settings.only_connected;
            asks(s, x) || (listed && haystack(t.lang, x).contains(&needle))
        })
        .collect();
    let mut page = col()
        .child(head(
            t,
            texts::CONNECTORS.get(t.lang),
            texts::CONNECTORS_ABOUT.get(t.lang),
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
            .items_start()
            .children(shown.into_iter().map(|x| server(s, t, x))),
    )
}

pub struct Awaited {
    pub(super) command: Command,
    known: Vec<String>,
}

impl Awaited {
    fn is(&self, server: &Server) -> bool {
        match &self.command {
            Command::Connect { server: id, .. } => *id == server.id,
            _ => !self.known.contains(&server.id),
        }
    }
}

fn awaits(s: &AppState, server: &Server) -> bool {
    s.settings.awaiting.iter().any(|x| x.is(server))
}

fn stop_waiting(s: &mut AppState, server: &Server) {
    let awaiting = &mut s.settings.awaiting;
    if let Some(at) = awaiting.iter().position(|x| x.is(server)) {
        awaiting.remove(at);
    }
    for other in awaiting {
        other.known.push(server.id.clone());
    }
}

fn asks(s: &AppState, server: &Server) -> bool {
    s.settings.asking.as_ref() == Some(&server.id)
        && !server.connected
        && !server.missing.is_empty()
}

pub fn follow(s: &mut AppState, events: &[Event]) {
    for event in events {
        let Event::Connectors(connectors::Event::ServerUpserted(server)) = event else {
            continue;
        };
        let answered = credentials::are_needed(server) && server.authorization_url.is_none();
        if answered && awaits(s, server) {
            stop_waiting(s, server);
            if !s.settings.add_server && s.settings.asking.is_none() {
                ask(s, &server.id);
            }
        }
    }
    let online = s.client.online();
    if std::mem::replace(&mut s.settings.was_online, online) && !online {
        s.settings.awaiting.clear();
    }
    let servers = s.client.state().connectors.servers.iter();
    let connected: Vec<Server> = servers
        .filter(|x| x.connected && awaits(s, x))
        .cloned()
        .collect();
    for server in &connected {
        stop_waiting(s, server);
    }
    let servers = &s.client.state().connectors.servers;
    if s.settings.asking.is_some() && !servers.iter().any(|server| asks(s, server)) {
        close_form(s);
    }
}

pub fn restore(s: &mut AppState, rejected: &Command) {
    let command = without_credentials(rejected);
    s.settings.awaiting.retain(|x| x.command != command);
    if let Command::AddServer {
        name,
        target,
        credentials,
    } = rejected
        && s.settings.server_target.text.is_empty()
    {
        s.settings.server_name = TextEdit::new(name.clone().unwrap_or_default());
        s.settings.server_target = TextEdit::new(target.clone());
        if s.settings.asking.is_none() {
            s.settings.add_server = true;
            s.settings.add_credentials |= !credentials.is_empty();
        }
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
                    stop_waiting(s, &server);
                    authorize(s, &url, tx);
                }),
        )
    })
}

fn send(s: &mut AppState, command: Command) {
    s.client.send(mh_protocol::Command::Connectors(command));
}

fn request(s: &mut AppState, command: Command) {
    let servers = &s.client.state().connectors.servers;
    let known = servers.iter().map(|x| x.id.clone()).collect();
    s.settings.awaiting.push(Awaited {
        command: without_credentials(&command),
        known,
    });
    send(s, command);
}

fn without_credentials(command: &Command) -> Command {
    let mut command = command.clone();
    if let Command::Connect { credentials, .. } | Command::AddServer { credentials, .. } =
        &mut command
    {
        *credentials = Credentials::default();
    }
    command
}

fn connect(s: &mut AppState, tx: &mut Tx, server: &str, name: &str, credentials: Credentials) {
    s.notify(texts::connecting(s.lang(), Some(name)), tx);
    let server = server.to_owned();
    request(
        s,
        Command::Connect {
            server,
            credentials,
        },
    );
}

fn ask(s: &mut AppState, server: &str) {
    close_form(s);
    s.settings.asking = Some(server.to_owned());
}

fn answer(s: &mut AppState, tx: &mut Tx) {
    let servers = &s.client.state().connectors.servers;
    let Some(server) = servers.iter().find(|server| asks(s, server)).cloned() else {
        return;
    };
    match s.settings.answers.for_server(&server) {
        Ok(credentials) => {
            close_form(s);
            connect(s, tx, &server.id, &server.name, credentials);
        }
        Err(unanswered) => tx.focus(&unanswered, true),
    }
}

pub fn close_form(s: &mut AppState) -> bool {
    let was_open = s.settings.add_server || s.settings.asking.is_some();
    s.settings.add_server = false;
    s.settings.add_credentials = false;
    s.settings.asking = None;
    s.settings.answers = Default::default();
    was_open
}

fn cancel(s: &mut AppState, _: &mut Tx) {
    close_form(s);
}

fn added(s: &AppState) -> Vec<Server> {
    let servers = &s.client.state().connectors.servers;
    let missing = s.settings.awaiting.iter().filter_map(|awaited| {
        let Command::AddServer { name, target, .. } = &awaited.command else {
            return None;
        };
        (!servers.iter().any(|x| awaited.is(x))).then(|| Server {
            id: format!("added-{target}"),
            name: name
                .clone()
                .unwrap_or_else(|| texts::CUSTOM_NAME.get(s.lang()).into()),
            endpoint: target.clone(),
            transport: Transport::Remote,
            connected: false,
            exposed: true,
            summary: String::new(),
            tools: Vec::new(),
            authorization_url: None,
            credentials: Vec::new(),
            missing: Vec::new(),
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
    let daemon = s.client.endpoint();
    let remote = daemon.is_some_and(|daemon| login::is_elsewhere(&daemon.url));
    log_in(s, url, remote, tx);
}

pub fn log_in(s: &mut AppState, url: &str, remote: bool, tx: &mut Tx) {
    let lang = s.lang();
    if let Err(unavailable) = s.settings.logins.expect(url, login::LIFETIME, lang)
        && remote
    {
        s.notify(unavailable.text(lang), tx);
        return;
    }
    let failed = texts::NO_BROWSER.get(lang);
    let opened = tx.open_url_redacted_then(url, move |s: &mut AppState, result, tx| {
        if result.is_err() {
            s.notify(failed, tx);
        }
    });
    if opened.is_err() {
        s.notify(failed, tx);
    }
}

fn summary(lang: Lang, server: &Server) -> String {
    let total = server.tools.len();
    let allowed = server.tools.iter().filter(|t| t.enabled).count();
    match total - allowed {
        _ if server.id == CUSTOM_SERVER => texts::CUSTOM_ABOUT.get(lang).into(),
        _ if total == 0 => String::new(),
        0 => texts::tools(lang, total),
        blocked => texts::policy(lang, allowed, blocked),
    }
}

fn endpoint_of(lang: Lang, server: &Server) -> &str {
    if server.id == CUSTOM_SERVER {
        texts::CUSTOM_ENDPOINT.get(lang)
    } else {
        &server.endpoint
    }
}

fn describe(lang: Lang, tool: &Tool) -> &str {
    if tool.blocked {
        texts::BLOCKED.get(lang)
    } else {
        &tool.description
    }
}

fn haystack(lang: Lang, server: &Server) -> String {
    let (endpoint, summary) = (endpoint_of(lang, server), summary(lang, server));
    let mut text = format!("{} {endpoint} {summary}", server.name);
    for tool in &server.tools {
        text.push_str(&format!(" {} {}", tool.name, describe(lang, tool)));
    }
    text.to_lowercase()
}

fn endpoint(t: &Tokens, url: &str) -> El {
    let copied = url.to_string();
    row()
        .key("mcp-endpoint")
        .role("button")
        .label(texts::COPY_GATEWAY.get(t.lang))
        .help(texts::COPY_ENDPOINT.get(t.lang))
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
        .child(icon(&icons::COPY, 13.0).color(t.muted).a11y_hidden())
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            tx.copy(copied.clone());
            s.notify(texts::ENDPOINT_COPIED.get(s.lang()), tx);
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
            texts::SEARCH.get(t.lang),
            32.0,
            |s: &mut AppState| &mut s.settings.query,
        )))
        .child(
            row()
                .role("tablist")
                .label(texts::FILTER.get(t.lang))
                .gap(2.0)
                .child(filter(
                    "connectors-active",
                    texts::FILTER_ACTIVE.get(t.lang),
                    true,
                ))
                .child(filter(
                    "connectors-all",
                    texts::FILTER_ALL.get(t.lang),
                    false,
                )),
        )
        .child(
            Button::new("connector-add", texts::NEW_SERVER.get(t.lang))
                .kind(ButtonKind::Secondary)
                .size(ButtonSize::Small)
                .build(t)
                .on_press(|s: &mut AppState, tx: &mut Tx| {
                    if s.settings.add_server {
                        close_form(s);
                    } else {
                        open_form(s, tx);
                    }
                }),
        )
        .child(spacer())
        .child(line(
            texts::servers(t.lang, shown),
            mono(10.0, 400.0, 14.5, -0.02),
            t.muted,
        ))
}

fn open_form(s: &mut AppState, tx: &mut Tx) {
    close_form(s);
    s.settings.add_server = true;
    tx.focus("server-target", true);
}

fn add_form(s: &AppState, t: &Tokens) -> El {
    let details = if s.settings.add_credentials {
        credentials::optional(s, t, submit)
    } else {
        row().child(
            LinkButton::new("server-credentials-open", texts::CREDENTIALS.get(t.lang))
                .kind(LinkKind::Secondary)
                .size(ButtonSize::Xs)
                .build(t)
                .on_press(|s: &mut AppState| s.settings.add_credentials = true),
        )
    };
    col()
        .key("server-form")
        .role("form")
        .label(texts::ADD_SERVER.get(t.lang))
        .mt(10.0)
        .gap(8.0)
        .child(target_fields(s, t))
        .child(details)
}

fn target_fields(s: &AppState, t: &Tokens) -> El {
    row()
        .center_y()
        .gap(8.0)
        .child(
            text_field(
                t,
                "server-name",
                &s.settings.server_name,
                texts::SERVER_NAME.get(t.lang),
                texts::OPTIONAL_NAME.get(t.lang),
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
                    texts::TARGET.get(t.lang),
                    texts::TARGET.get(t.lang),
                    true,
                    |s: &mut AppState| &mut s.settings.server_target,
                )
                .on_submit(submit),
            ),
        )
        .child(
            Button::new("server-cancel", texts::CANCEL.get(t.lang))
                .kind(ButtonKind::Secondary)
                .size(ButtonSize::Small)
                .build(t)
                .on_press(cancel),
        )
        .child(
            Button::new("server-submit", texts::ADD.get(t.lang))
                .size(ButtonSize::Small)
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
    let credentials = match s.settings.answers.for_new_server() {
        Ok(credentials) => credentials,
        Err(incomplete) => {
            tx.focus(&incomplete, true);
            return;
        }
    };
    let name = s.settings.server_name.text.trim().to_string();
    let name = (!name.is_empty()).then_some(name);
    close_form(s);
    s.settings.only_connected = false;
    s.settings.query = Default::default();
    s.settings.server_name = Default::default();
    s.settings.server_target = Default::default();
    s.notify(texts::connecting(s.lang(), name.as_deref()), tx);
    request(
        s,
        Command::AddServer {
            name,
            target,
            credentials,
        },
    );
}

fn server(s: &AppState, t: &Tokens, server: &Server) -> El {
    let (waiting, asking) = (awaits(s, server), asks(s, server));
    let id = server.id.clone();
    let name = server.name.clone();
    let button = |label: &str| {
        Button::new(format!("connect-{id}"), label)
            .kind(ButtonKind::Secondary)
            .size(ButtonSize::Xs)
    };
    let action = if server.connected {
        LinkButton::new(format!("manage-{id}"), texts::MANAGE.get(t.lang))
            .kind(LinkKind::Secondary)
            .size(ButtonSize::Xs)
            .build(t)
            .label(texts::manage(t.lang, &name))
            .h(26.0)
            .px(6.0)
            .center()
            .on_press(move |s: &mut AppState| {
                close_form(s);
                s.settings.tools_of = Some(id.clone());
            })
    } else if let Some(url) = server.authorization_url.clone() {
        button(texts::AUTHORIZE.get(t.lang))
            .build(t)
            .label(texts::authorize(t.lang, &name))
            .on_press(move |s: &mut AppState, tx: &mut Tx| authorize(s, &url, tx))
    } else if waiting {
        button(texts::CONNECT.get(t.lang)).disabled(true).build(t)
    } else {
        let is_complete = server.missing.is_empty();
        button(texts::CONNECT.get(t.lang))
            .build(t)
            .label(texts::connect(t.lang, &name))
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                if id == CUSTOM_SERVER {
                    open_form(s, tx);
                } else if is_complete {
                    connect(s, tx, &id, &name, Credentials::default());
                } else {
                    ask(s, &id);
                }
            })
    };
    let detail = match (server.connected, &server.authorization_url) {
        (false, Some(_)) => texts::AUTHORIZE_ABOUT.get(t.lang).into(),
        (false, None) if waiting => texts::CONNECTING.get(t.lang).into(),
        (false, None) if credentials::was_refused(server) => {
            texts::REFUSED_SHORT.get(t.lang).into()
        }
        (false, None) if credentials::are_needed(server) => texts::NEEDS_SHORT.get(t.lang).into(),
        _ => summary(t.lang, server),
    };
    let mut status = row().min_h(22.0).center_y().gap(8.0);
    if server.connected {
        status = status.child(
            row()
                .center_y()
                .gap(6.0)
                .child(dot(t.green, 5.0))
                .child(line(
                    texts::ACTIVE.get(t.lang),
                    sans(11.0, 500.0, 16.0, 0.0),
                    t.green,
                )),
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
        .hover(if asking { Color::TRANSPARENT } else { t.hover })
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
                            line(
                                endpoint_of(t.lang, server),
                                mono(9.8, 400.0, 14.0, -0.02),
                                t.muted,
                            )
                            .truncate(),
                        ),
                )
                .children((!asking).then_some(action)),
        )
        .child(if asking {
            credentials::ask(s, t, server, answer, cancel)
        } else {
            status.child(
                line(detail, sans(10.5, 400.0, 16.0, 0.0), t.muted)
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            )
        })
}

fn empty(t: &Tokens) -> El {
    col()
        .mt(48.0)
        .gap(4.0)
        .items_center()
        .child(line(
            texts::NO_MATCH.get(t.lang),
            sans(12.5, 600.0, 18.1, 0.0),
            t.text,
        ))
        .child(line(
            texts::NO_MATCH_ABOUT.get(t.lang),
            sans(12.0, 400.0, 17.4, 0.0),
            t.muted,
        ))
}

fn tools(t: &Tokens, server: &Server) -> El {
    let dot = || line("·", sans(12.0, 400.0, 17.4, 0.0), t.muted.alpha(0.7)).a11y_hidden();
    let back = row()
        .key("connector-back")
        .role("button")
        .label(texts::CONNECTORS.get(t.lang))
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
            icon(&icons::BACK, 13.0)
                .color(t.text_2)
                .group_color(t.text)
                .a11y_hidden(),
        )
        .child(
            line(
                texts::CONNECTORS.get(t.lang),
                sans(11.5, 500.0, 16.7, 0.0),
                t.text_2,
            )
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
        .child(line(
            texts::GLOBAL.get(t.lang),
            sans(10.0, 600.0, 14.5, 0.0),
            t.text_2,
        ));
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
                .child(line(
                    texts::EXPOSED.get(t.lang),
                    sans(12.5, 600.0, 18.1, 0.0),
                    t.text,
                ))
                .child(note(texts::EXPOSED_ABOUT.get(t.lang), 16.5, t)),
        )
        .child(toggle(
            t,
            "server-exposed",
            texts::EXPOSED.get(t.lang),
            exposed,
            move |s| {
                send(
                    s,
                    Command::SetExposed {
                        server: id.clone(),
                        exposed: !exposed,
                    },
                );
            },
        ));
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
        .child(
            line(
                texts::TOOLS.get(t.lang),
                sans(9.5, 600.0, 13.8, 0.09),
                t.muted,
            )
            .mt(18.0),
        )
        .child(list)
}

fn tool(t: &Tokens, server: &str, tool: &Tool) -> El {
    let name = texts::allow(t.lang, &tool.name);
    let key = format!("tool-{}", tool.name);
    let mut main =
        col()
            .min_w(0.0)
            .gap(3.0)
            .child(line(&tool.name, mono(11.5, 600.0, 16.0, -0.02), t.text));
    let description = describe(t.lang, tool);
    if !description.is_empty() {
        main = main.child(line(description, sans(11.0, 400.0, 15.0, 0.0), t.muted));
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
