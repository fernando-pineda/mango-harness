use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::uri::Authority;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{MethodRouter, post};
use mh_core::{Hub, now_ms};
use mh_protocol::{Event, UnixMs, settings};
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;
use tokio::time::Instant;

use crate::{App, auth};

const CODE_LIFETIME: Duration = Duration::from_secs(10 * 60);
const MISS_WINDOW: Duration = Duration::from_secs(60);
const MAX_MISSES: usize = 10;
const MAX_NAME: usize = 64;
const MAX_BODY: usize = 4 << 10;

#[derive(Default)]
pub struct Codes(Mutex<Desk>);

#[derive(Default)]
struct Desk {
    open: Vec<Code>,
    misses: Vec<Instant>,
}

struct Code {
    text: String,
    deadline: Instant,
    expires_at: UnixMs,
}

impl Code {
    fn is_open(&self) -> bool {
        self.deadline > Instant::now() && self.expires_at > now_ms()
    }

    fn matches(&self, given: &str) -> bool {
        self.text.as_bytes().ct_eq(given.as_bytes()).into()
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Refusal {
    UnknownCode,
    TooManyMisses,
}

pub struct Link {
    pub url: String,
    pub expires_at: UnixMs,
}

#[derive(Deserialize)]
struct PairRequest {
    code: String,
    name: String,
}

#[derive(Serialize)]
struct Paired {
    token: String,
    device_id: String,
}

impl Codes {
    pub fn issue(&self, base_url: &str) -> anyhow::Result<Link> {
        let code = auth::random_hex::<16>()?;
        let expires_at = now_ms() + CODE_LIFETIME.as_millis() as UnixMs;
        let mut desk = self.0.lock().expect("no code panics with the codes");
        desk.open.retain(Code::is_open);
        desk.open.push(Code {
            text: code.clone(),
            deadline: Instant::now() + CODE_LIFETIME,
            expires_at,
        });
        let address: String = form_urlencoded::byte_serialize(base_url.as_bytes()).collect();
        Ok(Link {
            url: format!("mangoharness://connect?url={address}&code={code}"),
            expires_at,
        })
    }

    fn redeem(&self, given: &str) -> Result<(), Refusal> {
        let now = Instant::now();
        let mut desk = self.0.lock().expect("no code panics with the codes");
        desk.open.retain(Code::is_open);
        let open = desk.open.len();
        desk.open.retain(|code| !code.matches(given));
        if desk.open.len() < open {
            return Ok(());
        }
        desk.misses.retain(|miss| now - *miss < MISS_WINDOW);
        if desk.misses.len() >= MAX_MISSES {
            return Err(Refusal::TooManyMisses);
        }
        desk.misses.push(now);
        Err(Refusal::UnknownCode)
    }
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        match self {
            Self::UnknownCode => (
                StatusCode::FORBIDDEN,
                "El código venció o ya se usó. Genera otro en la computadora.",
            )
                .into_response(),
            Self::TooManyMisses => (
                StatusCode::TOO_MANY_REQUESTS,
                "Demasiados códigos equivocados. Espera un minuto.",
            )
                .into_response(),
        }
    }
}

pub fn route() -> MethodRouter<Arc<App>> {
    post(pair).layer(DefaultBodyLimit::max(MAX_BODY))
}

async fn pair(
    State(app): State<Arc<App>>,
    request: Result<Json<PairRequest>, JsonRejection>,
) -> Response {
    let request = match request {
        Ok(Json(request)) => request,
        Err(rejection) => {
            let status = rejection.status();
            return (status, "La solicitud para vincular no es válida.").into_response();
        }
    };
    let name: String = request.name.trim().chars().take(MAX_NAME).collect();
    if name.is_empty() {
        return (StatusCode::BAD_REQUEST, "Falta el nombre del teléfono.").into_response();
    }
    if let Err(refusal) = app.codes.redeem(&request.code) {
        return refusal.into_response();
    }
    match admit(&app, name) {
        Ok(paired) => ([(header::CACHE_CONTROL, "no-store")], Json(paired)).into_response(),
        Err(error) => {
            tracing::error!(%error, "cannot pair a device");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

fn admit(app: &App, name: String) -> anyhow::Result<Paired> {
    let token = auth::random_hex::<32>()?;
    let device_id = auth::random_hex::<8>()?;
    app.store
        .add_device_token(&auth::token_hash(&token), &device_id)?;
    app.hub.emit(Event::Settings(settings::Event::DevicePaired(
        settings::Device {
            id: device_id.clone(),
            name,
            paired_at: now_ms(),
        },
    )));
    if let Some(reason) = app.store.failure() {
        anyhow::bail!(reason);
    }
    Ok(Paired { token, device_id })
}

pub fn reachable_url(
    public_url: Option<&str>,
    asked_through: Option<&str>,
    listening: &[SocketAddr],
) -> Option<String> {
    if let Some(url) = public_url {
        return Some(url.trim_end_matches('/').into());
    }
    asked_through
        .map(str::to_string)
        .into_iter()
        .chain(listening.iter().map(ToString::to_string))
        .find(|host| is_remote(host))
        .map(|host| format!("http://{host}"))
}

fn is_remote(host: &str) -> bool {
    let Ok(authority) = host.parse::<Authority>() else {
        return false;
    };
    let name = authority.host();
    match name.trim_matches(['[', ']']).parse::<IpAddr>() {
        Ok(ip) => !ip.is_loopback() && !ip.is_unspecified(),
        Err(_) => !name.eq_ignore_ascii_case("localhost"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_phone_gets_an_address_it_can_reach() {
        let local: SocketAddr = "127.0.0.1:4870".parse().unwrap();
        let any: SocketAddr = "0.0.0.0:4870".parse().unwrap();
        let tailnet: SocketAddr = "100.64.0.7:4870".parse().unwrap();
        let reach = |public, host, bind: &[SocketAddr]| reachable_url(public, host, bind);
        let direct = Some("http://100.64.0.7:4870".to_string());

        assert_eq!(reach(None, Some("127.0.0.1:4870"), &[local]), None);
        assert_eq!(reach(None, Some("localhost:4870"), &[local, any]), None);
        assert_eq!(reach(None, Some("[::1]:4870"), &[local]), None);
        assert_eq!(reach(None, Some("0.0.0.0:4870"), &[any]), None);
        assert_eq!(
            reach(None, Some("localhost:4870"), &[local, tailnet]),
            direct
        );
        assert_eq!(reach(None, Some("100.64.0.7:4870"), &[any]), direct);
        assert_eq!(
            reach(None, Some("dev-server:4870"), &[any]),
            Some("http://dev-server:4870".into())
        );
        assert_eq!(
            reach(
                Some("https://mango.ts.net/"),
                Some("127.0.0.1:4870"),
                &[any]
            ),
            Some("https://mango.ts.net".into())
        );
    }

    #[test]
    fn a_link_escapes_the_address_and_its_code_works_once() {
        let codes = Codes::default();
        let link = codes.issue("http://100.64.0.7:4870").unwrap();
        let prefix = "mangoharness://connect?url=http%3A%2F%2F100.64.0.7%3A4870&code=";
        let code = link.url.strip_prefix(prefix).unwrap();
        assert_eq!(code.len(), 32);
        assert_eq!(codes.redeem("something else"), Err(Refusal::UnknownCode));
        assert_eq!(codes.redeem(code), Ok(()));
        assert_eq!(codes.redeem(code), Err(Refusal::UnknownCode));
    }

    #[tokio::test(start_paused = true)]
    async fn guessing_is_limited_but_never_blocks_a_valid_code() {
        let codes = Codes::default();
        let link = codes.issue("http://100.64.0.7:4870").unwrap();
        let (_, code) = link.url.split_once("&code=").unwrap();
        for _ in 0..MAX_MISSES {
            assert_eq!(codes.redeem("guess"), Err(Refusal::UnknownCode));
        }
        assert_eq!(codes.redeem("guess"), Err(Refusal::TooManyMisses));
        assert_eq!(codes.redeem(code), Ok(()));
        tokio::time::advance(MISS_WINDOW).await;
        assert_eq!(codes.redeem("guess"), Err(Refusal::UnknownCode));
    }

    #[tokio::test(start_paused = true)]
    async fn an_unused_code_expires() {
        let codes = Codes::default();
        let link = codes.issue("http://100.64.0.7:4870").unwrap();
        let (_, code) = link.url.split_once("&code=").unwrap();
        tokio::time::advance(CODE_LIFETIME).await;
        assert_eq!(codes.redeem(code), Err(Refusal::UnknownCode));
    }
}
