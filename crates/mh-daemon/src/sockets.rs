use std::collections::HashMap;
use std::io;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use axum::extract::connect_info::Connected;
use axum::serve::{IncomingStream, Listener};
use mh_protocol::settings::Device;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;
use tokio_util::sync::{CancellationToken, DropGuard, WaitForCancellationFutureOwned};

use crate::auth::Caller;

#[derive(Default)]
pub struct CallerSockets(Mutex<HashMap<Caller, HashMap<u64, CancellationToken>>>);

#[derive(Clone)]
pub struct Connection {
    number: u64,
    cut: CancellationToken,
    heard: Arc<AtomicBool>,
    sent: Arc<AtomicU64>,
}

pub struct CuttableListener(pub TcpListener);

pub struct CuttableStream {
    tcp: TcpStream,
    connection: Connection,
    read_cut: Pin<Box<WaitForCancellationFutureOwned>>,
    write_cut: Pin<Box<WaitForCancellationFutureOwned>>,
    _forget_when_closed: DropGuard,
}

impl CallerSockets {
    pub fn assign(&self, caller: &Caller, connection: &Connection) {
        let mut callers = self.0.lock().expect("no code panics with the sockets");
        callers.retain(|_, sockets| {
            sockets.retain(|number, cut| *number != connection.number && !cut.is_cancelled());
            !sockets.is_empty()
        });
        if *caller != Caller::Owner {
            let sockets = callers.entry(caller.clone()).or_default();
            sockets.insert(connection.number, connection.cut.clone());
        }
    }

    pub fn keep_paired(&self, paired: &[Device]) {
        self.cut_if(|caller| match caller {
            Caller::Device(id) => !paired.iter().any(|device| device.id == *id),
            Caller::Owner | Caller::Agent { .. } => false,
        });
    }

    pub fn cut(&self, revoked: &Caller) {
        self.cut_if(|caller| caller == revoked);
    }

    fn cut_if(&self, revoked: impl Fn(&Caller) -> bool) {
        let mut callers = self.0.lock().expect("no code panics with the sockets");
        for (_, sockets) in callers.extract_if(|caller, _| revoked(caller)) {
            sockets.into_values().for_each(|cut| cut.cancel());
        }
    }
}

impl CuttableStream {
    fn new(tcp: TcpStream) -> Self {
        let connection = Connection::new();
        let cut = &connection.cut;
        Self {
            tcp,
            read_cut: Box::pin(cut.clone().cancelled_owned()),
            write_cut: Box::pin(cut.clone().cancelled_owned()),
            _forget_when_closed: cut.clone().drop_guard(),
            connection,
        }
    }

    fn count_sent(
        &mut self,
        write: impl FnOnce(Pin<&mut TcpStream>) -> Poll<io::Result<usize>>,
    ) -> Poll<io::Result<usize>> {
        let written = write(Pin::new(&mut self.tcp));
        if let Poll::Ready(Ok(bytes)) = written {
            let sent = &self.connection.sent;
            sent.fetch_add(bytes as u64, Ordering::Relaxed);
        }
        written
    }
}

impl Connection {
    pub fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self {
            number: NEXT.fetch_add(1, Ordering::Relaxed),
            cut: CancellationToken::new(),
            heard: Arc::default(),
            sent: Arc::default(),
        }
    }

    pub async fn is_cut(&self) {
        self.cut.cancelled().await;
    }

    pub fn was_heard(&self) -> bool {
        self.heard.swap(false, Ordering::Relaxed)
    }

    pub async fn while_it_moves<T>(
        &self,
        limit: Duration,
        sending: impl Future<Output = T>,
    ) -> Option<T> {
        tokio::pin!(sending);
        loop {
            let before = self.sent.load(Ordering::Relaxed);
            if let Ok(output) = timeout(limit, &mut sending).await {
                return Some(output);
            }
            if self.sent.load(Ordering::Relaxed) == before {
                return None;
            }
        }
    }
}

fn check(
    cut: &mut Pin<Box<WaitForCancellationFutureOwned>>,
    cx: &mut Context<'_>,
) -> io::Result<()> {
    if cut.as_mut().poll(cx).is_ready() {
        return Err(io::ErrorKind::ConnectionAborted.into());
    }
    Ok(())
}

impl Listener for CuttableListener {
    type Io = CuttableStream;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (CuttableStream, SocketAddr) {
        let (tcp, addr) = Listener::accept(&mut self.0).await;
        if let Err(error) = tcp.set_nodelay(true) {
            tracing::warn!(%error, "cannot disable Nagle's algorithm");
        }
        (CuttableStream::new(tcp), addr)
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.0.local_addr()
    }
}

impl Connected<IncomingStream<'_, CuttableListener>> for Connection {
    fn connect_info(stream: IncomingStream<'_, CuttableListener>) -> Self {
        stream.io().connection.clone()
    }
}

impl AsyncRead for CuttableStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        check(&mut this.read_cut, cx)?;
        let filled = buf.filled().len();
        let read = Pin::new(&mut this.tcp).poll_read(cx, buf);
        if buf.filled().len() > filled {
            this.connection.heard.store(true, Ordering::Relaxed);
        }
        read
    }
}

impl AsyncWrite for CuttableStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        check(&mut this.write_cut, cx)?;
        this.count_sent(|tcp| tcp.poll_write(cx, buf))
    }

    fn poll_write_vectored(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        check(&mut this.write_cut, cx)?;
        this.count_sent(|tcp| tcp.poll_write_vectored(cx, bufs))
    }

    fn is_write_vectored(&self) -> bool {
        self.tcp.is_write_vectored()
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().tcp).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().tcp).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::time::{Instant, sleep};

    use super::*;

    async fn connected() -> (CuttableStream, TcpStream) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let mut listener = CuttableListener(listener);
        let (accepted, peer) = tokio::join!(listener.accept(), TcpStream::connect(addr));
        (accepted.0, peer.unwrap())
    }

    fn phone(id: &str) -> Caller {
        Caller::Device(id.into())
    }

    fn paired(id: &str) -> Device {
        Device {
            id: id.into(),
            ..Device::default()
        }
    }

    #[tokio::test]
    async fn a_cut_wakes_a_waiting_reader_and_a_blocked_writer() {
        let (stream, mut peer) = connected().await;
        let sockets = CallerSockets::default();
        sockets.assign(&phone("a"), &stream.connection);
        let (mut reader, mut writer) = tokio::io::split(stream);
        let reading = tokio::spawn(async move { reader.read_u8().await });
        let writing = tokio::spawn(async move {
            loop {
                writer.write_all(&[0; 64 << 10]).await?;
            }
            #[allow(unreachable_code)]
            io::Result::Ok(())
        });
        peer.read_u8().await.unwrap();
        sockets.cut(&phone("a"));
        for ended in [reading.await.unwrap().err(), writing.await.unwrap().err()] {
            assert_eq!(ended.unwrap().kind(), io::ErrorKind::ConnectionAborted);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_send_goes_on_while_its_bytes_move() {
        let limit = Duration::from_secs(10);
        let connection = Connection::new();
        let slow = async {
            for _ in 0..5 {
                sleep(limit * 9 / 10).await;
                connection.sent.fetch_add(1, Ordering::Relaxed);
            }
        };
        assert!(connection.while_it_moves(limit, slow).await.is_some());

        let started = Instant::now();
        let stuck = std::future::pending::<()>();
        assert!(connection.while_it_moves(limit, stuck).await.is_none());
        assert_eq!(started.elapsed(), limit);
    }

    #[tokio::test]
    async fn only_the_revoked_caller_loses_its_sockets() {
        let sockets = CallerSockets::default();
        let (first, _peer) = connected().await;
        let (second, _peer) = connected().await;
        let (other, _peer) = connected().await;
        let (pooled, _peer) = connected().await;
        sockets.assign(&phone("a"), &first.connection);
        sockets.assign(&phone("a"), &second.connection);
        sockets.assign(&phone("b"), &other.connection);
        sockets.assign(&phone("a"), &pooled.connection);
        sockets.assign(&Caller::Owner, &pooled.connection);
        let is_cut = |stream: &CuttableStream| stream.connection.cut.is_cancelled();

        sockets.keep_paired(&[paired("a"), paired("b")]);
        assert!(!is_cut(&first));
        sockets.keep_paired(&[paired("b")]);
        assert!(is_cut(&first) && is_cut(&second));
        assert!(!is_cut(&other) && !is_cut(&pooled));
        sockets.cut(&phone("b"));
        assert!(is_cut(&other) && !is_cut(&pooled));

        let (agent, _peer) = connected().await;
        let nico = |grant| Caller::Agent {
            id: "nico".into(),
            grant,
        };
        sockets.assign(&nico(2), &agent.connection);
        sockets.keep_paired(&[]);
        sockets.cut(&nico(1));
        assert!(!is_cut(&agent));
        sockets.cut(&nico(2));
        assert!(is_cut(&agent));
    }
}
