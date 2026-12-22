use std::sync::Arc;

use axum::body::Body;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, RawQuery, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use mh_protocol::browser::Controller;
use reqwest::Method;
use tokio::sync::watch;
use tokio_tungstenite::tungstenite;

use crate::browsers::Browsers;
use crate::error::Error;
use crate::gate::{self, Verdict};
use crate::mcp;
use crate::voxl::Socket;

const RELEASE_KEYS: &str = "r";
const FORWARDED: [&str; 3] = ["content-type", "content-disposition", "x-voxl-seq"];

type Shared = State<Arc<Browsers>>;

pub fn router(browsers: Arc<Browsers>) -> Router {
    Router::new()
        .route("/v1/browser/{agent}/stream", get(stream))
        .route("/v1/browser/{agent}/screenshot", get(screenshot))
        .route("/v1/browser/{agent}/wait", get(wait))
        .route("/v1/browser/{agent}/record", get(record))
        .route("/v1/browser/{agent}/record/start", post(record_start))
        .route("/v1/browser/{agent}/record/stop", post(record_stop))
        .route("/v1/browser/{agent}/mcp", post(tools))
        .with_state(browsers)
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let status = match self {
            Self::Closed => StatusCode::NOT_FOUND,
            Self::Full => StatusCode::SERVICE_UNAVAILABLE,
            Self::OwnerInControl | Self::AgentInControl => StatusCode::CONFLICT,
            Self::Slack => StatusCode::FORBIDDEN,
            _ => StatusCode::BAD_GATEWAY,
        };
        (status, self.to_string()).into_response()
    }
}

async fn tools(
    State(browsers): Shared,
    Path(agent): Path<String>,
    Json(request): Json<mcp::Request>,
) -> Response {
    mcp::answer(&browsers, &agent, request).await
}

async fn screenshot(state: Shared, agent: Path<String>, query: RawQuery) -> Response {
    forward(state, agent, query, Method::GET, "/screenshot").await
}

async fn wait(state: Shared, agent: Path<String>, query: RawQuery) -> Response {
    forward(state, agent, query, Method::GET, "/wait").await
}

async fn record(state: Shared, agent: Path<String>, query: RawQuery) -> Response {
    forward(state, agent, query, Method::GET, "/record").await
}

async fn record_start(state: Shared, agent: Path<String>, query: RawQuery) -> Response {
    forward(state, agent, query, Method::POST, "/record/start").await
}

async fn record_stop(state: Shared, agent: Path<String>, query: RawQuery) -> Response {
    forward(state, agent, query, Method::POST, "/record/stop").await
}

async fn forward(
    State(browsers): Shared,
    Path(agent): Path<String>,
    RawQuery(query): RawQuery,
    method: Method,
    path: &str,
) -> Response {
    let sent = async {
        let browser = browsers.get(&agent)?;
        let path = format!("{path}?{}", without_token(&query.unwrap_or_default()));
        Ok::<_, Error>(browser.voxl.request(method, &path).send().await?)
    };
    let answer = match sent.await {
        Ok(answer) => answer,
        Err(error) => return error.into_response(),
    };
    let mut response = Response::builder()
        .status(answer.status())
        .header(header::CACHE_CONTROL, "no-store");
    for name in FORWARDED {
        if let Some(value) = answer.headers().get(name) {
            response = response.header(name, value);
        }
    }
    response
        .body(Body::from_stream(answer.bytes_stream()))
        .expect("every part comes from a valid response")
}

fn without_token(query: &str) -> String {
    let kept = query.split('&').filter(|pair| !pair.starts_with("token="));
    kept.collect::<Vec<_>>().join("&")
}

async fn stream(
    State(browsers): Shared,
    Path(agent): Path<String>,
    upgrade: WebSocketUpgrade,
) -> Response {
    match browsers.get(&agent) {
        Ok(browser) => upgrade
            .on_upgrade(async move |viewer| {
                let relayed = async {
                    let voxl = browser.voxl.connect().await?;
                    relay(viewer, voxl, browser.control.subscribe(), || {
                        browser.touch();
                    })
                    .await
                };
                if let Err(error) = relayed.await {
                    tracing::debug!(%error, agent, "a browser viewer left");
                }
            })
            .into_response(),
        Err(error) => error.into_response(),
    }
}

async fn relay(
    viewer: WebSocket,
    voxl: Socket,
    mut control: watch::Receiver<Controller>,
    driven: impl Fn(),
) -> Result<(), Error> {
    let (mut to_voxl, mut from_voxl) = voxl.split();
    let (mut to_viewer, mut from_viewer) = viewer.split();

    let video = async {
        while let Some(Ok(message)) = from_voxl.next().await {
            if let Some(message) = outgoing(message)
                && to_viewer.send(message).await.is_err()
            {
                return;
            }
        }
    };
    let input = async {
        loop {
            let message = tokio::select! {
                biased;
                changed = control.changed() => {
                    if changed.is_err() {
                        return Ok(());
                    }
                    if *control.borrow_and_update() == Controller::Owner {
                        continue;
                    }
                    tungstenite::Message::text(RELEASE_KEYS)
                }
                message = from_viewer.next() => {
                    let Some(Ok(message)) = message else { return Ok(()) };
                    match gate::judge(*control.borrow(), &message) {
                        Verdict::Drop => continue,
                        Verdict::Drive => driven(),
                        Verdict::Watch => {}
                    }
                    match incoming(message) {
                        Some(message) => message,
                        None => continue,
                    }
                }
            };
            to_voxl.send(message).await?;
        }
    };
    tokio::select! {
        () = video => Ok(()),
        ended = input => ended,
    }
}

fn incoming(message: Message) -> Option<tungstenite::Message> {
    match message {
        Message::Text(text) => Some(tungstenite::Message::text(text.as_str())),
        Message::Binary(data) => Some(tungstenite::Message::Binary(data)),
        Message::Ping(_) | Message::Pong(_) | Message::Close(_) => None,
    }
}

fn outgoing(message: tungstenite::Message) -> Option<Message> {
    match message {
        tungstenite::Message::Text(text) => Some(Message::text(text.as_str())),
        tungstenite::Message::Binary(data) => Some(Message::Binary(data)),
        tungstenite::Message::Close(frame) => Some(Message::Close(frame.map(|f| CloseFrame {
            code: f.code.into(),
            reason: f.reason.as_str().into(),
        }))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::net::TcpListener;
    use tokio_tungstenite::{accept_async, connect_async};

    struct Relayed {
        viewer: Socket,
        voxl: tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>,
        control: watch::Sender<Controller>,
        driven: Arc<AtomicUsize>,
    }

    impl Relayed {
        async fn start(controller: Controller) -> Self {
            let upstream = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let voxl_url = format!("ws://{}", upstream.local_addr().unwrap());
            let control = watch::Sender::new(controller);
            let driven = Arc::new(AtomicUsize::new(0));
            let (gate, count) = (control.clone(), driven.clone());
            let app = Router::new().route(
                "/",
                get(async move |upgrade: WebSocketUpgrade| {
                    upgrade.on_upgrade(async move |viewer| {
                        let (voxl, _) = connect_async(voxl_url).await.unwrap();
                        let driven = || {
                            count.fetch_add(1, Ordering::Relaxed);
                        };
                        let _ = relay(viewer, voxl, gate.subscribe(), driven).await;
                    })
                }),
            );
            let proxy = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("ws://{}", proxy.local_addr().unwrap());
            tokio::spawn(async move { axum::serve(proxy, app).await.unwrap() });
            let (viewer, _) = connect_async(url).await.unwrap();
            let (tcp, _) = upstream.accept().await.unwrap();
            Self {
                viewer,
                voxl: accept_async(tcp).await.unwrap(),
                control,
                driven,
            }
        }

        async fn send(&mut self, text: &str) {
            let message = tungstenite::Message::text(text);
            self.viewer.send(message).await.unwrap();
        }

        async fn heard(&mut self) -> String {
            let message = self.voxl.next().await.unwrap().unwrap();
            message.into_text().unwrap().to_string()
        }
    }

    #[tokio::test]
    async fn video_reaches_the_viewer_whoever_is_in_control() {
        for controller in [Controller::Agent, Controller::Owner] {
            let mut relayed = Relayed::start(controller).await;
            let frame = tungstenite::Message::binary(vec![1, 1, 0, 0, 0, 7]);
            relayed.voxl.send(frame.clone()).await.unwrap();
            assert_eq!(relayed.viewer.next().await.unwrap().unwrap(), frame);
        }
    }

    #[tokio::test]
    async fn only_acknowledgements_pass_while_the_agent_is_in_control() {
        let mut relayed = Relayed::start(Controller::Agent).await;
        for message in ["m,1,2", "b,1,1", "k,65,1", "c,text", "a,7"] {
            relayed.send(message).await;
        }
        assert_eq!(relayed.heard().await, "a,7");
        assert_eq!(relayed.driven.load(Ordering::Relaxed), 0);
    }

    #[tokio::test]
    async fn returning_control_releases_what_the_owner_held() {
        let mut relayed = Relayed::start(Controller::Agent).await;
        relayed.control.send_replace(Controller::Owner);
        relayed.send("a,1").await;
        assert_eq!(relayed.heard().await, "a,1");
        relayed.send("k,65505,1").await;
        relayed.send("b,1,1").await;
        assert_eq!(relayed.heard().await, "k,65505,1");
        assert_eq!(relayed.heard().await, "b,1,1");
        assert_eq!(relayed.driven.load(Ordering::Relaxed), 2);

        relayed.control.send_replace(Controller::Agent);
        assert_eq!(relayed.heard().await, "r");
        relayed.send("k,65505,0").await;
        relayed.send("a,2").await;
        assert_eq!(relayed.heard().await, "a,2");
    }

    #[test]
    fn the_device_token_never_reaches_voxl() {
        assert_eq!(
            without_token("idle=300&token=abc&timeout=5"),
            "idle=300&timeout=5"
        );
        assert_eq!(without_token("token=abc"), "");
        assert_eq!(without_token(""), "");
    }
}
