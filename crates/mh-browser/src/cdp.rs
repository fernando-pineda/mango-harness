use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::future::try_join;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::sync::{broadcast, mpsc, oneshot};

use crate::error::{Error, Result};

const ANSWER: Duration = Duration::from_secs(30);
const END: u8 = 0;

#[derive(Clone, Debug, Deserialize)]
pub struct Event {
    pub method: String,
    #[serde(default)]
    pub params: Value,
    #[serde(rename = "sessionId")]
    pub session: Option<String>,
}

#[derive(Deserialize)]
struct Failure {
    message: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Incoming {
    Error { id: u64, error: Failure },
    Answer { id: u64, result: Value },
    Event(Event),
}

type Answer = std::result::Result<Value, String>;
type Pending = Arc<Mutex<HashMap<u64, oneshot::Sender<Answer>>>>;

pub struct Cdp {
    outbox: mpsc::UnboundedSender<String>,
    pending: Pending,
    next: AtomicU64,
    events: broadcast::WeakSender<Event>,
}

impl Cdp {
    pub fn connect(stream: UnixStream, paused: mpsc::UnboundedSender<Value>) -> Self {
        let (read, mut write) = stream.into_split();
        let (outbox, mut queue) = mpsc::unbounded_channel::<String>();
        let pending = Pending::default();
        let events = broadcast::channel(1024).0;
        let weak = events.downgrade();
        let answers = pending.clone();
        tokio::spawn(async move {
            let sending = async move {
                while let Some(mut text) = queue.recv().await {
                    text.push(char::from(END));
                    if write.write_all(text.as_bytes()).await.is_err() {
                        break;
                    }
                }
            };
            let receiving = async {
                let mut messages = BufReader::new(read).split(END);
                while let Ok(Some(message)) = messages.next_segment().await {
                    deliver(&message, &answers, &events, &paused);
                }
            };
            tokio::select! {
                () = sending => {}
                () = receiving => {}
            }
            answers.lock().unwrap().clear();
        });
        Self {
            outbox,
            pending,
            next: AtomicU64::new(1),
            events: weak,
        }
    }

    pub fn events(&self) -> Option<broadcast::Receiver<Event>> {
        self.events.upgrade().map(|events| events.subscribe())
    }

    pub async fn call(&self, session: Option<&str>, method: &str, params: Value) -> Result<Value> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (answer, wait) = oneshot::channel();
        self.pending.lock().unwrap().insert(id, answer);
        let mut request = json!({ "id": id, "method": method, "params": params });
        if let Some(session) = session {
            request["sessionId"] = session.into();
        }
        if self.outbox.send(request.to_string()).is_err() {
            self.pending.lock().unwrap().remove(&id);
            return Err(Error::Gone);
        }
        match tokio::time::timeout(ANSWER, wait).await {
            Ok(Ok(Ok(result))) => Ok(result),
            Ok(Ok(Err(message))) => Err(Error::Protocol {
                method: method.into(),
                message,
            }),
            Ok(Err(_)) => Err(Error::Gone),
            Err(_) => {
                self.pending.lock().unwrap().remove(&id);
                Err(Error::Timeout(method.into()))
            }
        }
    }

    pub async fn call_both(
        &self,
        session: Option<&str>,
        method: &str,
        params: [Value; 2],
    ) -> Result<()> {
        let [first, second] = params.map(|params| self.call(session, method, params));
        try_join(first, second).await?;
        Ok(())
    }
}

fn deliver(
    message: &[u8],
    pending: &Pending,
    events: &broadcast::Sender<Event>,
    paused: &mpsc::UnboundedSender<Value>,
) {
    let (id, answer) = match serde_json::from_slice(message) {
        Ok(Incoming::Error { id, error }) => (id, Err(error.message)),
        Ok(Incoming::Answer { id, result }) => (id, Ok(result)),
        Ok(Incoming::Event(event)) => {
            if event.method == "Fetch.requestPaused" {
                let _ = paused.send(event.params);
            } else {
                let _ = events.send(event);
            }
            return;
        }
        Err(error) => {
            tracing::warn!(%error, "unreadable browser message");
            return;
        }
    };
    if let Some(wait) = pending.lock().unwrap().remove(&id) {
        let _ = wait.send(answer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page::string;
    use tokio::io::Split;
    use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};

    struct Browser {
        requests: Split<BufReader<OwnedReadHalf>>,
        answers: OwnedWriteHalf,
    }

    impl Browser {
        fn start() -> (Cdp, mpsc::UnboundedReceiver<Value>, Self) {
            let (ours, theirs) = UnixStream::pair().unwrap();
            let (read, answers) = theirs.into_split();
            let (paused, requests) = mpsc::unbounded_channel();
            let browser = Self {
                requests: BufReader::new(read).split(END),
                answers,
            };
            (Cdp::connect(ours, paused), requests, browser)
        }

        async fn request(&mut self) -> Value {
            let request = self.requests.next_segment().await.unwrap().unwrap();
            serde_json::from_slice(&request).unwrap()
        }

        async fn say(&mut self, message: Value) {
            let message = format!("{message}\0");
            self.answers.write_all(message.as_bytes()).await.unwrap();
        }
    }

    #[tokio::test]
    async fn answers_reach_their_caller_and_events_every_subscriber() {
        let (cdp, _paused, mut browser) = Browser::start();
        let mut events = cdp.events().unwrap();
        let answer = async {
            let request = browser.request().await;
            assert_eq!(request["sessionId"], "page-1");
            let loaded = json!({ "method": "Page.loadEventFired", "sessionId": "page-1" });
            browser.say(loaded).await;
            let done = json!({ "id": request["id"], "result": { "ok": true } });
            browser.say(done).await;
        };
        let call = cdp.call(Some("page-1"), "Page.enable", json!({}));
        let (result, ()) = tokio::join!(call, answer);
        assert_eq!(result.unwrap()["ok"], true);
        let event = events.recv().await.unwrap();
        assert_eq!(event.method, "Page.loadEventFired");
        assert_eq!(event.session.as_deref(), Some("page-1"));
    }

    #[tokio::test]
    async fn protocol_errors_name_the_method() {
        let (cdp, _paused, mut browser) = Browser::start();
        let answer = async {
            let id = browser.request().await["id"].take();
            let error = json!({ "code": -32000, "message": "No node" });
            browser.say(json!({ "id": id, "error": error })).await;
        };
        let (result, ()) = tokio::join!(cdp.call(None, "DOM.focus", json!({})), answer);
        assert_eq!(result.unwrap_err().to_string(), "DOM.focus: No node");
    }

    #[tokio::test]
    async fn a_pair_of_calls_is_sent_whole_even_when_nobody_waits_for_it() {
        let (cdp, _paused, mut browser) = Browser::start();
        let pair = ["mousePressed", "mouseReleased"].map(|kind| json!({ "type": kind }));
        let mut click = Box::pin(cdp.call_both(None, "Input.dispatchMouseEvent", pair));
        tokio::select! {
            biased;
            _ = &mut click => unreachable!("nobody answers"),
            () = std::future::ready(()) => drop(click),
        }
        for kind in ["mousePressed", "mouseReleased"] {
            let request = browser.request().await;
            assert_eq!(string(&request["params"]["type"]), kind);
        }
    }

    #[tokio::test]
    async fn no_paused_request_is_lost_when_events_pile_up() {
        let (cdp, mut paused, mut browser) = Browser::start();
        let _slow = cdp.events().unwrap();
        for id in 0..3000 {
            let event = json!({ "method": "Fetch.requestPaused", "params": { "requestId": id } });
            browser.say(event).await;
        }
        for id in 0..3000 {
            assert_eq!(paused.recv().await.unwrap()["requestId"], id);
        }
    }

    #[tokio::test]
    async fn a_closed_connection_fails_pending_and_later_calls() {
        let (cdp, _paused, mut browser) = Browser::start();
        let leave = async {
            browser.request().await;
            drop(browser);
        };
        let (result, ()) = tokio::join!(cdp.call(None, "Page.enable", json!({})), leave);
        assert!(matches!(result, Err(Error::Gone)));
        assert!(matches!(
            cdp.call(None, "Page.enable", json!({})).await,
            Err(Error::Gone)
        ));
        assert!(cdp.events().is_none());
    }
}
