use std::collections::{BTreeMap, BTreeSet};

use mh_protocol::connectors::{Credential, Credentials, Secret, Server};
use rune::{El, GridTrack, SecretInput, TextEdit, Tx, col, row, spacer};

use super::parts::{field, help};
use super::texts;
use crate::app::AppState;
use crate::theme::Tokens;
use crate::ui::{Button, ButtonKind, ButtonSize, LinkButton, LinkKind, secret_field, text_field};

const OPTIONAL: [Credential; 4] = [
    Credential::ClientId,
    Credential::ClientSecret,
    Credential::Token,
    Credential::Scopes,
];

type Submit = fn(&mut AppState, &mut Tx);

#[derive(Default)]
pub struct Answers {
    plain: BTreeMap<Credential, TextEdit>,
    secret: BTreeMap<Credential, SecretInput>,
    named: BTreeMap<usize, Named>,
    by_token: bool,
}

#[derive(Default)]
struct Named {
    header: bool,
    name: TextEdit,
    value: SecretInput,
}

impl Answers {
    fn read<R>(&self, credential: &Credential, read: impl FnOnce(&str) -> R) -> R {
        if let Some(edit) = self.plain.get(credential) {
            read(edit.text.trim())
        } else if let Some(secret) = self.secret.get(credential) {
            secret.expose_secret(|text| read(text.trim()))
        } else {
            read("")
        }
    }

    fn is_blank(&self, credential: &Credential) -> bool {
        self.read(credential, str::is_empty)
    }

    pub fn for_server(&self, server: &Server) -> Result<Credentials, String> {
        let mut credentials = Credentials::default();
        for credential in asked(&server.missing, self.by_token) {
            let blank = self.is_blank(&credential);
            let stored = server.credentials.contains(&credential);
            if blank && !stored && credential != Credential::ClientSecret {
                return Err(key(&credential));
            }
            if !blank || stored {
                self.read(&credential, |text| {
                    give(&mut credentials, &credential, text)
                });
            }
        }
        Ok(credentials)
    }

    pub fn for_new_server(&self) -> Result<Credentials, String> {
        let mut credentials = Credentials::default();
        for credential in OPTIONAL.iter().filter(|x| !self.is_blank(x)) {
            self.read(credential, |text| give(&mut credentials, credential, text));
        }
        let mut names = BTreeSet::new();
        for (at, named) in &self.named {
            let (name, value) = (named.name.text.trim(), &named.value);
            let is_valueless = value.expose_secret(|text| text.trim().is_empty());
            if name.is_empty() && is_valueless {
                continue;
            }
            let credential = named.credential(name);
            if name.is_empty() || !names.insert(credential.clone()) {
                return Err(name_key(*at));
            }
            if is_valueless {
                return Err(value_key(*at));
            }
            value.expose_secret(|text| give(&mut credentials, &credential, text.trim()));
        }
        Ok(credentials)
    }
}

impl Named {
    fn credential(&self, name: &str) -> Credential {
        if self.header {
            Credential::Header(name.into())
        } else {
            Credential::Variable(name.into())
        }
    }
}

fn give(credentials: &mut Credentials, credential: &Credential, text: &str) {
    match credential {
        Credential::ClientId => credentials.client_id = Some(text.into()),
        Credential::ClientSecret => credentials.client_secret = Some(Secret::new(text)),
        Credential::Token => credentials.token = Some(Secret::new(text)),
        Credential::Header(name) => {
            credentials.headers.insert(name.clone(), Secret::new(text));
        }
        Credential::Variable(name) => {
            credentials
                .variables
                .insert(name.clone(), Secret::new(text));
        }
        Credential::Scopes => {
            let scopes = text.split([' ', ',']).filter(|scope| !scope.is_empty());
            credentials.scopes = Some(scopes.map(Into::into).collect());
        }
    }
}

fn offers_token(missing: &[Credential]) -> bool {
    let needs = |credential| missing.contains(&credential);
    needs(Credential::ClientId) && needs(Credential::ClientSecret) && !needs(Credential::Token)
}

fn asked(missing: &[Credential], by_token: bool) -> Vec<Credential> {
    if !by_token || !offers_token(missing) {
        return missing.to_vec();
    }
    let rest = missing
        .iter()
        .filter(|x| !matches!(x, Credential::ClientId | Credential::ClientSecret));
    [Credential::Token].iter().chain(rest).cloned().collect()
}

pub fn was_refused(server: &Server) -> bool {
    server
        .missing
        .iter()
        .any(|x| server.credentials.contains(x))
}

pub fn are_needed(server: &Server) -> bool {
    let is_optional = |x: &&Credential| **x == Credential::ClientSecret;
    let required = server.missing.iter().any(|x| !is_optional(&x));
    !server.connected && (required || was_refused(server))
}

fn key(credential: &Credential) -> String {
    match credential {
        Credential::ClientId => "credential-client-id".into(),
        Credential::ClientSecret => "credential-client-secret".into(),
        Credential::Token => "credential-token".into(),
        Credential::Scopes => "credential-scopes".into(),
        Credential::Header(name) => format!("credential-header-{name}"),
        Credential::Variable(name) => format!("credential-variable-{name}"),
    }
}

fn name_key(at: usize) -> String {
    format!("credential-name-{at}")
}

fn value_key(at: usize) -> String {
    format!("credential-value-{at}")
}

fn input(s: &AppState, t: &Tokens, credential: &Credential, submit: Submit) -> El {
    let answers = &s.settings.answers;
    let (key, label) = (key(credential), texts::credential(t.lang, credential));
    let id = credential.clone();
    let input = if matches!(credential, Credential::ClientId | Credential::Scopes) {
        let empty = TextEdit::default();
        let edit = answers.plain.get(credential).unwrap_or(&empty);
        let hint = match credential {
            Credential::Scopes => texts::SCOPES_HINT.get(t.lang),
            _ => "",
        };
        text_field(
            t,
            &key,
            edit,
            &label,
            hint,
            true,
            move |s: &mut AppState| s.settings.answers.plain.entry(id.clone()).or_default(),
        )
    } else {
        let empty = SecretInput::default();
        let secret = answers.secret.get(credential).unwrap_or(&empty);
        secret_field(t, &key, secret, &label, move |s: &mut AppState| {
            s.settings.answers.secret.entry(id.clone()).or_default()
        })
    };
    field(t, &label, input.on_submit(submit))
}

fn fields(s: &AppState, t: &Tokens, credentials: &[Credential], submit: Submit) -> El {
    let is_named = |x: &Credential| matches!(x, Credential::Header(_) | Credential::Variable(_));
    let per_line = if credentials.iter().any(is_named) {
        1
    } else {
        2
    };
    let input = |x| input(s, t, x, submit);
    col().gap(8.0).children(
        credentials
            .chunks(per_line)
            .map(|x| columns(x.iter().map(input).collect())),
    )
}

fn columns(fields: Vec<El>) -> El {
    col()
        .grid_columns(&[GridTrack::new(0.0, 1.0); 2][..fields.len()])
        .gaps(8.0, 8.0)
        .children(fields)
}

pub fn ask(s: &AppState, t: &Tokens, server: &Server, submit: Submit, cancel: Submit) -> El {
    let by_token = s.settings.answers.by_token;
    let why = if was_refused(server) {
        help(texts::REFUSED.get(t.lang), t).color(t.red)
    } else {
        help(texts::NEEDS.get(t.lang), t)
    };
    let other = if by_token {
        texts::USE_CLIENT
    } else {
        texts::USE_TOKEN
    };
    let other = offers_token(&server.missing).then(|| {
        LinkButton::new("credentials-other", other.get(t.lang))
            .size(ButtonSize::Xs)
            .build(t)
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                s.settings.answers = Answers {
                    by_token: !by_token,
                    ..Answers::default()
                };
                let first = if by_token {
                    Credential::ClientId
                } else {
                    Credential::Token
                };
                tx.focus(key(&first), true);
            })
    });
    let asked = asked(&server.missing, by_token);
    let first = asked.first().map(key);
    let form = format!("credentials-{}", server.id);
    col()
        .key(form.clone())
        .role("form")
        .label(texts::details_of(t.lang, &server.name))
        .gap(10.0)
        .on_mount(move |_: &mut AppState, tx: &mut Tx| {
            tx.scroll_into_view(&form);
            if let Some(first) = &first {
                tx.focus(first, true);
            }
        })
        .child(why)
        .child(fields(s, t, &asked, submit))
        .child(
            row()
                .center_y()
                .gap(8.0)
                .children(other)
                .child(spacer())
                .child(
                    Button::new("credentials-cancel", texts::CANCEL.get(t.lang))
                        .kind(ButtonKind::Secondary)
                        .size(ButtonSize::Xs)
                        .build(t)
                        .on_press(cancel),
                )
                .child(
                    Button::new("credentials-submit", texts::CONNECT.get(t.lang))
                        .size(ButtonSize::Xs)
                        .build(t)
                        .on_press(submit),
                ),
        )
}

fn named(s: &AppState, t: &Tokens, at: usize, submit: Submit) -> El {
    let named = &s.settings.answers.named[&at];
    let name = if named.header {
        texts::HEADER_NAME
    } else {
        texts::VARIABLE_NAME
    };
    let (name, value) = (name.get(t.lang), texts::VALUE.get(t.lang));
    let name_input = text_field(
        t,
        &name_key(at),
        &named.name,
        name,
        "",
        true,
        move |s: &mut AppState| &mut s.settings.answers.named.entry(at).or_default().name,
    );
    let value_input = secret_field(
        t,
        &value_key(at),
        &named.value,
        value,
        move |s: &mut AppState| &mut s.settings.answers.named.entry(at).or_default().value,
    );
    columns(vec![
        field(t, name, name_input.on_submit(submit)),
        field(t, value, value_input.on_submit(submit)),
    ])
}

pub fn optional(s: &AppState, t: &Tokens, submit: Submit) -> El {
    let add = |key: &str, label: &str, header: bool| {
        LinkButton::new(key, label)
            .kind(LinkKind::Secondary)
            .size(ButtonSize::Xs)
            .build(t)
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                let named = &mut s.settings.answers.named;
                let at = named.len();
                named.entry(at).or_default().header = header;
                tx.focus(name_key(at), true);
            })
    };
    let rows = s.settings.answers.named.keys();
    col()
        .key("server-credentials")
        .gap(8.0)
        .child(help(texts::OPTIONAL_DETAILS.get(t.lang), t))
        .child(fields(s, t, &OPTIONAL, submit))
        .children(rows.map(|at| named(s, t, *at, submit)))
        .child(
            row()
                .gap(12.0)
                .child(add(
                    "credential-add-variable",
                    texts::ADD_VARIABLE.get(t.lang),
                    false,
                ))
                .child(add(
                    "credential-add-header",
                    texts::ADD_HEADER.get(t.lang),
                    true,
                )),
        )
}
