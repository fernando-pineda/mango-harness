use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::Notify;

const ACCESS: &str = "Bearer vendor-access";

#[derive(Clone, Copy)]
pub struct Options {
    pub registers_clients: bool,
    pub discoverable: bool,
}

#[derive(Clone)]
struct Vendor {
    base: String,
    options: Options,
    calls: Arc<Mutex<Vec<String>>>,
    exchange_started: Arc<Notify>,
    exchange_allowed: Arc<Notify>,
}

pub struct Remote {
    pub url: String,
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
        calls: Arc::default(),
        exchange_started: Arc::default(),
        exchange_allowed: Arc::default(),
    };
    let remote = Remote {
        url: format!("{}/mcp", vendor.base),
        calls: vendor.calls.clone(),
        exchange_started: vendor.exchange_started.clone(),
        exchange_allowed: vendor.exchange_allowed.clone(),
    };
    let mut router = Router::new()
        .route("/mcp", post(mcp))
        .route("/.well-known/oauth-protected-resource", get(resource))
        .route("/.well-known/oauth-authorization-server", get(metadata))
        .route("/clients", post(register))
        .route("/token", post(token));
    if options.discoverable {
        router = router.route("/.well-known/oauth-protected-resource/mcp", get(resource));
    }
    let router = router.with_state(vendor);
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    remote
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

async fn register() -> (StatusCode, Json<Value>) {
    (
        StatusCode::CREATED,
        Json(json!({ "client_id": "registered" })),
    )
}

async fn token(State(vendor): State<Vendor>, body: String) -> Response {
    if !body.contains("code=granted") {
        return StatusCode::BAD_REQUEST.into_response();
    }
    if body.contains("code=granted-slowly") {
        vendor.exchange_started.notify_one();
        vendor.exchange_allowed.notified().await;
    }
    Json(json!({ "access_token": "vendor-access", "token_type": "Bearer", "expires_in": 3600 }))
        .into_response()
}

async fn mcp(
    State(vendor): State<Vendor>,
    headers: HeaderMap,
    Json(request): Json<Value>,
) -> Response {
    if headers
        .get(header::AUTHORIZATION)
        .is_none_or(|a| a != ACCESS)
    {
        let metadata = format!("{}/.well-known/oauth-protected-resource", vendor.base);
        let challenge = format!(r#"Bearer resource_metadata="{metadata}""#);
        return (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, challenge)],
        )
            .into_response();
    }
    let schema = json!({ "type": "object" });
    let result = match request["method"].as_str().unwrap() {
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
