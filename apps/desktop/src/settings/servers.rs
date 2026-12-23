use mh_i18n::Lang;
use mh_protocol::Event;
use mh_protocol::connectors::{self, CUSTOM_SERVER, Command, Credentials, Server, Tool, Transport};
use rune::{Color, El, GridTrack, TextEdit, Tx, col, el, row, spacer};

use super::parts::{head, header, help, item, line, list, page, section, toggle};
use super::{brands, credentials, login, server_menu, texts};
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{
    Button, ButtonKind, ButtonSize, ChipColor, DotTone, FieldSize, LinkButton, LinkKind,
    body_2_medium, body_2_regular, body_medium, breadcrumb, breadcrumb_current, breadcrumb_link,
    chip, field_label, icons, locked_switch, search_field, status_dot, tab_list, text_field,
    underline_tab,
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
    let head = head(
        t,
        texts::CONNECTORS.get(t.lang),
        texts::CONNECTORS_SUBTITLE.get(t.lang),
        Some(endpoint(t, &state.gateway_url)),
    );
    let on_watchers = s.settings.connectors_tab == 1;
    let domain_tabs = tab_list(
        t,
        "connectors-domain-tabs",
        texts::CONNECTORS.get(t.lang),
        usize::from(on_watchers),
        vec![
            underline_tab(
                t,
                "connectors-tab-servers",
                texts::TAB_SERVERS.get(t.lang),
                !on_watchers,
            )
            .on_press(|s: &mut AppState| {
                s.settings.connectors_tab = 0;
                s.settings.watchers.close_popovers();
            }),
            underline_tab(
                t,
                "connectors-tab-watchers",
                texts::TAB_WATCHERS.get(t.lang),
                on_watchers,
            )
            .on_press(|s: &mut AppState| {
                s.settings.connectors_tab = 1;
                s.settings.open_popover = None;
            }),
        ],
    );
    if on_watchers {
        let body = col()
            .gap(16.0)
            .child(domain_tabs)
            .child(super::watchers::body(s, t));
        return page("settings-connectors", head, body);
    }
    let form = s.settings.add_server.then(|| add_form(s, t));
    let body = col()
        .gap(16.0)
        .child(domain_tabs)
        .child(toolbar(s, t, shown.len()))
        .children(authorizations(s))
        .children(form);
    let body = if shown.is_empty() {
        body.child(empty(t))
    } else {
        body.child(
            col()
                .mx(-8.0)
                .grid_columns(&[GridTrack::new(0.0, 1.0), GridTrack::new(0.0, 1.0)])
                .gaps(4.0, 16.0)
                .items_start()
                .children(shown.into_iter().map(|x| server(s, t, x))),
        )
    };
    page("settings-connectors", head, body)
}

pub struct Awaited {
    pub(super) command: Command,
    known: Vec<String>,
    was_connected: bool,
    old_page: Option<String>,
}

impl Awaited {
    fn is(&self, server: &Server) -> bool {
        match &self.command {
            Command::Connect { server: id, .. } => *id == server.id,
            _ => !self.known.contains(&server.id),
        }
    }
}

pub fn awaits(s: &AppState, server: &Server) -> bool {
    s.settings.awaiting.iter().any(|x| x.is(server))
}

fn login_page<'a>(s: &AppState, server: &'a Server) -> Option<&'a String> {
    let page = server.authorization_url.as_ref();
    let mut awaiting = s.settings.awaiting.iter().filter(|x| x.is(server));
    page.filter(|page| awaiting.all(|x| x.old_page.as_ref() != Some(page)))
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
    s.settings.asking.as_ref() == Some(&server.id) && s.settings.answers.suit(server)
}

pub fn follow(s: &mut AppState, events: &[Event]) {
    for event in events {
        let Event::Connectors(connectors::Event::ServerUpserted(server)) = event else {
            continue;
        };
        if !server.connected {
            let awaiting = s.settings.awaiting.iter_mut();
            for awaited in awaiting.filter(|x| x.is(server)) {
                awaited.was_connected = false;
            }
        }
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
        .filter(|x| {
            let mut awaiting = s.settings.awaiting.iter();
            x.connected && awaiting.any(|awaited| awaited.is(x) && !awaited.was_connected)
        })
        .cloned()
        .collect();
    for server in &connected {
        stop_waiting(s, server);
    }
    let servers = &s.client.state().connectors.servers;
    let acting = s.settings.acting.as_ref();
    if acting.is_some_and(|x| !servers.iter().any(|server| x.is_on(server))) {
        s.settings.acting = None;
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
        let url = login_page(s, server)?.clone();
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
    let before = servers
        .iter()
        .find(|x| matches!(&command, Command::Connect { server, .. } if *server == x.id));
    let awaited = Awaited {
        command: without_credentials(&command),
        known: servers.iter().map(|x| x.id.clone()).collect(),
        was_connected: before.is_some_and(|x| x.connected),
        old_page: before.and_then(|x| x.authorization_url.clone()),
    };
    s.settings.awaiting.push(awaited);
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
    s.settings.acting = None;
    s.settings.asking = Some(server.to_owned());
}

pub fn change(s: &mut AppState, server: &str) {
    ask(s, server);
    s.settings.answers = credentials::Answers::to_change();
}

pub fn disconnect(s: &mut AppState, server: &Server) {
    stop_waiting(s, server);
    let server = server.id.clone();
    send(s, Command::Disconnect { server });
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
            added: false,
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
    Button::new("mcp-endpoint", url)
        .kind(ButtonKind::Secondary)
        .size(ButtonSize::Small)
        .trailing_icon(&icons::COPY)
        .build(t)
        .label(texts::COPY_GATEWAY.get(t.lang))
        .help(texts::COPY_ENDPOINT.get(t.lang))
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            tx.copy(copied.clone());
            s.notify(texts::ENDPOINT_COPIED.get(s.lang()), tx);
        })
}

fn toolbar(s: &AppState, t: &Tokens, shown: usize) -> El {
    let only_connected = s.settings.only_connected;
    let filter = |key: &str, name: &str, connected: bool| {
        underline_tab(t, key, name, only_connected == connected)
            .on_press(move |s: &mut AppState| s.settings.only_connected = connected)
    };
    let filters = vec![
        filter("connectors-active", texts::FILTER_ACTIVE.get(t.lang), true),
        filter("connectors-all", texts::FILTER_ALL.get(t.lang), false),
    ];
    let search = search_field(
        t,
        "connector-search",
        &s.settings.query,
        texts::SEARCH.get(t.lang),
        FieldSize::Small,
        |s: &mut AppState| &mut s.settings.query,
    );
    let add = Button::new("connector-add", texts::NEW_SERVER.get(t.lang))
        .kind(ButtonKind::Secondary)
        .size(ButtonSize::Small)
        .build(t)
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            if s.settings.add_server {
                close_form(s);
            } else {
                open_form(s, tx);
            }
        });
    col()
        .gap(12.0)
        .child(
            row()
                .center_y()
                .gap(12.0)
                .child(el().w(300.0).child(search))
                .child(add)
                .child(spacer())
                .child(help(texts::servers(t.lang, shown), t)),
        )
        .child(tab_list(
            t,
            "connectors-filter",
            texts::FILTER.get(t.lang),
            usize::from(!only_connected),
            filters,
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
    let page = login_page(s, server);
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
            .on_press(move |s: &mut AppState| {
                close_form(s);
                s.settings.tools_of = Some(id.clone());
            })
    } else if let Some(url) = page.cloned() {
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
    let detail = match (server.connected, page) {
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
                .child(status_dot(t, DotTone::Green))
                .child(line(
                    texts::ACTIVE.get(t.lang),
                    body_2_medium(),
                    t.board.text_primary,
                )),
        );
    }
    let actions = (!asking).then(|| {
        row()
            .center_y()
            .gap(4.0)
            .children(server_menu::button(s, t, server))
            .child(action)
    });
    col()
        .key(format!("server-{}", server.id))
        .min_w(0.0)
        .min_h(84.0)
        .px(8.0)
        .py(9.0)
        .gap(8.0)
        .justify_between()
        .radius(10.0)
        .hover_group()
        .hover_fill(if asking {
            Color::TRANSPARENT
        } else {
            t.board.background_primary_hover
        })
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
                        .child(line(&server.name, body_medium(), t.board.text_primary).truncate())
                        .child(
                            line(
                                endpoint_of(t.lang, server),
                                body_2_regular(),
                                t.board.text_secondary,
                            )
                            .truncate(),
                        ),
                )
                .children(actions),
        )
        .child(if asking {
            credentials::ask(s, t, server, answer, cancel)
        } else {
            status.child(
                line(detail, body_2_regular(), t.board.text_secondary)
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
        .child(field_label(t, texts::NO_MATCH.get(t.lang)))
        .child(help(texts::NO_MATCH_ABOUT.get(t.lang), t))
}

fn tools(t: &Tokens, server: &Server) -> El {
    let back = breadcrumb_link(t, "connector-back", texts::CONNECTORS.get(t.lang))
        .on_press(|s: &mut AppState| s.settings.tools_of = None);
    let trail = vec![back, breadcrumb_current(t, &server.name)];
    let global = chip(t, texts::GLOBAL.get(t.lang), ChipColor::default());
    let title = col()
        .gap(6.0)
        .child(breadcrumb(t, texts::BREADCRUMB.get(t.lang), trail))
        .child(
            row()
                .center_y()
                .gap(8.0)
                .child(line(&server.endpoint, body_2_regular(), t.board.text_secondary).truncate())
                .child(global),
        );
    let (id, exposed) = (server.id.clone(), server.exposed);
    let exposure = toggle(
        t,
        "server-exposed",
        texts::EXPOSED.get(t.lang),
        exposed,
        move |s| {
            let server = id.clone();
            send(
                s,
                Command::SetExposed {
                    server,
                    exposed: !exposed,
                },
            );
        },
    );
    let about = Some(texts::EXPOSED_ABOUT.get(t.lang).into());
    let tools = server.tools.iter().map(|x| tool(t, &server.id, x));
    let body = col()
        .gap(24.0)
        .child(item(t, texts::EXPOSED.get(t.lang), about, exposure))
        .child(
            col()
                .child(section(t, texts::TOOLS.get(t.lang)))
                .child(list(t, tools)),
        );
    page("settings-connector", header(t, title, None), body)
}

fn tool(t: &Tokens, server: &str, tool: &Tool) -> El {
    let name = texts::allow(t.lang, &tool.name);
    let key = format!("tool-{}", tool.name);
    let description = describe(t.lang, tool);
    let control = if tool.blocked {
        locked_switch(t, key, name, false)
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
    let detail = (!description.is_empty()).then(|| description.into());
    item(t, &tool.name, detail, control)
}
