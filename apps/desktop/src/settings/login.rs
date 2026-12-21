use std::collections::VecDeque;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::Poll;
use std::time::{Duration, Instant};

use rune::Waker;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::{Builder, Runtime};
use tokio::sync::Notify;
use tokio::task::JoinSet;
use tokio::time::{sleep, sleep_until, timeout};
use url::{Host, Url};

#[cfg(test)]
pub mod tests;

pub const LIFETIME: Duration = Duration::from_secs(10 * 60);
const REQUEST_TIME: Duration = Duration::from_secs(5);
const PROBE_TIME: Duration = Duration::from_millis(50);
const ACCEPT_RETRY: Duration = Duration::from_secs(1);
const MAX_REQUEST: usize = 64 * 1024;

#[derive(Default)]
pub struct Logins {
    waker: Option<Waker>,
    catcher: Option<Catcher>,
    returned: Returned,
}

type Returned = Arc<Mutex<VecDeque<String>>>;

#[derive(Debug, PartialEq, Eq)]
pub struct Unavailable {
    port: u16,
    busy: bool,
}

impl std::fmt::Display for Unavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let port = self.port;
        if self.busy {
            write!(f, "El puerto {port} está ocupado en esta computadora")
        } else {
            write!(f, "No se pudo usar el puerto {port} de esta computadora")
        }
    }
}

impl Logins {
    pub fn wake_with(&mut self, waker: Waker) {
        self.waker = Some(waker);
    }

    pub fn expect(&mut self, authorization: &str, lifetime: Duration) -> Result<(), Unavailable> {
        let Some(login) = Login::new(authorization, Instant::now() + lifetime) else {
            return Ok(());
        };
        let port = login.port;
        let unclaimed = match &self.catcher {
            Some(catcher) if catcher.port == port => catcher.shared.add(login),
            _ => Some(login),
        };
        let Some(login) = unclaimed else {
            return Ok(());
        };
        self.catcher = None;
        let shared = Arc::new(Shared {
            logins: Mutex::new(Some(vec![login])),
            changed: Notify::new(),
            returned: Arc::clone(&self.returned),
            waker: self.waker.clone(),
        });
        let catcher = Catcher::open(port, shared).map_err(|error| Unavailable {
            port,
            busy: error.kind() == io::ErrorKind::AddrInUse,
        })?;
        self.catcher = Some(catcher);
        Ok(())
    }

    pub fn keep(&self, wanted: impl Fn(&str) -> bool) {
        if let Some(catcher) = &self.catcher {
            catcher.shared.keep(|login| wanted(&login.authorization));
        }
    }

    pub fn returned(&self) -> Option<String> {
        lock(&self.returned).pop_front()
    }
}

struct Login {
    authorization: String,
    redirect: Url,
    port: u16,
    state: String,
    until: Instant,
}

impl Login {
    fn new(authorization: &str, until: Instant) -> Option<Self> {
        let url = Url::parse(authorization).ok()?;
        let redirect = Url::parse(&parameter(&url, "redirect_uri")?).ok()?;
        if redirect.scheme() != "http" || !is_loopback(&redirect) {
            return None;
        }
        Some(Self {
            authorization: authorization.into(),
            port: redirect.port_or_known_default()?,
            state: parameter(&url, "state")?,
            redirect,
            until,
        })
    }

    fn callback(&self, target: &str) -> Option<String> {
        let (path, query) = target.split_once('?')?;
        let mut url = self.redirect.clone();
        url.set_query(Some(query));
        let matches = path == self.redirect.path() && parameter(&url, "state")? == self.state;
        matches.then(|| url.into())
    }
}

fn parameter(url: &Url, name: &str) -> Option<String> {
    let mut values = url.query_pairs().filter(|(key, _)| key == name);
    let (_, value) = values.next()?;
    values.next().is_none().then(|| value.into_owned())
}

fn is_loopback(url: &Url) -> bool {
    match url.host() {
        Some(Host::Domain(host)) => host == "localhost",
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

pub fn is_elsewhere(daemon: &str) -> bool {
    let Ok(url) = Url::parse(daemon) else {
        return false;
    };
    let ip: Option<IpAddr> = match url.host() {
        Some(Host::Ipv4(ip)) => Some(ip.into()),
        Some(Host::Ipv6(ip)) => Some(ip.into()),
        _ => None,
    };
    let ours = ip.is_some_and(|ip| UdpSocket::bind((ip, 0)).is_ok());
    !ours && !is_loopback(&url)
}

struct Catcher {
    port: u16,
    shared: Arc<Shared>,
}

impl Catcher {
    fn open(port: u16, shared: Arc<Shared>) -> io::Result<Self> {
        let runtime = Builder::new_current_thread().enable_all().build()?;
        let listeners = {
            let _context = runtime.enter();
            bind(port)?
        };
        let serving = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("vendor-login".into())
            .spawn(move || serve(&runtime, listeners, &serving))?;
        Ok(Self { port, shared })
    }
}

impl Drop for Catcher {
    fn drop(&mut self) {
        self.shared.keep(|_| false);
    }
}

fn shadows_another_listener(address: SocketAddr) -> bool {
    cfg!(target_os = "macos") && std::net::TcpStream::connect_timeout(&address, PROBE_TIME).is_ok()
}

fn bind(port: u16) -> io::Result<Vec<TcpListener>> {
    let hosts: [IpAddr; 2] = [Ipv4Addr::LOCALHOST.into(), Ipv6Addr::LOCALHOST.into()];
    let mut listeners = Vec::new();
    let mut failure = None;
    for address in hosts.map(|host| SocketAddr::new(host, port)) {
        if shadows_another_listener(address) {
            return Err(io::ErrorKind::AddrInUse.into());
        }
        match std::net::TcpListener::bind(address) {
            Ok(listener) => {
                listener.set_nonblocking(true)?;
                listeners.push(TcpListener::from_std(listener)?);
            }
            Err(error) if error.kind() == io::ErrorKind::AddrInUse => return Err(error),
            Err(error) => failure = Some(error),
        }
    }
    match failure {
        Some(error) if listeners.is_empty() => Err(error),
        _ => Ok(listeners),
    }
}

struct Shared {
    logins: Mutex<Option<Vec<Login>>>,
    changed: Notify,
    returned: Returned,
    waker: Option<Waker>,
}

impl Shared {
    fn add(&self, login: Login) -> Option<Login> {
        let mut logins = lock(&self.logins);
        let Some(open) = logins.as_mut() else {
            return Some(login);
        };
        open.retain(|x| x.state != login.state);
        open.push(login);
        self.changed.notify_one();
        None
    }

    fn keep(&self, wanted: impl Fn(&Login) -> bool) {
        if let Some(open) = lock(&self.logins).as_mut() {
            let before = open.len();
            open.retain(wanted);
            if open.len() < before {
                self.changed.notify_one();
            }
        }
    }

    fn claim(&self, target: &str) -> Option<String> {
        let mut logins = lock(&self.logins);
        let open = logins.as_mut()?;
        let now = Instant::now();
        let (at, callback) = open.iter().enumerate().find_map(|(at, login)| {
            let callback = login.callback(target).filter(|_| login.until > now)?;
            Some((at, callback))
        })?;
        open.remove(at);
        self.changed.notify_one();
        Some(callback)
    }

    fn next_expiry(&self, listeners: &mut Vec<TcpListener>) -> Option<Instant> {
        let mut logins = lock(&self.logins);
        let now = Instant::now();
        let open = logins.as_mut()?;
        open.retain(|login| login.until > now);
        let next = open.iter().map(|login| login.until).min();
        if next.is_none() {
            listeners.clear();
            *logins = None;
        }
        next
    }

    fn hand_over(&self, callback: String) {
        lock(&self.returned).push_back(callback);
        if let Some(wake) = &self.waker {
            wake();
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn serve(runtime: &Runtime, mut listeners: Vec<TcpListener>, shared: &Arc<Shared>) {
    runtime.block_on(async {
        let mut answers = JoinSet::new();
        while let Some(expiry) = shared.next_expiry(&mut listeners) {
            tokio::select! {
                accepted = accept(&listeners) => match accepted {
                    Ok(stream) => {
                        answers.spawn(answer(stream, Arc::clone(shared)));
                    }
                    Err(_) => sleep(ACCEPT_RETRY).await,
                },
                () = shared.changed.notified() => {}
                () = sleep_until(expiry.into()) => {}
            }
        }
        while answers.join_next().await.is_some() {}
    });
}

async fn accept(listeners: &[TcpListener]) -> io::Result<TcpStream> {
    std::future::poll_fn(|cx| {
        for listener in listeners {
            if let Poll::Ready(accepted) = listener.poll_accept(cx) {
                return Poll::Ready(accepted.map(|(stream, _)| stream));
            }
        }
        Poll::Pending
    })
    .await
}

async fn answer(mut stream: TcpStream, shared: Arc<Shared>) {
    let Ok(Ok(target)) = timeout(REQUEST_TIME, requested(&mut stream)).await else {
        return;
    };
    let callback = target.and_then(|target| shared.claim(&target));
    let page = page(callback.is_some());
    if let Some(callback) = callback {
        shared.hand_over(callback);
    }
    let sent = async {
        stream.write_all(page.as_bytes()).await?;
        stream.shutdown().await
    };
    let _ = timeout(REQUEST_TIME, sent).await;
}

async fn requested(stream: &mut TcpStream) -> io::Result<Option<String>> {
    let mut request = Vec::new();
    while !request.windows(4).any(|end| end == b"\r\n\r\n") {
        let read = stream.read_buf(&mut request).await?;
        if read == 0 || request.len() > MAX_REQUEST {
            return Ok(None);
        }
    }
    let head = String::from_utf8_lossy(&request);
    let line = head.lines().next().unwrap_or_default();
    let target = line
        .strip_prefix("GET ")
        .and_then(|rest| rest.split_once(' '));
    Ok(target.map(|(target, _)| target.into()))
}

fn page(accepted: bool) -> String {
    let (status, title, text) = if accepted {
        (
            "200 OK",
            "Vuelve a Mango Harness",
            "Ya puedes cerrar esta pestaña.",
        )
    } else {
        (
            "404 Not Found",
            "Este enlace no es válido",
            "Vuelve a Mango Harness y pulsa Autorizar otra vez.",
        )
    };
    let body = format!(
        "<!doctype html><html lang=\"es\"><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width\"><title>{title}</title>\
         <style>:root{{color-scheme:light dark}}body{{font:16px/1.5 system-ui,sans-serif;\
         display:grid;place-content:center;min-height:90vh;text-align:center}}\
         h1{{font-size:20px;margin:0}}p{{margin:4px 0;opacity:.7}}</style>\
         <h1>{title}</h1><p>{text}</p></html>"
    );
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\
         Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    )
}
