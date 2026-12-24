use std::sync::Arc;
use std::time::Duration;

use axum::body::{Body, Bytes, to_bytes};
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get, post};
use axum::serve::Listener;
use axum::{Json, Router};
use futures_util::stream;
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::server::conn::auto::Builder;
use hyper_util::service::TowerToHyperService;
use mh_i18n::Lang;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;
use tokio::time::sleep;
use url::{Host, Url, form_urlencoded};

use crate::redact::{Redactor, in_header, in_url};
use crate::relay::{REGISTRATION_ENDPOINT, Route};
use crate::session::{self, Current, Form, Refusal, Session};
use crate::{Inner, ended_within, texts};

pub const CALLBACK_PATH: &str = "/oauth/callback";
pub const RELAY_PATH: &str = "/upstream";

const MAX_REQUEST: usize = 64 * 1024 * 1024;
const BIND_RETRIES: [Duration; 4] = [
    Duration::from_millis(50),
    Duration::from_millis(100),
    Duration::from_millis(250),
    Duration::from_secs(2),
];
const CLOSING_LIMIT: Duration = Duration::from_millis(500);
const CONNECTION_HEADERS: [header::HeaderName; 6] = [
    header::CONNECTION,
    header::CONTENT_LENGTH,
    header::HOST,
    header::TE,
    header::TRANSFER_ENCODING,
    header::UPGRADE,
];

const LOGIN_FIELDS: [&str; 5] = [
    "client_id",
    "code",
    "code_verifier",
    "redirect_uri",
    "resource",
];

const INVALID_PARAMS: i32 = -32602;
const SERVER_ERROR: i32 = -32000;
const LOGIN_ENDED: &str = "its login ended and the owner has to connect it again";
const NOT_RENEWED: &str = "its login could not be renewed now, try again later";
const CALL_REFUSED: &str = "the server refused this call";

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

    fn refused(&self, code: i32, reason: &str) -> Response {
        let error = json!({ "code": code, "message": reason });
        Json(json!({ "jsonrpc": "2.0", "id": self.id, "error": error })).into_response()
    }
}

fn exact<'a>(object: &'a Map<String, Value>, name: &str) -> Option<Option<&'a Value>> {
    let variant = |key: &String| key != name && key.to_uppercase() == name.to_uppercase();
    (!object.keys().any(variant)).then(|| object.get(name))
}

#[derive(Deserialize)]
struct Client {
    client_id: String,
    client_secret: Option<String>,
}

#[derive(Deserialize)]
struct Callback {
    code: Option<String>,
    state: Option<String>,
}

pub async fn serve(inner: Arc<Inner>) {
    let mut attempt = 0usize;
    let mut listener = loop {
        match TcpListener::bind(inner.options.listen).await {
            Ok(listener) => break listener,
            Err(e) => {
                tracing::warn!("gateway endpoint {}: {e}", inner.options.listen);
                inner.door_blocked();
                let wait = BIND_RETRIES[attempt.min(BIND_RETRIES.len() - 1)];
                attempt += 1;
                tokio::select! {
                    () = sleep(wait) => {}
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
        .route(&format!("{RELAY_PATH}/{{server}}/token"), post(token))
        .route(&format!("{RELAY_PATH}/{{server}}/register"), post(register))
        .route(
            &format!("/.well-known/oauth-protected-resource{RELAY_PATH}/{{server}}"),
            get(resource_metadata),
        )
        .route(
            &format!("/.well-known/oauth-authorization-server{RELAY_PATH}/{{server}}"),
            get(login_metadata),
        )
        .with_state(inner.clone());
    let mut connections = JoinSet::new();
    let stopped = inner.stopped();
    tokio::pin!(stopped);
    loop {
        tokio::select! {
            (stream, _) = Listener::accept(&mut listener) => {
                connections.spawn(connection(inner.clone(), stream, router.clone()));
            }
            Some(_) = connections.join_next() => {}
            () = &mut stopped => break,
        }
    }
    drop(listener);
    ended_within(CLOSING_LIMIT, connections).await;
}

async fn connection(inner: Arc<Inner>, stream: TcpStream, router: Router) {
    let builder = Builder::new(TokioExecutor::new()).http1_only();
    let service = TowerToHyperService::new(router);
    let connection = builder.serve_connection(TokioIo::new(stream), service);
    tokio::pin!(connection);
    let served = tokio::select! {
        served = connection.as_mut() => served,
        () = inner.stopped() => {
            connection.as_mut().graceful_shutdown();
            connection.await
        }
    };
    if let Err(e) = served {
        tracing::trace!("gateway endpoint: {e}");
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
            return Ok(message.refused(INVALID_PARAMS, &reason));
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
    let route = inner.routed(&server).ok_or_else(not_relayed)?;
    let (parts, body) = request.into_parts();
    let mut headers = end_to_end(parts.headers);
    let caller = headers.remove(header::AUTHORIZATION);
    let caller = caller.as_ref().and_then(|value| value.to_str().ok());
    let key = caller.and_then(|value| value.split_once(' ')).map(|c| c.1);
    if key != Some(&route.key) {
        let challenge = [(header::WWW_AUTHENTICATE, "Bearer")];
        return Ok(match route.login {
            Some(_) => (StatusCode::UNAUTHORIZED, challenge).into_response(),
            None => StatusCode::FORBIDDEN.into_response(),
        });
    }
    let body = read(body).await?;
    let message = Message::parse(&body)?;
    if let Some(tool) = &message.tool
        && let Some(reason) = inner.refusal(&server, tool)
    {
        return Ok(message.refused(INVALID_PARAMS, &reason));
    }
    headers.insert(
        header::ACCEPT_ENCODING,
        HeaderValue::from_static("identity"),
    );
    for (name, value) in &route.headers {
        headers.insert(name, value.clone());
    }
    let ask = async |bearer: Option<HeaderValue>| {
        let mut headers = headers.clone();
        if let Some(bearer) = bearer {
            headers.insert(header::AUTHORIZATION, bearer);
        }
        let upstream = inner
            .vendors
            .request(parts.method.clone(), route.url.clone())
            .headers(headers)
            .body(body.clone());
        upstream.send().await.map_err(bad_gateway)
    };
    let answer = |problem| message.refused(SERVER_ERROR, &format!("{server}: {problem}"));
    let ended = |refusal| {
        let (server, key) = (server.clone(), route.key.clone());
        let owned = inner.clone();
        inner.in_background(async move { owned.login_ended(&server, &key, refusal).await });
        answer(LOGIN_ENDED)
    };

    let mut refused = None;
    for _ in 0..2 {
        let signature = match &route.login {
            None => None,
            Some(_) => match session::current(&inner, &server, &route, refused.as_ref()).await {
                Current::Valid(signature) => Some(signature),
                Current::Ended(refusal) => return Ok(ended(refusal)),
                Current::Unavailable => return Ok(answer(NOT_RENEWED)),
            },
        };
        let (bearer, issued) = signature.map(|s| (s.bearer, s.secrets)).unzip();
        let response = ask(bearer.clone()).await?;
        if response.status() != StatusCode::UNAUTHORIZED {
            let typed = route.headers.values().flat_map(|v| in_header(v.as_bytes()));
            let typed = typed.chain(in_url(&route.url, response.status().is_success()));
            return redacted(response, typed.chain(issued.into_iter().flatten()));
        }
        if bearer.is_none() {
            break;
        }
        refused = bearer;
    }
    if route.login.is_none() && message.method == "initialize" {
        return Ok(ended(Refusal::Login));
    }
    if route.login.is_none() && message.tool.is_some() && !route.headers.is_empty() {
        return Ok(ended(Refusal::Typed));
    }
    Ok(answer(CALL_REFUSED))
}

async fn token(
    State(inner): State<Arc<Inner>>,
    Path(server): Path<String>,
    request: Request,
) -> Result<Response, Failure> {
    let (route, body) = from_mcpjungle(&inner, &server, request).await?;
    let mut slot = route.renewals.slot.lock().await;
    let form = login_form(&body).filter(|_| slot.session.is_none());
    let form = form.ok_or_else(|| (StatusCode::BAD_REQUEST, "unknown request".to_owned()))?;
    let issued_secret = slot.issued_secret.clone();
    let answer =
        session::ask_for_token(&inner.vendors, &route, &form, issued_secret.as_deref()).await;
    let (status, reply) = answer.map_err(|reason| (StatusCode::BAD_GATEWAY, reason))?;
    if !status.is_success() {
        return Ok(declined(status, &reply));
    }
    let Some(session) = Session::start(&form, issued_secret, &reply) else {
        let status = match session::refusal(status, &reply) {
            Some(_) => StatusCode::BAD_REQUEST,
            None => StatusCode::BAD_GATEWAY,
        };
        return Ok(declined(status, &reply));
    };
    let saved = inner.save_login(&server, &route, &session);
    saved.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    slot.session = Some(session);
    let relay_key = json!({ "access_token": route.key, "token_type": "Bearer" });
    Ok(Json(relay_key).into_response())
}

async fn register(
    State(inner): State<Arc<Inner>>,
    Path(server): Path<String>,
    request: Request,
) -> Result<Response, Failure> {
    let (route, body) = from_mcpjungle(&inner, &server, request).await?;
    let login = route.login.as_ref().ok_or_else(not_relayed)?;
    let endpoint = login.endpoint(REGISTRATION_ENDPOINT);
    let endpoint = endpoint.ok_or_else(not_relayed)?;
    let answer = session::ask(&inner.vendors, endpoint, "application/json", body).await;
    let (status, reply) = answer.map_err(bad_gateway)?;
    if !status.is_success() {
        return Ok(declined(status, &reply));
    }
    let client: Option<Client> = serde_json::from_slice(&reply).ok();
    let client = client.ok_or_else(|| (StatusCode::BAD_GATEWAY, "unknown answer".to_owned()))?;
    let secret = client.client_secret.filter(|secret| !secret.is_empty());
    route.renewals.slot.lock().await.issued_secret = secret;
    Ok((status, Json(json!({ "client_id": client.client_id }))).into_response())
}

fn declined(status: StatusCode, reply: &[u8]) -> Response {
    let is_final = status.is_client_error() && status != StatusCode::TOO_MANY_REQUESTS;
    match session::error_code(reply).filter(|_| is_final) {
        Some(error) => (status, Json(json!({ "error": error }))).into_response(),
        None => status.into_response(),
    }
}

async fn from_mcpjungle(
    inner: &Inner,
    server: &str,
    request: Request,
) -> Result<(Route, Bytes), Failure> {
    if !local_origin(request.headers()) {
        return Err((StatusCode::FORBIDDEN, String::new()));
    }
    let route = inner.routed(server).ok_or_else(not_relayed)?;
    Ok((route, read(request.into_body()).await?))
}

fn login_form(body: &[u8]) -> Option<Form> {
    let form: Form = form_urlencoded::parse(body).into_owned().collect();
    let grant = ("grant_type".to_owned(), "authorization_code".to_owned());
    let expected =
        |field: &(String, String)| *field == grant || LOGIN_FIELDS.contains(&field.0.as_str());
    (form.contains(&grant) && form.iter().all(expected)).then_some(form)
}

async fn resource_metadata(
    State(inner): State<Arc<Inner>>,
    Path(server): Path<String>,
) -> Result<Json<Value>, Failure> {
    let route = inner.routed(&server).ok_or_else(not_relayed)?;
    let login = route.login.ok_or_else(not_relayed)?;
    Ok(Json(json!({
        "resource": login.resource,
        "authorization_servers": [inner.relay_url(&server)],
    })))
}

async fn login_metadata(
    State(inner): State<Arc<Inner>>,
    Path(server): Path<String>,
) -> Result<Json<Map<String, Value>>, Failure> {
    let route = inner.routed(&server).ok_or_else(not_relayed)?;
    let login = route.login.ok_or_else(not_relayed)?;
    Ok(Json(login.metadata(&inner.relay_url(&server))))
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

fn redacted(
    response: reqwest::Response,
    secrets: impl Iterator<Item = Vec<u8>>,
) -> Result<Response, Failure> {
    let (status, headers) = (response.status(), end_to_end(response.headers().clone()));
    let encoding = headers.get(header::CONTENT_ENCODING);
    if encoding.is_some_and(|encoding| encoding != "identity") {
        let problem = "the server sent a compressed answer".to_owned();
        return Err((StatusCode::BAD_GATEWAY, problem));
    }
    let redactor = Redactor::new(secrets, status.is_success());
    let body = stream::unfold(Some((response, redactor)), async |state| {
        let (mut response, mut redactor) = state?;
        match response.chunk().await {
            Ok(Some(chunk)) => {
                let passed = Bytes::from(redactor.pass(&chunk));
                Some((Ok(passed), Some((response, redactor))))
            }
            Ok(None) => Some((Ok(redactor.finish().into()), None)),
            Err(e) => Some((Err(e), None)),
        }
    });
    Ok((status, headers, Body::from_stream(body)).into_response())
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
    let owned = inner.clone();
    let completed = inner.in_background(async move {
        owned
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
