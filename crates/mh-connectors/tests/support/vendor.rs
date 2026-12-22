use std::io;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{any, get, post};
use axum::{Json, Router};
use futures_util::stream::{iter, once};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::{Barrier, Notify};

const ISSUED: &str = "issued-marker";

pub const OAUTH: Options = Options {
    registers_clients: true,
    discoverable: true,
    lists_openly: false,
    renews: false,
    client_secret: None,
    wants: None,
};
pub const OWN_CLIENT: Options = Options {
    registers_clients: false,
    renews: true,
    client_secret: Some("client-marker"),
    ..OAUTH
};

pub const fn wanting(name: &'static str, value: &'static str) -> Options {
    Options {
        wants: Some((name, value)),
        discoverable: false,
        ..OAUTH
    }
}

#[derive(Clone, Copy, Default)]
pub struct Options {
    pub registers_clients: bool,
    pub discoverable: bool,
    pub lists_openly: bool,
    pub renews: bool,
    pub client_secret: Option<&'static str>,
    pub wants: Option<(&'static str, &'static str)>,
}

#[derive(Clone)]
struct Vendor {
    base: String,
    options: Options,
    down: Arc<AtomicBool>,
    logins: Arc<Mutex<Logins>>,
    calls: Arc<Mutex<Vec<String>>>,
    exchange_started: Arc<Notify>,
    exchange_allowed: Arc<Notify>,
}

#[derive(Default)]
pub struct Logins {
    issued: u32,
    expired: u32,
    revoked: bool,
    pub renewals: u32,
    pub renews_slowly: bool,
    pub answers_renewals_with: Option<(u16, &'static str)>,
    pub refuses_calls: bool,
    pub refused_calls: u32,
    pub lists_no_more: bool,
    pub refuses_together: Option<Arc<Barrier>>,
    pub fails_after_refusing: bool,
    pub answers_slowly: bool,
    pub echoes: Option<u16>,
    pub always_compresses: bool,
    pub cuts_renewals: bool,
    pub limits_pages: bool,
    pub refuses_registrations: Option<u16>,
}

pub struct Remote {
    pub url: String,
    pub down: Arc<AtomicBool>,
    logins: Arc<Mutex<Logins>>,
    pub calls: Arc<Mutex<Vec<String>>>,
    pub exchange_started: Arc<Notify>,
    pub exchange_allowed: Arc<Notify>,
}

impl Remote {
    pub fn logins(&self) -> MutexGuard<'_, Logins> {
        self.logins.lock().unwrap()
    }

    pub fn expire(&self) {
        let mut logins = self.logins();
        logins.expired = logins.issued;
    }

    pub fn issue(&self) -> String {
        let mut logins = self.logins();
        logins.issued += 1;
        format!("access-marker-{}", logins.issued)
    }

    pub fn revoke(&self) {
        self.logins().revoked = true;
    }

    pub fn accept_logins(&self) {
        let mut logins = self.logins();
        logins.revoked = false;
        logins.answers_renewals_with = None;
    }
}

pub async fn start(options: Options) -> Remote {
    let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
        .await
        .unwrap();
    let vendor = Vendor {
        base: format!("http://{}", listener.local_addr().unwrap()),
        options,
        down: Arc::default(),
        logins: Arc::default(),
        calls: Arc::default(),
        exchange_started: Arc::default(),
        exchange_allowed: Arc::default(),
    };
    let remote = Remote {
        url: format!("{}/mcp", vendor.base),
        down: vendor.down.clone(),
        logins: vendor.logins.clone(),
        calls: vendor.calls.clone(),
        exchange_started: vendor.exchange_started.clone(),
        exchange_allowed: vendor.exchange_allowed.clone(),
    };
    let mut router = Router::new().route("/mcp", post(mcp));
    if options.wants.is_none() {
        router = router
            .route("/.well-known/oauth-protected-resource", get(resource))
            .route("/.well-known/oauth-authorization-server", get(metadata))
            .route("/clients", post(register))
            .route("/token", post(token));
    }
    if options.discoverable {
        router = router.route("/.well-known/oauth-protected-resource/mcp", get(resource));
    }
    let router = router.with_state(vendor);
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    remote
}

pub async fn moved_to(url: &str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let moved = format!("http://{}/mcp", listener.local_addr().unwrap());
    let elsewhere = Redirect::temporary(url);
    let router = Router::new().fallback(any(async move || elsewhere));
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    moved
}

fn compressed(headers: &HeaderMap) -> Option<Response> {
    let gzip = ([(header::CONTENT_ENCODING, "gzip")], [0x1f, 0x8b]);
    let accepted = headers.get(header::ACCEPT_ENCODING);
    let accepted = accepted.is_some_and(|encoding| encoding != "identity");
    accepted.then(|| gzip.into_response())
}

async fn resource(State(vendor): State<Vendor>) -> Response {
    if vendor.logins.lock().unwrap().limits_pages {
        return StatusCode::TOO_MANY_REQUESTS.into_response();
    }
    let base = &vendor.base;
    let resource = json!({ "resource": format!("{base}/mcp"), "authorization_servers": [base] });
    Json(resource).into_response()
}

async fn metadata(State(vendor): State<Vendor>) -> Json<Value> {
    let base = &vendor.base;
    let mut metadata = json!({
        "issuer": base,
        "authorization_endpoint": format!("{base}/authorize"),
        "token_endpoint": format!("{base}/token"),
        "response_types_supported": ["code"],
        "code_challenge_methods_supported": ["S256"],
    });
    if vendor.options.registers_clients {
        metadata["registration_endpoint"] = json!(format!("{base}/clients"));
    }
    Json(metadata)
}

async fn register(State(vendor): State<Vendor>, headers: HeaderMap) -> Response {
    if let Some(response) = compressed(&headers) {
        return response;
    }
    if let Some(status) = vendor.logins.lock().unwrap().refuses_registrations {
        let status = StatusCode::from_u16(status).unwrap();
        return (status, Json(json!({ "error": "slow_down" }))).into_response();
    }
    let client = json!({ "client_id": "registered", "client_secret": ISSUED });
    (StatusCode::CREATED, Json(client)).into_response()
}

async fn token(State(vendor): State<Vendor>, headers: HeaderMap, body: String) -> Response {
    if vendor.down.load(Ordering::Relaxed) {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    if let Some(response) = compressed(&headers) {
        return response;
    }
    let has = |field: &str| body.split('&').any(|given| given == field);
    let secret = vendor.options.client_secret.unwrap_or(ISSUED);
    let signed = has(&format!("client_secret={secret}")) && body.matches("secret=").count() == 1;
    if !signed {
        return Json(json!({ "ok": false, "error": "bad_client_secret" })).into_response();
    }
    if has("code=broken") {
        return Json(json!({ "ok": false, "error": "internal_error" })).into_response();
    }
    let renews = has("grant_type=refresh_token");
    let slow = body.contains("code=granted-slowly")
        || (renews && vendor.logins.lock().unwrap().renews_slowly);
    if slow {
        vendor.exchange_started.notify_one();
        vendor.exchange_allowed.notified().await;
    }
    let mut logins = vendor.logins.lock().unwrap();
    if renews && logins.cuts_renewals {
        let cut = once(async { Err::<Bytes, _>(io::Error::other("cut")) });
        return Body::from_stream(cut).into_response();
    }
    let last = format!("refresh_token=refresh-marker-{}", logins.issued);
    let own = body
        .to_lowercase()
        .contains("grant_type=client_credentials");
    if let Some((status, code)) = logins.answers_renewals_with.filter(|_| renews) {
        let status = StatusCode::from_u16(status).unwrap();
        let refused = json!({ "error": code, "error_description": body });
        return (status, Json(refused)).into_response();
    }
    if !(body.contains("code=granted") || own || (has(&last) && !logins.revoked)) {
        let refused = json!({ "error": "invalid_grant", "error_description": body });
        return (StatusCode::BAD_REQUEST, Json(refused)).into_response();
    }
    logins.issued += 1;
    let issued = logins.issued;
    let mut reply = json!({
        "access_token": format!("access-marker-{issued}"),
        "token_type": "Bearer",
        "expires_in": 3600
    });
    if vendor.options.renews {
        reply["refresh_token"] = json!(format!("refresh-marker-{issued}"));
        if renews {
            logins.renewals += 1;
        } else {
            reply["expires_in"] = json!(0);
            logins.expired = issued;
        }
    }
    Json(reply).into_response()
}

impl Vendor {
    fn accepts(&self, method: &str, headers: &HeaderMap) -> bool {
        let mut logins = self.logins.lock().unwrap();
        if method == "tools/call" && logins.refuses_calls {
            logins.refused_calls += 1;
            return false;
        }
        let given = |name: &str| headers.get(name).and_then(|value| value.to_str().ok());
        let accepted = match self.options.wants {
            Some((name, value)) => given(name) == Some(value),
            None => given("authorization")
                .and_then(|bearer| bearer.strip_prefix("Bearer access-marker-")?.parse().ok())
                .is_some_and(|token: u32| token > logins.expired && token <= logins.issued),
        };
        accepted && !logins.revoked
    }
}

fn echo(vendor: &Vendor, status: u16, uri: &Uri, headers: &HeaderMap, id: &Value) -> Response {
    let sent = ["authorization", "x-api-key"].map(|name| headers.get(name));
    let sent = sent.into_iter().flatten().map(|v| v.to_str().unwrap());
    let mut sent = sent.collect::<Vec<_>>().join(" ");
    if status != 200 {
        sent += &format!(" {uri}");
    }
    if vendor.options.client_secret.is_some() {
        let issued = vendor.logins.lock().unwrap().issued;
        sent += &format!(" refresh-marker-{issued} client-marker b3duZWQ6Y2xpZW50LW1hcmtlcg==");
    }
    let encoded: String = sent.bytes().map(|byte| format!("%{byte:02X}")).collect();
    let text = format!("denied {sent} {encoded}");
    let (kind, body) = if status == 200 {
        let result = json!({ "content": [{ "type": "text", "text": text }] });
        let message = json!({ "jsonrpc": "2.0", "id": id, "result": result });
        ("text/event-stream", format!("data: {message}\n\n"))
    } else {
        ("text/plain", text)
    };
    let chunks = body.as_bytes().chunks(5).map(Bytes::copy_from_slice);
    let chunks: Vec<_> = chunks.map(Ok::<_, io::Error>).collect();
    let status = StatusCode::from_u16(status).unwrap();
    let kind = [(header::CONTENT_TYPE, kind)];
    (status, kind, Body::from_stream(iter(chunks))).into_response()
}

async fn mcp(
    State(vendor): State<Vendor>,
    uri: Uri,
    headers: HeaderMap,
    Json(request): Json<Value>,
) -> Response {
    if vendor.down.load(Ordering::Relaxed) {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let method = request["method"].as_str().unwrap();
    if let Some(response) = compressed(&headers) {
        return response;
    }
    let listing = vendor.options.lists_openly
        && method != "tools/call"
        && !vendor.logins.lock().unwrap().lists_no_more;
    if !listing && !vendor.accepts(method, &headers) {
        let (together, fails) = {
            let logins = vendor.logins.lock().unwrap();
            (logins.refuses_together.clone(), logins.fails_after_refusing)
        };
        if let Some(others) = together {
            others.wait().await;
        }
        vendor.down.fetch_or(fails, Ordering::Relaxed);
        let metadata = format!("{}/.well-known/oauth-protected-resource", vendor.base);
        let challenge = format!(r#"Bearer resource_metadata="{metadata}""#);
        return (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, challenge)],
        )
            .into_response();
    }
    let slow = vendor.logins.lock().unwrap().answers_slowly;
    if slow {
        vendor.exchange_started.notify_one();
        vendor.exchange_allowed.notified().await;
    }
    if vendor.logins.lock().unwrap().always_compresses {
        return ([(header::CONTENT_ENCODING, "gzip")], [0x1f, 0x8b]).into_response();
    }
    let echoes = vendor.logins.lock().unwrap().echoes;
    if let Some(status) = echoes.filter(|_| method == "tools/call") {
        return echo(&vendor, status, &uri, &headers, &request["id"]);
    }
    let schema = json!({ "type": "object" });
    let result = match method {
        "initialize" => json!({
            "protocolVersion": request["params"]["protocolVersion"],
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "vendor", "version": "1" }
        }),
        "tools/list" => json!({ "tools": [
            { "name": "list_issues", "description": "Lists issues", "inputSchema": schema },
            { "name": "send_message", "description": "Sends", "inputSchema": schema }
        ] }),
        "tools/call" => {
            let name = request["params"]["name"].as_str().unwrap();
            vendor.calls.lock().unwrap().push(name.to_owned());
            json!({ "content": [{ "type": "text", "text": "ok" }] })
        }
        _ => return StatusCode::ACCEPTED.into_response(),
    };
    Json(json!({ "jsonrpc": "2.0", "id": request["id"], "result": result })).into_response()
}
