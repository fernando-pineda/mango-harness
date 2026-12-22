use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::body::Bytes;
use axum::http::{HeaderValue, StatusCode, header};
use mh_protocol::connectors::Secret;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::{Mutex, MutexGuard};
use url::form_urlencoded;

use crate::Inner;
use crate::redact::in_account;
use crate::relay::{Route, TOKEN_ENDPOINT};

const TIMEOUT: Duration = Duration::from_secs(15);
const FORM: &str = "application/x-www-form-urlencoded";
const PASSING: [&str; 2] = ["temporarily_unavailable", "server_error"];
const REFUSALS: [&str; 8] = [
    "invalid",
    "unauthorized",
    "denied",
    "expired",
    "revoked",
    "inactive",
    "bad",
    "incorrect",
];

pub type Form = Vec<(String, String)>;

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Session {
    client_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    client_secret: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    resource: Option<String>,
    access_token: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    refresh_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    expires_at: Option<u64>,
}

#[derive(Default)]
pub struct Slot {
    pub issued_secret: Option<String>,
    pub session: Option<Session>,
    refusal: Refusal,
    unsaved: bool,
}

#[derive(Default)]
pub struct Renewals {
    pub slot: Mutex<Slot>,
    failures: AtomicU64,
}

impl Renewals {
    async fn turn(&self) -> Option<MutexGuard<'_, Slot>> {
        let failures = self.failures.load(Ordering::Relaxed);
        let slot = self.slot.lock().await;
        (self.failures.load(Ordering::Relaxed) == failures).then_some(slot)
    }
}

impl From<Option<Session>> for Renewals {
    fn from(session: Option<Session>) -> Self {
        let slot = Slot {
            session,
            ..Slot::default()
        };
        Self {
            slot: Mutex::new(slot),
            ..Self::default()
        }
    }
}

#[derive(Deserialize)]
struct Issued {
    access_token: String,
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Value,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Refusal {
    #[default]
    Login,
    Client,
    Typed,
}

pub struct Signature {
    pub bearer: HeaderValue,
    pub secrets: Vec<Vec<u8>>,
}

pub enum Current {
    Valid(Signature),
    Ended(Refusal),
    Unavailable,
}

impl Session {
    pub fn start(form: &Form, issued_secret: Option<String>, reply: &[u8]) -> Option<Self> {
        let sent = |name: &str| {
            let (_, value) = form.iter().find(|(field, _)| field == name)?;
            Some(value.clone())
        };
        let client = Self {
            client_id: sent("client_id")?,
            client_secret: issued_secret,
            resource: sent("resource"),
            ..Self::default()
        };
        client.renewed(reply)
    }

    fn renewed(&self, reply: &[u8]) -> Option<Self> {
        let issued: Issued = serde_json::from_slice(reply).ok()?;
        let refresh_token = issued.refresh_token.filter(|token| !token.is_empty());
        let lifetime = issued.expires_in.as_u64();
        let session = Self {
            access_token: issued.access_token,
            refresh_token: refresh_token.or_else(|| self.refresh_token.clone()),
            expires_at: lifetime.map(|seconds| now().saturating_add(seconds)),
            ..self.clone()
        };
        (!session.access_token.is_empty() && session.bearer().is_some()).then_some(session)
    }

    fn bearer(&self) -> Option<HeaderValue> {
        let mut bearer = HeaderValue::try_from(format!("Bearer {}", self.access_token)).ok()?;
        bearer.set_sensitive(true);
        Some(bearer)
    }

    fn signature(&self, route: &Route) -> Option<Signature> {
        let own_secret = route.client_secret.as_ref().map(Secret::expose);
        let secret = own_secret.or(self.client_secret.as_deref());
        let client = in_account(
            self.client_id.as_bytes(),
            secret.unwrap_or_default().as_bytes(),
        );
        let tokens = [Some(&self.access_token), self.refresh_token.as_ref()];
        let tokens = tokens
            .into_iter()
            .flatten()
            .map(|token| token.clone().into());
        Some(Signature {
            bearer: self.bearer()?,
            secrets: tokens.chain(client).collect(),
        })
    }

    fn is_expired(&self) -> bool {
        self.expires_at.is_some_and(|expires| expires <= now())
    }

    fn renewal(&self) -> Option<Form> {
        let fields = [
            ("grant_type", Some("refresh_token")),
            ("refresh_token", Some(self.refresh_token.as_deref()?)),
            ("client_id", Some(&self.client_id)),
            ("resource", self.resource.as_deref()),
        ];
        let sent = fields
            .into_iter()
            .filter_map(|(name, value)| Some((name, value?)));
        Some(
            sent.map(|(name, value)| (name.into(), value.into()))
                .collect(),
        )
    }
}

fn now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.unwrap_or_default().as_secs()
}

pub fn error_code(reply: &[u8]) -> Option<String> {
    let reply: Value = serde_json::from_slice(reply).ok()?;
    let code = reply.get("error")?.as_str()?;
    let is_plain = |c: char| c.is_ascii_lowercase() || c == '_';
    (!code.is_empty() && code.chars().all(is_plain)).then(|| code.to_owned())
}

pub fn refusal(status: StatusCode, reply: &[u8]) -> Option<Refusal> {
    let code = error_code(reply).unwrap_or_default();
    let is_refused = match status {
        StatusCode::BAD_REQUEST | StatusCode::UNAUTHORIZED => !PASSING.contains(&code.as_str()),
        _ if status.is_success() || status == StatusCode::FORBIDDEN => {
            REFUSALS.iter().any(|word| code.contains(word))
        }
        _ => false,
    };
    let is_about_client = code.contains("client") && code != "unauthorized_client";
    is_refused.then_some(if is_about_client {
        Refusal::Client
    } else {
        Refusal::Login
    })
}

pub fn encoded(form: &Form, client_secret: Option<&str>) -> Bytes {
    let mut encoded = form_urlencoded::Serializer::new(String::new());
    encoded.extend_pairs(form);
    encoded.extend_pairs(client_secret.map(|secret| ("client_secret", secret)));
    encoded.finish().into()
}

pub async fn ask(
    vendors: &Client,
    endpoint: &str,
    content_type: &'static str,
    body: Bytes,
) -> Result<(StatusCode, Bytes), reqwest::Error> {
    let request = vendors
        .post(endpoint)
        .timeout(TIMEOUT)
        .header(header::ACCEPT, "application/json")
        .header(header::CONTENT_TYPE, content_type)
        .body(body);
    let response = request.send().await?;
    Ok((response.status(), response.bytes().await?))
}

pub async fn ask_for_token(
    vendors: &Client,
    route: &Route,
    form: &Form,
    issued_secret: Option<&str>,
) -> Result<(StatusCode, Bytes), String> {
    let login = route.login.as_ref();
    let endpoint = login.and_then(|login| login.endpoint(TOKEN_ENDPOINT));
    let endpoint = endpoint.ok_or("the vendor has no token endpoint")?;
    let own_secret = route.client_secret.as_ref().map(Secret::expose);
    let body = encoded(form, own_secret.or(issued_secret));
    let answer = ask(vendors, endpoint, FORM, body).await;
    answer.map_err(|e| e.without_url().to_string())
}

pub async fn current(
    inner: &Arc<Inner>,
    server: &str,
    route: &Route,
    refused: Option<&HeaderValue>,
) -> Current {
    let (server, route, refused) = (server.to_owned(), route.clone(), refused.cloned());
    let owned = inner.clone();
    let renewal =
        inner.in_background(async move { renew(&owned, &server, &route, refused.as_ref()).await });
    renewal.await.unwrap_or(Current::Unavailable)
}

async fn renew(
    inner: &Inner,
    server: &str,
    route: &Route,
    refused: Option<&HeaderValue>,
) -> Current {
    let turn = route.renewals.turn().await;
    let Some(mut slot) = turn.filter(|_| !*inner.stopping.borrow()) else {
        return Current::Unavailable;
    };
    let signature = slot.session.as_ref().and_then(|s| s.signature(route));
    let (Some(session), Some(signature)) = (slot.session.clone(), signature) else {
        return Current::Ended(slot.refusal);
    };
    if slot.unsaved {
        slot.unsaved = inner.save_login(server, route, &session).is_err();
    }
    let is_refused = refused == Some(&signature.bearer);
    if !is_refused && !session.is_expired() {
        return Current::Valid(signature);
    }
    let Some(form) = session.renewal() else {
        return if is_refused {
            slot.session = None;
            Current::Ended(Refusal::Login)
        } else {
            Current::Valid(signature)
        };
    };
    let unavailable = |reason: &str| {
        route.renewals.failures.fetch_add(1, Ordering::Relaxed);
        tracing::warn!("{server}: its login could not be renewed: {reason}");
        Current::Unavailable
    };
    if slot.unsaved {
        return unavailable("the last one is not saved");
    }
    let issued_secret = session.client_secret.as_deref();
    let (status, reply) = match ask_for_token(&inner.vendors, route, &form, issued_secret).await {
        Ok(answer) => answer,
        Err(reason) => return unavailable(&reason),
    };
    let renewed = session.renewed(&reply).filter(|_| status.is_success());
    if let Some((renewed, signature)) = renewed.and_then(|r| Some((r.clone(), r.signature(route)?)))
    {
        slot.unsaved = inner.save_login(server, route, &renewed).is_err();
        slot.session = Some(renewed);
        return Current::Valid(signature);
    }
    let reason = format!("{status} {}", error_code(&reply).unwrap_or_default());
    let Some(refusal) = refusal(status, &reply) else {
        return unavailable(&reason);
    };
    tracing::warn!("{server}: the vendor ended its login: {reason}");
    slot.session = None;
    slot.refusal = refusal;
    Current::Ended(refusal)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_answer_about_the_login_or_its_client_ends_it() {
        let (login, client) = (Some(Refusal::Login), Some(Refusal::Client));
        for (status, code, expected) in [
            (400, "invalid_grant", login),
            (401, "", login),
            (200, "token_revoked", login),
            (200, "bad_refresh_token", login),
            (401, "invalid_client", client),
            (403, "invalid_grant", login),
            (403, "unauthorized_client", login),
            (200, "account_inactive", login),
            (400, "unsupported_grant_type", login),
            (400, "interaction_required", login),
            (401, "deleted_client", client),
            (200, "bad_client_secret", client),
            (200, "incorrect_client_credentials", client),
            (400, "temporarily_unavailable", None),
            (400, "server_error", None),
            (200, "internal_error", None),
            (200, "", None),
            (403, "", None),
            (429, "invalid_rate", None),
            (503, "invalid_grant", None),
        ] {
            let reply = serde_json::json!({ "error": code }).to_string();
            let status = StatusCode::from_u16(status).unwrap();
            assert_eq!(
                refusal(status, reply.as_bytes()),
                expected,
                "{status} {code}"
            );
        }
        assert_eq!(error_code(br#"{"error":"bad token xoxe-1"}"#), None);
        assert_eq!(refusal(StatusCode::BAD_REQUEST, b"<html>"), login);
        assert_eq!(refusal(StatusCode::BAD_GATEWAY, b"<html>"), None);
    }

    #[tokio::test]
    async fn whoever_waits_for_a_renewal_learns_that_it_failed() {
        let renewals = Renewals::default();
        let slot = renewals.turn().await.unwrap();
        let waits = renewals.turn();
        tokio::pin!(waits);
        tokio::select! {
            biased;
            _ = &mut waits => panic!("two turns at once"),
            () = std::future::ready(()) => {}
        }
        renewals.failures.fetch_add(1, Ordering::Relaxed);
        drop(slot);
        assert!(waits.await.is_none());
        assert!(renewals.turn().await.is_some());
    }

    #[test]
    fn a_renewal_keeps_what_the_vendor_does_not_repeat() {
        let form = [("client_id", "c"), ("code", "x"), ("resource", "r")];
        let form: Form = form.map(|(name, value)| (name.into(), value.into())).into();
        let first = br#"{"access_token":"a1","refresh_token":"r1","expires_in":0}"#;
        let first = Session::start(&form, Some("s".into()), first).unwrap();
        assert!(first.is_expired());

        let second = first.renewed(br#"{"access_token":"a2"}"#).unwrap();
        assert!(!second.is_expired());
        assert_eq!(second.client_secret.as_deref(), Some("s"));
        let sent = encoded(&second.renewal().unwrap(), Some("s"));
        let expected =
            "grant_type=refresh_token&refresh_token=r1&client_id=c&resource=r&client_secret=s";
        assert_eq!(sent, expected);

        for unusable in ["{}", r#"{"access_token":""}"#, r#"{"access_token":"a\nb"}"#] {
            assert!(first.renewed(unusable.as_bytes()).is_none(), "{unusable}");
        }
    }
}
