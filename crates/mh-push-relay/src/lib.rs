mod apns;

use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::header::AUTHORIZATION;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, RequestExt, Router};
use hyper::server::conn::http1;
use hyper_util::rt::TokioIo;
use hyper_util::service::TowerToHyperService;
use mh_protocol::push::Environment;
use ring::digest::{Digest, SHA256, digest};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::task::JoinSet;
use tokio::time::{sleep, timeout};

use apns::Outcome;
pub use apns::{Apns, Key, KeyError};

const LARGEST_BODY: usize = 8 * 1024;
const MOST_CONNECTIONS: usize = 64;
const LONGEST_CONNECTION: Duration = Duration::from_secs(30);

#[derive(Deserialize)]
struct Push {
    id: String,
    token: String,
    environment: Environment,
    payload: Value,
}

struct Relay {
    apns: Apns,
    token: Digest,
}

pub fn router(apns: Apns, token: &str) -> Router {
    let relay = Relay {
        apns,
        token: digest(&SHA256, token.as_bytes()),
    };
    Router::new()
        .route("/health", get(async || "ok"))
        .route("/v1/push", post(push))
        .layer(DefaultBodyLimit::max(LARGEST_BODY))
        .with_state(Arc::new(relay))
}

pub async fn serve(listener: TcpListener, router: Router, stopped: impl Future<Output = ()>) {
    let mut stopped = pin!(stopped);
    let mut open = JoinSet::new();
    loop {
        tokio::select! {
            accepted = listener.accept(), if open.len() < MOST_CONNECTIONS => match accepted {
                Ok((stream, _)) => {
                    let service = TowerToHyperService::new(router.clone());
                    let mut http = http1::Builder::new();
                    let connection = http
                        .keep_alive(false)
                        .serve_connection(TokioIo::new(stream), service);
                    open.spawn(timeout(LONGEST_CONNECTION, connection));
                }
                Err(error) => {
                    eprintln!("cannot accept a connection: {error}");
                    sleep(Duration::from_secs(1)).await;
                }
            },
            Some(_) = open.join_next() => {}
            () = &mut stopped => break,
        }
    }
    while open.join_next().await.is_some() {}
}

async fn push(State(relay): State<Arc<Relay>>, request: Request) -> Response {
    if !relay.knows(request.headers()) {
        return answer(StatusCode::UNAUTHORIZED, "wrong token");
    }
    let Ok(body) = request.extract::<String, _>().await else {
        return answer(StatusCode::BAD_REQUEST, "malformed push");
    };
    let Ok(push) = serde_json::from_str::<Push>(&body) else {
        return answer(StatusCode::BAD_REQUEST, "malformed push");
    };
    if push.token.is_empty() || !push.token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return answer(StatusCode::BAD_REQUEST, "malformed device token");
    }
    let sent = relay
        .apns
        .send(&push.id, &push.token, push.environment, &push.payload)
        .await;
    match sent {
        Outcome::Delivered => {
            eprintln!("delivered");
            answer(StatusCode::OK, "")
        }
        Outcome::DeadToken(reason) => {
            eprintln!("dead device token: {reason}");
            answer(StatusCode::GONE, &reason)
        }
        Outcome::Refused(reason) => {
            eprintln!("not delivered: {reason}");
            answer(StatusCode::BAD_GATEWAY, &reason)
        }
    }
}

impl Relay {
    fn knows(&self, headers: &HeaderMap) -> bool {
        headers
            .get(AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .is_some_and(|given| digest(&SHA256, given.as_bytes()).as_ref() == self.token.as_ref())
    }
}

fn answer(status: StatusCode, reason: &str) -> Response {
    (status, Json(json!({ "reason": reason }))).into_response()
}
