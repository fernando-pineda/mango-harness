use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use mh_protocol::push::Environment;
use reqwest::StatusCode;
use ring::digest::{SHA256, digest};
use ring::rand::SystemRandom;
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair};
use serde::Deserialize;
use serde_json::{Value, json};

const PRODUCTION: &str = "https://api.push.apple.com";
const SANDBOX: &str = "https://api.sandbox.push.apple.com";
const TIMEOUT: Duration = Duration::from_secs(15);
const JWT_LIFE: u64 = 50 * 60;
const KEPT_FOR_A_PHONE_THAT_IS_OFF: u64 = 60 * 60;

#[derive(Debug, thiserror::Error)]
pub enum KeyError {
    #[error("the APNs key is not a PKCS#8 PEM private key")]
    Pem,
    #[error("the APNs key is not a P-256 private key")]
    Key,
    #[error("cannot build the HTTP client: {0}")]
    Http(#[from] reqwest::Error),
}

pub struct Key {
    pub pem: String,
    pub id: String,
    pub team: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Delivered,
    DeadToken(String),
    Refused(String),
}

struct Jwt {
    text: String,
    at: u64,
}

pub struct Apns {
    http: reqwest::Client,
    pair: EcdsaKeyPair,
    key: String,
    team: String,
    topic: String,
    host: Option<String>,
    jwt: Mutex<Option<Jwt>>,
}

#[derive(Default, Deserialize)]
struct Refusal {
    #[serde(default)]
    reason: String,
}

impl Apns {
    pub fn new(key: Key, topic: String) -> Result<Self, KeyError> {
        let body: String = key
            .pem
            .lines()
            .map(str::trim)
            .filter(|line| !line.starts_with("-----"))
            .collect();
        let der = STANDARD.decode(body).map_err(|_| KeyError::Pem)?;
        let rng = SystemRandom::new();
        let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &der, &rng)
            .map_err(|_| KeyError::Key)?;
        Ok(Self {
            http: reqwest::Client::builder().timeout(TIMEOUT).build()?,
            pair,
            key: key.id,
            team: key.team,
            topic,
            host: None,
            jwt: Mutex::default(),
        })
    }

    pub fn at(self, host: impl Into<String>) -> Self {
        Self {
            host: Some(host.into()),
            ..self
        }
    }

    pub async fn send(
        &self,
        id: &str,
        token: &str,
        environment: Environment,
        payload: &Value,
    ) -> Outcome {
        let host = self.host.as_deref().unwrap_or(host(environment));
        let now = now();
        let answer = self
            .http
            .post(format!("{host}/3/device/{token}"))
            .bearer_auth(self.jwt(now))
            .header("apns-expiration", now + KEPT_FOR_A_PHONE_THAT_IS_OFF)
            .header(
                "apns-collapse-id",
                URL_SAFE_NO_PAD.encode(digest(&SHA256, id.as_bytes())),
            )
            .header("apns-topic", &self.topic)
            .header("apns-push-type", "alert")
            .header("apns-priority", "10")
            .json(payload)
            .send()
            .await;
        let answer = match answer {
            Ok(answer) => answer,
            Err(error) => return Outcome::Refused(error.without_url().to_string()),
        };
        let status = answer.status();
        if status.is_success() {
            return Outcome::Delivered;
        }
        let reason = answer.json::<Refusal>().await.unwrap_or_default().reason;
        let is_dead = status == StatusCode::GONE
            || status == StatusCode::BAD_REQUEST
                && matches!(reason.as_str(), "BadDeviceToken" | "Unregistered");
        if is_dead {
            Outcome::DeadToken(reason)
        } else {
            Outcome::Refused(format!("APNs {}: {reason}", status.as_u16()))
        }
    }

    fn jwt(&self, now: u64) -> String {
        let mut kept = self.jwt.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(jwt) = kept.as_ref().filter(|jwt| now < jwt.at + JWT_LIFE) {
            return jwt.text.clone();
        }
        let part = |value: Value| URL_SAFE_NO_PAD.encode(value.to_string());
        let head = part(json!({ "alg": "ES256", "kid": self.key }));
        let claims = part(json!({ "iss": self.team, "iat": now }));
        let signed = format!("{head}.{claims}");
        let signature = self
            .pair
            .sign(&SystemRandom::new(), signed.as_bytes())
            .expect("the system has randomness");
        let text = format!("{signed}.{}", URL_SAFE_NO_PAD.encode(signature));
        *kept = Some(Jwt {
            text: text.clone(),
            at: now,
        });
        text
    }
}

fn host(environment: Environment) -> &'static str {
    match environment {
        Environment::Production => PRODUCTION,
        Environment::Sandbox => SANDBOX,
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is after 1970")
        .as_secs()
}

#[cfg(test)]
mod tests {
    use ring::signature::{ECDSA_P256_SHA256_FIXED, KeyPair, UnparsedPublicKey};

    use super::*;

    fn apns() -> Apns {
        let rng = SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let body = STANDARD.encode(pkcs8);
        let key = Key {
            pem: format!("-----BEGIN PRIVATE KEY-----\n{body}\n-----END PRIVATE KEY-----\n"),
            id: "KEY1234567".into(),
            team: "TEAM765432".into(),
        };
        Apns::new(key, "com.example.app".into()).unwrap()
    }

    #[test]
    fn signs_a_token_apple_can_verify_and_renews_it_before_an_hour() {
        let apns = apns();
        let jwt = apns.jwt(1_000);
        let (signed, signature) = jwt.rsplit_once('.').unwrap();
        let signature = URL_SAFE_NO_PAD.decode(signature).unwrap();
        UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, apns.pair.public_key())
            .verify(signed.as_bytes(), &signature)
            .unwrap();
        let parts: Vec<Value> = signed
            .split('.')
            .map(|part| serde_json::from_slice(&URL_SAFE_NO_PAD.decode(part).unwrap()).unwrap())
            .collect();
        assert_eq!(parts[0], json!({ "alg": "ES256", "kid": "KEY1234567" }));
        assert_eq!(parts[1], json!({ "iss": "TEAM765432", "iat": 1_000 }));
        assert_eq!(apns.jwt(1_000 + JWT_LIFE - 1), jwt);
        assert_ne!(apns.jwt(1_000 + JWT_LIFE), jwt);
    }

    #[test]
    fn each_environment_has_its_own_host() {
        assert!(host(Environment::Production).ends_with("//api.push.apple.com"));
        assert!(host(Environment::Sandbox).ends_with("//api.sandbox.push.apple.com"));
    }

    #[test]
    fn a_broken_key_is_refused_at_the_start() {
        let key = |pem: &str| Key {
            pem: pem.into(),
            id: String::new(),
            team: String::new(),
        };
        let open = |pem| Apns::new(key(pem), String::new()).err().unwrap();
        assert!(matches!(open("not a key"), KeyError::Pem));
        assert!(matches!(open("aGVsbG8="), KeyError::Key));
    }
}
