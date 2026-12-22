use std::sync::Arc;
use std::time::Duration;

use axum::body::{Body, Bytes, to_bytes};
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get};
use axum::{Json, Router};
use mh_i18n::Lang;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokio::net::TcpListener;
use tokio::time::sleep;
use url::{Host, Url};

use crate::Inner;
use crate::texts;

pub const CALLBACK_PATH: &str = "/oauth/callback";
pub const RELAY_PATH: &str = "/upstream";

const MAX_REQUEST: usize = 64 * 1024 * 1024;
const BIND_RETRY: Duration = Duration::from_secs(2);
const CONNECTION_HEADERS: [header::HeaderName; 6] = [
    header::CONNECTION,
    header::CONTENT_LENGTH,
    header::HOST,
    header::TE,
    header::TRANSFER_ENCODING,
    header::UPGRADE,
];

type Failure = (StatusCode, String);

#[derive(Debug, Default, PartialEq)]
struct Message {
    id: Value,
    method: String,
    tool: Option<String>,
}

impl Message {
    fn parse(body: &[u8]) -> Result<Self, Failure> {
        if body.is_empty() {
            return Ok(Self::default());
        }
        let invalid = || (StatusCode::BAD_REQUEST, "invalid MCP request".to_owned());
        let message: Map<String, Value> = serde_json::from_slice(body).map_err(|_| invalid())?;
        let method = match exact(&message, "method").ok_or_else(invalid)? {
            Some(Value::String(method)) => method.clone(),
            Some(_) => return Err(invalid()),
            None => String::new(),
        };
        let params = exact(&message, "params").ok_or_else(invalid)?;
        let tool = if method == "tools/call" {
            let params = params.and_then(Value::as_object);
            let name = params.and_then(|p| exact(p, "name")?);
            Some(name.and_then(Value::as_str).ok_or_else(invalid)?.to_owned())
        } else {
            None
        };
        Ok(Self {
            id: message.get("id").cloned().unwrap_or_default(),
            method,
            tool,
        })
    }

    fn refused(&self, reason: &str) -> Response {
        let error = json!({ "code": -32602, "message": reason });
        Json(json!({ "jsonrpc": "2.0", "id": self.id, "error": error })).into_response()
    }
}

fn exact<'a>(object: &'a Map<String, Value>, name: &str) -> Option<Option<&'a Value>> {
    let variant = |key: &String| key != name && key.to_uppercase() == name.to_uppercase();
    (!object.keys().any(variant)).then(|| object.get(name))
}

#[derive(Deserialize)]
struct Callback {
    code: Option<String>,
    state: Option<String>,
}

pub async fn serve(inner: Arc<Inner>) {
    let listener = loop {
        match TcpListener::bind(inner.options.listen).await {
            Ok(listener) => break listener,
            Err(e) => {
                tracing::warn!("gateway endpoint {}: {e}", inner.options.listen);
                inner.door_blocked();
                tokio::select! {
                    () = sleep(BIND_RETRY) => {}
                    () = inner.stopped() => return,
                }
            }
        }
    };
    match listener.local_addr() {
        Ok(address) => inner.door_open(address),
        Err(e) => return tracing::error!("gateway endpoint: {e}"),
    }
    let router = Router::new()
        .route("/mcp", any(proxy))
        .route(CALLBACK_PATH, get(callback))
        .route(&format!("{RELAY_PATH}/{{server}}"), any(relay))
        .route(
            &format!("/.well-known/oauth-protected-resource{RELAY_PATH}/{{server}}"),
            get(relay_metadata),
        )
        .with_state(inner.clone());
    tokio::select! {
        served = axum::serve(listener, router) => {
            if let Err(e) = served {
                tracing::error!("gateway endpoint: {e}");
            }
        }
        () = inner.stopped() => {}
    }
}

async fn proxy(State(inner): State<Arc<Inner>>, request: Request) -> Response {
    if !local_origin(request.headers()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    forward(&inner, request).await.into_response()
}

async fn forward(inner: &Inner, request: Request) -> Result<Response, Failure> {
    let (mut parts, body) = request.into_parts();
    parts.headers.remove(header::AUTHORIZATION);
    let body = read(body).await?;
    let message = Message::parse(&body)?;
    let unavailable = |reason: String| (StatusCode::SERVICE_UNAVAILABLE, reason);
    let api = inner
        .api()
        .await
        .map_err(|e| unavailable(e.get(Lang::En).into()))?;
    let token = inner
        .agent_token()
        .ok_or_else(|| unavailable("the gateway is not ready".into()))?;
    if let Some(name) = &message.tool {
        let (server, tool) = name.split_once("__").unwrap_or(("", name));
        if let Some(reason) = inner.refusal(server, tool) {
            return Ok(message.refused(&reason));
        }
    }
    let upstream = inner
        .gateway
        .request(parts.method, api.mcp_url())
        .headers(end_to_end(parts.headers))
        .bearer_auth(token)
        .body(body);
    let response = upstream.send().await.map_err(bad_gateway)?;
    if message.method != "tools/list" {
        return Ok(streamed(response));
    }
    let (status, headers) = (response.status(), end_to_end(response.headers().clone()));
    let body = with_tool_list(&response.text().await.map_err(bad_gateway)?);
    Ok((status, headers, body).into_response())
}

async fn relay(
    State(inner): State<Arc<Inner>>,
    Path(server): Path<String>,
    request: Request,
) -> Result<Response, Failure> {
    let relay = inner.relay(&server).ok_or_else(not_relayed)?;
    let (parts, body) = request.into_parts();
    let body = read(body).await?;
    let message = Message::parse(&body)?;
    if let Some(tool) = &message.tool
        && let Some(reason) = inner.refusal(&server, tool)
    {
        return Ok(message.refused(&reason));
    }
    let upstream = inner
        .vendors
        .request(parts.method, relay.url)
        .headers(end_to_end(parts.headers))
        .body(body);
    upstream.send().await.map(streamed).map_err(bad_gateway)
}

async fn relay_metadata(
    State(inner): State<Arc<Inner>>,
    Path(server): Path<String>,
) -> Result<Json<Value>, Failure> {
    let relay = inner.relay(&server).ok_or_else(not_relayed)?;
    Ok(Json(json!({
        "resource": relay.resource,
        "authorization_servers": [relay.issuer],
    })))
}

fn not_relayed() -> Failure {
    (StatusCode::NOT_FOUND, String::new())
}

fn bad_gateway(error: reqwest::Error) -> Failure {
    (StatusCode::BAD_GATEWAY, error.without_url().to_string())
}

async fn read(body: Body) -> Result<Bytes, Failure> {
    to_bytes(body, MAX_REQUEST)
        .await
        .map_err(|e| (StatusCode::PAYLOAD_TOO_LARGE, e.to_string()))
}

fn streamed(response: reqwest::Response) -> Response {
    let (status, headers) = (response.status(), end_to_end(response.headers().clone()));
    (status, headers, Body::from_stream(response.bytes_stream())).into_response()
}

fn with_tool_list(body: &str) -> String {
    body.replace(r#""result":{"tools":null}"#, r#""result":{"tools":[]}"#)
}

fn end_to_end(mut headers: HeaderMap) -> HeaderMap {
    for name in CONNECTION_HEADERS {
        headers.remove(name);
    }
    headers
}

fn local_origin(headers: &HeaderMap) -> bool {
    let Some(origin) = headers.get(header::ORIGIN) else {
        return true;
    };
    let origin = origin.to_str().ok().and_then(|o| Url::parse(o).ok());
    match origin.as_ref().and_then(Url::host) {
        Some(Host::Domain(host)) => host == "localhost",
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

async fn callback(
    State(inner): State<Arc<Inner>>,
    Query(callback): Query<Callback>,
) -> (StatusCode, String) {
    let lang = inner.ctx.hub.lang();
    let completed = tokio::spawn(async move {
        inner
            .complete_authorization(callback.code, callback.state)
            .await
    });
    match completed.await {
        Ok(Ok(name)) => (StatusCode::OK, texts::connected(lang, &name)),
        Ok(Err(problem)) => (StatusCode::BAD_REQUEST, problem.get(lang).into()),
        Err(e) => {
            tracing::error!("login: {e}");
            let text = texts::INTERNAL.get(lang).into();
            (StatusCode::INTERNAL_SERVER_ERROR, text)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_call_must_name_its_tool_unambiguously() {
        let call = r#"{"id":7,"method":"tools/call","params":{"name":"slack__a","arguments":{}}}"#;
        let expected = Message {
            id: json!(7),
            method: "tools/call".into(),
            tool: Some("slack__a".into()),
        };
        assert_eq!(Message::parse(call.as_bytes()), Ok(expected));
        for body in [
            r#"[{"id":7,"method":"tools/call","params":{"name":"a"}}]"#,
            r#"{"method":"tools/call","params":{}}"#,
            r#"{"method":"tools/call","params":{"name":["a"]}}"#,
            r#"{"method":"tools/call","params":{"name":"a","Name":"b"}}"#,
            r#"{"method":"tools/call","method":null,"params":{"name":"a"}}"#,
            r#"{"method":"tools/list","Method":"tools/call","params":{"name":"a"}}"#,
            r#"{"method":"tools/call","params":{"name":"a"},"paramſ":{"name":"b"}}"#,
            "not json",
        ] {
            assert!(Message::parse(body.as_bytes()).is_err(), "{body}");
        }
    }

    #[test]
    fn other_messages_pass() {
        for body in [
            "",
            r#"{"id":1,"result":{}}"#,
            r#"{"method":"notifications/initialized"}"#,
            r#"{"id":1,"method":"prompts/get","params":{"name":"send_message"}}"#,
        ] {
            assert_eq!(Message::parse(body.as_bytes()).unwrap().tool, None);
        }
    }

    #[test]
    fn an_empty_tool_list_is_an_array() {
        for (body, expected) in [
            (
                r#"{"id":2,"result":{"tools":null}}"#,
                r#"{"id":2,"result":{"tools":[]}}"#,
            ),
            (
                "event: message\ndata: {\"id\":2,\"result\":{\"tools\":null}}\n\n",
                "event: message\ndata: {\"id\":2,\"result\":{\"tools\":[]}}\n\n",
            ),
            (
                r#"{"result":{"tools":[{"name":"a"}]}}"#,
                r#"{"result":{"tools":[{"name":"a"}]}}"#,
            ),
        ] {
            assert_eq!(with_tool_list(body), expected);
        }
    }

    #[test]
    fn only_local_pages_may_call_the_gateway() {
        for (origin, allowed) in [
            (None, true),
            (Some("http://localhost:3000"), true),
            (Some("http://127.0.0.1:6274"), true),
            (Some("http://[::1]:3000"), true),
            (Some("https://evil.example"), false),
            (Some("https://localhost.evil.example"), false),
            (Some("null"), false),
        ] {
            let mut headers = HeaderMap::new();
            if let Some(origin) = origin {
                headers.insert(header::ORIGIN, origin.parse().unwrap());
            }
            assert_eq!(local_origin(&headers), allowed, "{origin:?}");
        }
    }
}
