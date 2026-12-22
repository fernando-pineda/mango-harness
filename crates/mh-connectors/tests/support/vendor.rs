use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{any, get, post};
use axum::{Json, Router};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::Notify;

const ACCESS: &str = "Bearer access-marker";
const EXPIRED: &str = "2000-01-01T00:00:00Z";
const ISSUED: &str = "issued-marker";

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
    calls: Arc<Mutex<Vec<String>>>,
    exchange_started: Arc<Notify>,
    exchange_allowed: Arc<Notify>,
}

pub struct Remote {
    pub url: String,
    pub down: Arc<AtomicBool>,
    pub calls: Arc<Mutex<Vec<String>>>,
    pub exchange_started: Arc<Notify>,
    pub exchange_allowed: Arc<Notify>,
}

pub async fn start(options: Options) -> Remote {
    let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
        .await
        .unwrap();
    let vendor = Vendor {
        base: format!("http://{}", listener.local_addr().unwrap()),
        options,
        down: Arc::default(),
        calls: Arc::default(),
        exchange_started: Arc::default(),
        exchange_allowed: Arc::default(),
    };
    let remote = Remote {
        url: format!("{}/mcp", vendor.base),
        down: vendor.down.clone(),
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
    let accepted = headers.contains_key(header::ACCEPT_ENCODING);
    accepted.then(|| gzip.into_response())
}

async fn resource(State(vendor): State<Vendor>) -> Json<Value> {
    let base = &vendor.base;
    Json(json!({ "resource": format!("{base}/mcp"), "authorization_servers": [base] }))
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

async fn register(headers: HeaderMap) -> Response {
    if let Some(response) = compressed(&headers) {
        return response;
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
    let renewed = has("refresh_token=refresh-marker");
    let own = body
        .to_lowercase()
        .contains("grant_type=client_credentials");
    let signed = has(&format!("client_secret={secret}")) && body.matches("secret=").count() == 1;
    if !signed {
        return Json(json!({ "ok": false, "error": "bad_client_secret" })).into_response();
    }
    if !(renewed || own || body.contains("code=granted")) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    if vendor.options.renews && !renewed {
        return Json(json!({
            "access_token": "expired-access-marker",
            "refresh_token": "refresh-marker",
            "token_type": "bearer",
            "expires_at": EXPIRED
        }))
        .into_response();
    }
    if body.contains("code=granted-slowly") {
        vendor.exchange_started.notify_one();
        vendor.exchange_allowed.notified().await;
    }
    Json(json!({ "access_token": "access-marker", "token_type": "Bearer", "expires_in": 3600 }))
        .into_response()
}

async fn mcp(
    State(vendor): State<Vendor>,
    headers: HeaderMap,
    Json(request): Json<Value>,
) -> Response {
    if vendor.down.load(Ordering::Relaxed) {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let method = request["method"].as_str().unwrap();
    let listing = vendor.options.lists_openly && method != "tools/call";
    let (name, value) = vendor.options.wants.unwrap_or(("authorization", ACCESS));
    if !listing && headers.get(name).is_none_or(|given| given != value) {
        let metadata = format!("{}/.well-known/oauth-protected-resource", vendor.base);
        let challenge = format!(r#"Bearer resource_metadata="{metadata}""#);
        return (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, challenge)],
        )
            .into_response();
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
