use std::future::pending;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::Router;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::post;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use mh_push_relay::{Apns, Key, router, serve};
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::Instant;

type Seen = Arc<Mutex<Vec<(String, HeaderMap, Value)>>>;

async fn served(router: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(serve(listener, router, pending()));
    format!("http://{address}")
}

async fn apple(
    State(seen): State<Seen>,
    Path(token): Path<String>,
    headers: HeaderMap,
    body: String,
) -> (StatusCode, String) {
    let reason = |reason: &str| json!({ "reason": reason }).to_string();
    match token.as_str() {
        "dead" => (StatusCode::GONE, reason("Unregistered")),
        "bad0" => (StatusCode::BAD_REQUEST, reason("BadDeviceToken")),
        "beef" => (StatusCode::BAD_REQUEST, reason("BadTopic")),
        _ => {
            let payload = serde_json::from_str(&body).unwrap();
            seen.lock().unwrap().push((token, headers, payload));
            (StatusCode::OK, String::new())
        }
    }
}

async fn relay() -> (String, Seen) {
    let seen = Seen::default();
    let apple = Router::new()
        .route("/3/device/{token}", post(apple))
        .with_state(seen.clone());
    let rng = SystemRandom::new();
    let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
    let key = Key {
        pem: STANDARD.encode(pkcs8),
        id: "KEY1234567".into(),
        team: "TEAM765432".into(),
    };
    let apns = Apns::new(key, "com.example.app".into()).unwrap();
    let relay = router(apns.at(served(apple).await), "secret");
    (served(relay).await, seen)
}

async fn send(relay: &str, bearer: &str, body: &Value) -> u16 {
    let answer = reqwest::Client::new()
        .post(format!("{relay}/v1/push"))
        .bearer_auth(bearer)
        .json(body)
        .send()
        .await
        .unwrap();
    answer.status().as_u16()
}

fn push(token: &str) -> Value {
    json!({
        "id": "nori/g-1",
        "token": token,
        "environment": "sandbox",
        "topic": "com.example.other",
        "payload": { "aps": { "alert": "Hola" } },
    })
}

#[tokio::test]
async fn forwards_the_payload_and_never_another_topic() {
    let (relay, seen) = relay().await;
    assert_eq!(send(&relay, "secret", &push("aa11")).await, 200);
    assert_eq!(send(&relay, "secret", &push("aa11")).await, 200);
    let seen = seen.lock().unwrap();
    let (token, headers, payload) = &seen[0];
    assert_eq!(token, "aa11");
    assert_eq!(*payload, json!({ "aps": { "alert": "Hola" } }));
    let header = |name: &str| headers[name].to_str().unwrap();
    assert_eq!(header("apns-topic"), "com.example.app");
    assert_eq!(header("apns-push-type"), "alert");
    assert_eq!(header("authorization").split('.').count(), 3);
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    let kept: u64 = header("apns-expiration").parse().unwrap();
    assert!((now.as_secs()..=now.as_secs() + 3600).contains(&kept));
    assert!(header("apns-collapse-id").len() <= 64);
    assert_eq!(header("apns-collapse-id"), seen[1].1["apns-collapse-id"]);
}

#[tokio::test]
async fn a_stranger_is_answered_before_sending_a_body() {
    let (relay, _) = relay().await;
    let head = "POST /v1/push HTTP/1.1\r\nhost: a\r\ncontent-length: 900\r\n\r\n";
    assert!(talk(&relay, head).await.starts_with("HTTP/1.1 401"));
}

#[tokio::test(start_paused = true)]
async fn a_connection_that_says_nothing_is_closed() {
    let (relay, _) = relay().await;
    let asked = Instant::now();
    assert_eq!(talk(&relay, "POST /v1/push HTTP/1.1\r\n").await, "");
    assert!(asked.elapsed() >= Duration::from_secs(30));
}

async fn talk(relay: &str, head: &str) -> String {
    let address = relay.trim_start_matches("http://");
    let mut stream = TcpStream::connect(address).await.unwrap();
    stream.write_all(head.as_bytes()).await.unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    answer
}

#[tokio::test]
async fn refuses_strangers_and_malformed_pushes() {
    let (relay, seen) = relay().await;
    assert_eq!(send(&relay, "guess", &push("aa11")).await, 401);
    assert_eq!(send(&relay, "secret", &push("../aa")).await, 400);
    assert_eq!(send(&relay, "secret", &push("")).await, 400);
    assert_eq!(send(&relay, "secret", &json!({})).await, 400);
    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn only_a_token_apple_calls_dead_is_reported_as_dead() {
    let (relay, _) = relay().await;
    assert_eq!(send(&relay, "secret", &push("dead")).await, 410);
    assert_eq!(send(&relay, "secret", &push("bad0")).await, 410);
    assert_eq!(send(&relay, "secret", &push("beef")).await, 502);
}
