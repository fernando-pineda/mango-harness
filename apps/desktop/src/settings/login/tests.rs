use std::io::{Read, Write};
use std::sync::mpsc::{Receiver, channel};

use super::*;

const PATIENCE: Duration = Duration::from_secs(10);

pub fn authorization(port: u16, state: &str) -> String {
    let redirect = format!("http://localhost:{port}/oauth/callback");
    let parameters = [("redirect_uri", redirect.as_str()), ("state", state)];
    Url::parse_with_params("https://vendor.example/authorize", parameters)
        .unwrap()
        .into()
}

pub fn expect_on_a_free_port(logins: &mut Logins, state: &str, lifetime: Duration) -> u16 {
    loop {
        let probe = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = probe.local_addr().unwrap().port();
        drop(probe);
        if logins
            .expect(&authorization(port, state), lifetime, Lang::Es)
            .is_ok()
        {
            return port;
        }
    }
}

pub fn woken_by(logins: &mut Logins) -> Receiver<()> {
    let (sender, woken) = channel();
    logins.wake_with(Arc::new(move || sender.send(()).unwrap_or_default()));
    woken
}

pub fn visit(host: IpAddr, port: u16, target: &str) -> String {
    let mut stream = std::net::TcpStream::connect((host, port)).unwrap();
    stream.set_read_timeout(Some(PATIENCE)).unwrap();
    write!(
        stream,
        "GET {target} HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n"
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

pub fn closes(port: u16) -> bool {
    let limit = Instant::now() + PATIENCE;
    while Instant::now() < limit {
        if bind_once(port).is_ok() {
            return true;
        }
        std::thread::yield_now();
    }
    false
}

fn bind_once(port: u16) -> io::Result<std::net::TcpListener> {
    std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port))
}

fn local_hosts() -> impl Iterator<Item = IpAddr> {
    let hosts: [IpAddr; 2] = [Ipv4Addr::LOCALHOST.into(), Ipv6Addr::LOCALHOST.into()];
    hosts
        .into_iter()
        .filter(|host| std::net::TcpListener::bind((*host, 0)).is_ok())
}

#[test]
fn the_browser_return_is_handed_over_once_and_the_port_closes() {
    for host in local_hosts() {
        let mut logins = Logins::default();
        let woken = woken_by(&mut logins);
        let port = expect_on_a_free_port(&mut logins, "s1", LIFETIME);
        let response = visit(host, port, "/oauth/callback?code=c%2F1&state=s1");
        assert!(response.starts_with("HTTP/1.1 200 OK\r\n"), "{response}");
        assert!(response.contains("Vuelve a Mango Harness"));
        assert!(!response.contains("s1"));
        woken.recv_timeout(PATIENCE).unwrap();
        let callback = format!("http://localhost:{port}/oauth/callback?code=c%2F1&state=s1");
        assert_eq!(logins.returned(), Some(callback));
        assert_eq!(logins.returned(), None);
        assert!(closes(port));
    }
}

#[test]
fn a_denied_login_is_handed_over_too() {
    let mut logins = Logins::default();
    let woken = woken_by(&mut logins);
    let port = expect_on_a_free_port(&mut logins, "s1", LIFETIME);
    let target = "/oauth/callback?error=access_denied&state=s1";
    visit(Ipv4Addr::LOCALHOST.into(), port, target);
    woken.recv_timeout(PATIENCE).unwrap();
    let callback = format!("http://localhost:{port}{target}");
    assert_eq!(logins.returned(), Some(callback));
}

#[test]
fn other_requests_are_refused_and_the_login_stays_open() {
    let mut logins = Logins::default();
    let woken = woken_by(&mut logins);
    let port = expect_on_a_free_port(&mut logins, "s1", LIFETIME);
    for target in [
        "/oauth/callback?code=c1&state=other",
        "/oauth/callback?code=c1&state=other&state=s1",
        "/oauth/callback?code=c1",
        "/oauth/callback",
        "/other?code=c1&state=s1",
        "/oauth/callback/?code=c1&state=s1",
    ] {
        let response = visit(Ipv4Addr::LOCALHOST.into(), port, target);
        assert!(response.starts_with("HTTP/1.1 404 "), "{target}");
        assert_eq!(logins.returned(), None, "{target}");
    }
    let target = "/oauth/callback?code=c1&state=s1";
    visit(Ipv4Addr::LOCALHOST.into(), port, target);
    woken.recv_timeout(PATIENCE).unwrap();
    assert!(logins.returned().is_some());
}

#[test]
fn logins_share_the_port_and_a_later_one_opens_it_again() {
    let mut logins = Logins::default();
    let woken = woken_by(&mut logins);
    let port = expect_on_a_free_port(&mut logins, "s1", LIFETIME);
    assert_eq!(
        logins.expect(&authorization(port, "s2"), LIFETIME, Lang::Es),
        Ok(())
    );
    let mut finish = |state: &str| {
        let target = format!("/oauth/callback?code=c&state={state}");
        visit(Ipv4Addr::LOCALHOST.into(), port, &target);
        woken.recv_timeout(PATIENCE).unwrap();
        assert!(logins.returned().is_some_and(|url| url.ends_with(state)));
        logins.expect(&authorization(port, "s3"), LIFETIME, Lang::Es)
    };
    assert_eq!(finish("s2"), Ok(()));
    assert_eq!(finish("s1"), Ok(()));
    assert_eq!(finish("s3"), Ok(()));
    assert_eq!(finish("s3"), Ok(()));
}

#[test]
fn a_busy_port_is_reported() {
    for host in local_hosts() {
        let taken = std::net::TcpListener::bind((host, 0)).unwrap();
        let port = taken.local_addr().unwrap().port();
        let refused = Logins::default().expect(&authorization(port, "s1"), LIFETIME, Lang::Es);
        let refused = refused.unwrap_err();
        assert_eq!(refused, Unavailable { port, busy: true });
        assert_eq!(
            refused.text(Lang::Es),
            format!("El puerto {port} está ocupado en esta computadora")
        );
    }
}

#[test]
fn an_expired_login_closes_the_port_by_itself() {
    let mut logins = Logins::default();
    let port = expect_on_a_free_port(&mut logins, "s1", Duration::from_millis(20));
    assert!(closes(port));
    assert_eq!(logins.returned(), None);
}

fn sharing(logins: Vec<Login>) -> Shared {
    Shared {
        logins: Mutex::new(Some(logins)),
        changed: Notify::new(),
        returned: Returned::default(),
        waker: None,
        lang: Lang::Es,
    }
}

#[test]
fn a_return_after_the_expiry_is_refused() {
    let login = Login::new(&authorization(8080, "s1"), Instant::now()).unwrap();
    let shared = sharing(vec![login]);
    assert_eq!(shared.claim("/oauth/callback?code=c&state=s1"), None);
}

#[test]
fn the_port_is_released_before_a_later_login_has_to_open_it() {
    let runtime = Builder::new_current_thread().enable_all().build().unwrap();
    let _context = runtime.enter();
    let mut listeners = bind(0).unwrap();
    let shared = sharing(Vec::new());
    assert_eq!(shared.next_expiry(&mut listeners), None);
    assert!(listeners.is_empty());
    let later = Login::new(&authorization(8080, "s1"), Instant::now()).unwrap();
    assert!(shared.add(later).is_some());
}

#[test]
fn only_a_return_to_this_computer_is_awaited() {
    let until = Instant::now();
    for redirect in [
        "https://harness.example/oauth/callback",
        "https://localhost:8080/oauth/callback",
        "http://100.64.0.7:8080/oauth/callback",
        "http://localhost.evil.example:8080/oauth/callback",
    ] {
        let url = format!("https://vendor.example/authorize?state=s1&redirect_uri={redirect}");
        assert!(Login::new(&url, until).is_none(), "{redirect}");
    }
    let stateless = "https://vendor.example/authorize?redirect_uri=http://localhost:8080/callback";
    assert!(Login::new(stateless, until).is_none());
    assert_eq!(
        Login::new(&authorization(8080, "s1"), until).unwrap().port,
        8080
    );
}

#[test]
fn a_daemon_is_elsewhere_when_its_address_is_not_ours() {
    for (url, elsewhere) in [
        ("http://127.0.0.1:4870", false),
        ("http://localhost:4870", false),
        ("http://[::1]:4870", false),
        ("http://192.0.2.7:4870", true),
        ("https://harness.example", true),
    ] {
        assert_eq!(is_elsewhere(url), elsewhere, "{url}");
    }
}

#[test]
fn the_page_follows_the_language() {
    for (lang, accepted, refused) in [
        (
            Lang::En,
            "Go back to Mango Harness",
            "This link is not valid",
        ),
        (
            Lang::Es,
            "Vuelve a Mango Harness",
            "Este enlace no es válido",
        ),
    ] {
        let html = format!("<html lang=\"{}\">", lang.code());
        for (valid, title) in [(true, accepted), (false, refused)] {
            let page = page(lang, valid);
            assert!(page.contains(&html), "{page}");
            assert!(page.contains(&format!("<h1>{title}</h1>")), "{page}");
        }
    }
}
