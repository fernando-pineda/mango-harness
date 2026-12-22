use std::io;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::time::{Instant, timeout, timeout_at};
use tokio_tungstenite::tungstenite::{Error, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};

use crate::decode::Decoder;
use crate::wire::{self, ServerText};
use crate::{Frame, Input};

const CONNECTING: Duration = Duration::from_secs(5);
const PACE: Pace = Pace {
    retry: Duration::from_secs(1),
    silence: Duration::from_secs(5),
};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;
type Inbox = mpsc::UnboundedReceiver<Input>;

#[derive(Clone, Copy)]
struct Pace {
    retry: Duration,
    silence: Duration,
}

pub struct Stream(mpsc::UnboundedSender<Input>);

impl Stream {
    pub fn open(url: String, on_frame: impl FnMut(Frame) + Send + 'static) -> io::Result<Self> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let (inputs, inbox) = mpsc::unbounded_channel();
        std::thread::Builder::new()
            .name("browser-stream".into())
            .spawn(move || runtime.block_on(run(url, inbox, on_frame, PACE)))?;
        Ok(Self(inputs))
    }

    pub fn send(&self, input: Input) {
        let _ = self.0.send(input);
    }
}

enum End {
    Dropped,
    Disconnected,
}

async fn run(url: String, mut inbox: Inbox, mut on_frame: impl FnMut(Frame), pace: Pace) {
    loop {
        let connected = tokio::select! {
            () = abandoned(&mut inbox) => return,
            connected = timeout(CONNECTING, connect_async(&url)) => connected,
        };
        if let Ok(Ok((socket, _))) = connected
            && let Ok(End::Dropped) = view(socket, &mut inbox, &mut on_frame, pace.silence).await
        {
            return;
        }
        tokio::select! {
            () = abandoned(&mut inbox) => return,
            () = tokio::time::sleep(pace.retry) => {}
        }
    }
}

async fn abandoned(inbox: &mut Inbox) {
    while inbox.recv().await.is_some() {}
}

async fn view(
    mut socket: Socket,
    inbox: &mut Inbox,
    on_frame: &mut impl FnMut(Frame),
    silence: Duration,
) -> Result<End, Error> {
    let mut picture = Picture::default();
    let mut heard = Instant::now();
    socket.send(Message::text(wire::PLAY)).await?;
    loop {
        tokio::select! {
            input = inbox.recv() => match input {
                None => {
                    socket.close(None).await?;
                    return Ok(End::Dropped);
                }
                Some(input) => socket.send(Message::text(input.encode())).await?,
            },
            message = timeout_at(heard + silence, socket.next()) => {
                let Ok(Some(message)) = message else {
                    return Ok(End::Disconnected);
                };
                heard = Instant::now();
                match message? {
                    Message::Binary(data) => {
                        let Some(packet) = wire::video(&data) else {
                            continue;
                        };
                        let step = picture.advance(&packet);
                        socket.send(Message::text(wire::ack(packet.frame))).await?;
                        match step {
                            Step::Show(frame) => on_frame(frame),
                            Step::NeedKeyframe => {
                                socket.send(Message::text(wire::KEYFRAME)).await?;
                            }
                            Step::Wait => {}
                            Step::Broken => return Ok(End::Disconnected),
                        }
                    }
                    Message::Text(text) => match serde_json::from_str(&text) {
                        Ok(ServerText::Ping { s }) => {
                            socket.send(Message::text(wire::pong(s))).await?;
                        }
                        Ok(ServerText::Hello) => picture = Picture::default(),
                        Ok(ServerText::Close) => return Ok(End::Disconnected),
                        Ok(ServerText::Other) | Err(_) => {}
                    },
                    Message::Close(_) => return Ok(End::Disconnected),
                    _ => {}
                }
            }
        }
    }
}

enum Step {
    Show(Frame),
    NeedKeyframe,
    Wait,
    Broken,
}

#[derive(Default)]
struct Picture {
    decoder: Option<Decoder>,
    asked: bool,
}

impl Picture {
    fn advance(&mut self, packet: &wire::VideoPacket) -> Step {
        if packet.key && self.decoder.is_none() {
            self.decoder = Decoder::new().ok();
        }
        let decoded = self.decoder.as_mut().map(|d| d.decode(packet.data));
        match decoded {
            Some(Ok(Some(frame))) => {
                self.asked = false;
                Step::Show(frame)
            }
            _ if packet.key => Step::Broken,
            Some(Ok(None)) => Step::Wait,
            Some(Err(_)) | None => {
                self.decoder = None;
                if std::mem::replace(&mut self.asked, true) {
                    Step::Wait
                } else {
                    Step::NeedKeyframe
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;
    use tokio_tungstenite::accept_async;

    const KEY: &[u8] = include_bytes!("../fixtures/key.h264");
    const DELTA: &[u8] = include_bytes!("../fixtures/delta.h264");
    const HELLO: &str = r#"{"t":"hello","w":64,"h":48}"#;

    struct Server(WebSocketStream<TcpStream>);

    impl Server {
        async fn accept(listener: &TcpListener) -> Self {
            let (tcp, _) = listener.accept().await.unwrap();
            Self(accept_async(tcp).await.unwrap())
        }

        async fn text(&mut self, text: &str) {
            self.0.send(Message::text(text)).await.unwrap();
        }

        async fn video(&mut self, key: bool, frame: u32, data: &[u8]) {
            let mut message = vec![1, u8::from(key)];
            message.extend(frame.to_be_bytes());
            message.extend([0, 0, 0, 0, 0, 0, 1, 0, 0, 0]);
            message.extend(data);
            self.0.send(Message::binary(message)).await.unwrap();
        }

        async fn next(&mut self) -> String {
            self.0
                .next()
                .await
                .unwrap()
                .unwrap()
                .into_text()
                .unwrap()
                .to_string()
        }
    }

    async fn connect(
        pace: Pace,
    ) -> (
        TcpListener,
        mpsc::UnboundedSender<Input>,
        mpsc::UnboundedReceiver<Frame>,
    ) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}/stream", listener.local_addr().unwrap());
        let (inputs, inbox) = mpsc::unbounded_channel();
        let (shown, frames) = mpsc::unbounded_channel();
        tokio::spawn(run(url, inbox, move |f| shown.send(f).unwrap(), pace));
        (listener, inputs, frames)
    }

    #[tokio::test]
    async fn plays_acknowledges_and_answers_pings() {
        let (listener, _inputs, mut frames) = connect(PACE).await;
        let mut server = Server::accept(&listener).await;
        assert_eq!(server.next().await, "v,1");
        server.text(HELLO).await;
        server.video(true, 7, KEY).await;
        assert_eq!(server.next().await, "a,7");
        assert_eq!(frames.recv().await.unwrap().width, 64);
        server.text(r#"{"t":"ping","s":42}"#).await;
        assert_eq!(server.next().await, "po,42");
    }

    #[tokio::test]
    async fn asks_once_for_a_keyframe_when_joining_midway() {
        let (listener, _inputs, mut frames) = connect(PACE).await;
        let mut server = Server::accept(&listener).await;
        assert_eq!(server.next().await, "v,1");
        server.video(false, 1, DELTA).await;
        server.video(false, 2, DELTA).await;
        server.video(true, 3, KEY).await;
        let mut heard = Vec::new();
        for _ in 0..4 {
            heard.push(server.next().await);
        }
        assert_eq!(heard, ["a,1", "kf", "a,2", "a,3"]);
        assert_eq!(frames.recv().await.unwrap().height, 48);
    }

    #[tokio::test]
    async fn connects_again_when_a_keyframe_is_broken() {
        let (listener, _inputs, mut frames) = connect(Pace {
            retry: Duration::ZERO,
            ..PACE
        })
        .await;
        let mut server = Server::accept(&listener).await;
        assert_eq!(server.next().await, "v,1");
        server.video(true, 1, &KEY[..KEY.len() / 2]).await;
        let mut server = Server::accept(&listener).await;
        assert_eq!(server.next().await, "v,1");
        server.video(true, 1, KEY).await;
        assert_eq!(frames.recv().await.unwrap().width, 64);
    }

    #[tokio::test]
    async fn sends_input() {
        let (listener, inputs, _frames) = connect(PACE).await;
        let mut server = Server::accept(&listener).await;
        assert_eq!(server.next().await, "v,1");
        inputs.send(Input::Move { x: 3, y: 5 }).unwrap();
        assert_eq!(server.next().await, "m,3,5");
    }

    #[tokio::test]
    async fn connects_again_when_the_server_leaves_or_goes_silent() {
        let (listener, inputs, _frames) = connect(Pace {
            retry: Duration::ZERO,
            silence: Duration::from_millis(50),
        })
        .await;
        let mut left = Server::accept(&listener).await;
        assert_eq!(left.next().await, "v,1");
        drop(left);
        let mut silent = Server::accept(&listener).await;
        assert_eq!(silent.next().await, "v,1");
        tokio::spawn(async move {
            while inputs.send(Input::Move { x: 1, y: 1 }).is_ok() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        });
        let mut last = Server::accept(&listener).await;
        assert_eq!(last.next().await, "v,1");
    }

    #[tokio::test]
    async fn dropping_the_handle_closes_the_socket() {
        let (listener, inputs, _frames) = connect(PACE).await;
        let mut server = Server::accept(&listener).await;
        assert_eq!(server.next().await, "v,1");
        drop(inputs);
        assert!(matches!(server.0.next().await, Some(Ok(Message::Close(_)))));
    }
}
