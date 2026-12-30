use std::collections::{BTreeMap, HashMap, HashSet};
use std::future::Future;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use mh_net::NetInterface;
use serde::Deserialize;
use tokio::io::AsyncReadExt;
use tokio::net::TcpListener;
use tokio::process::Command;

const CLI_TIMEOUT: Duration = Duration::from_secs(2);
const MAX_CLI_STDOUT_BYTES: u64 = 256 * 1024;
const MAGIC_DNS_V4: Ipv4Addr = Ipv4Addr::new(100, 100, 100, 100);

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Controls automatic Tailscale discovery and dynamic listener binding.
#[derive(Clone, Debug, Default)]
pub enum TailscaleMode {
    /// Disabled (explicit `public_url`, explicit non-loopback `bind`, or isolated tests).
    #[default]
    Disabled,
    /// Automatically detect Tailscale on boot and on-demand when pairing.
    Auto,
    /// Injectable probe for deterministic tests.
    Custom(Arc<dyn TailscaleProbe>),
}

impl TailscaleMode {
    pub(crate) fn probe(&self) -> Option<Arc<dyn TailscaleProbe>> {
        match self {
            Self::Disabled => None,
            Self::Auto => Some(Arc::new(SystemTailscaleProbe)),
            Self::Custom(probe) => Some(probe.clone()),
        }
    }
}

/// Result of inspecting the machine for an active Tailscale endpoint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TailscaleDiscovery {
    /// Verified `tailscale serve` HTTPS URL already proxying the local daemon port.
    ServeHttps { url: String },
    /// Verified Tailscale IP address(es) to bind directly (IPv4 preferred before IPv6).
    DirectIps(Vec<IpAddr>),
    /// Tailscale CLI is present, but Tailscale is stopped / signed out / not running.
    NotConnected { backend_state: String },
    /// Tailscale was not detected on this computer.
    NotDetected,
}

/// Failure when ensuring a reachable Tailscale endpoint for phone pairing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TailscaleError {
    NotDetected,
    NotConnected,
    BindFailed,
}

pub trait TailscaleProbe: Send + Sync + std::fmt::Debug {
    fn discover(&self, local_port: u16) -> BoxFuture<'_, TailscaleDiscovery>;

    fn bind(&self, addr: SocketAddr) -> BoxFuture<'_, std::io::Result<TcpListener>> {
        Box::pin(async move { TcpListener::bind(addr).await })
    }
}

#[derive(Debug)]
struct SystemTailscaleProbe;

impl TailscaleProbe for SystemTailscaleProbe {
    fn discover(&self, local_port: u16) -> BoxFuture<'_, TailscaleDiscovery> {
        Box::pin(async move { discover_system(local_port).await })
    }
}

/// Returns true strictly for Tailscale CGNAT IPv4 addresses (`100.64.0.0/10`),
/// excluding MagicDNS (`100.100.100.100`).
pub fn is_tailscale_ipv4(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    a == 100 && (b & 0xc0) == 64 && ip != MAGIC_DNS_V4
}

/// Returns true strictly for Tailscale ULA IPv6 addresses (`fd7a:115c:a1e0::/48`).
pub fn is_tailscale_ipv6(ip: Ipv6Addr) -> bool {
    let [s0, s1, s2, ..] = ip.segments();
    s0 == 0xfd7a && s1 == 0x115c && s2 == 0xa1e0
}

/// Returns true strictly for Tailscale IPv4 (`100.64.0.0/10`) or Tailscale ULA IPv6
/// (`fd7a:115c:a1e0::/48`). Rejects LAN, public, loopback, unspecified, link-local,
/// and non-Tailscale ULA/IPv4-mapped addresses.
pub fn is_tailscale_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_tailscale_ipv4(v4),
        IpAddr::V6(v6) => is_tailscale_ipv6(v6),
    }
}

fn is_tailscale_tunnel_name(name: &str, os: &str) -> bool {
    match os {
        "macos" => name.starts_with("utun"),
        "linux" => name.starts_with("tailscale"),
        _ => name.starts_with("tailscale") || name.starts_with("utun"),
    }
}

async fn discover_system(local_port: u16) -> TailscaleDiscovery {
    let ifaces_fut = tokio::task::spawn_blocking(mh_net::list_interfaces);
    let cli_bin = find_tailscale_cli();
    let cli_fut = async {
        let Some(bin) = cli_bin.as_deref() else {
            return (None, None);
        };
        let (status_raw, serve_raw) = tokio::join!(
            run_cli(bin, &["status", "--json", "--peers=false"]),
            run_cli(bin, &["serve", "status", "--json"]),
        );
        (status_raw, serve_raw)
    };

    let (ifaces_res, (status_raw, serve_raw)) = tokio::join!(ifaces_fut, cli_fut);
    let interfaces = match ifaces_res {
        Ok(Ok(list)) => list,
        Ok(Err(error)) => {
            tracing::debug!(%error, "cannot enumerate network interfaces for Tailscale");
            Vec::new()
        }
        Err(error) => {
            tracing::debug!(%error, "network interface enumeration task failed");
            Vec::new()
        }
    };

    let cli_status = status_raw.as_deref().and_then(parse_cli_status);
    let serve_url = match cli_status.as_ref() {
        Some(status)
            if status
                .backend_state
                .as_deref()
                .is_some_and(|s| s.eq_ignore_ascii_case("Running")) =>
        {
            status.dns_name.as_deref().and_then(|expected_dns| {
                serve_raw
                    .as_deref()
                    .and_then(|raw| parse_serve_https_url(raw, local_port, Some(expected_dns)))
            })
        }
        _ => None,
    };

    resolve_discovery(
        &interfaces,
        cli_status.as_ref(),
        serve_url,
        std::env::consts::OS,
    )
}

fn find_tailscale_cli() -> Option<PathBuf> {
    let fixed: &[&str] = if cfg!(target_os = "macos") {
        &[
            "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
            "/opt/homebrew/bin/tailscale",
            "/usr/local/bin/tailscale",
        ]
    } else {
        &["/usr/bin/tailscale", "/usr/local/bin/tailscale"]
    };
    for candidate in fixed {
        let path = Path::new(candidate);
        if is_executable_file(path) {
            return Some(path.to_path_buf());
        }
    }
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        if !dir.is_absolute() {
            continue;
        }
        let candidate = dir.join("tailscale");
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

async fn run_cli(bin: &Path, args: &[&str]) -> Option<String> {
    let mut child = Command::new(bin)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let outcome = tokio::time::timeout(CLI_TIMEOUT, async {
        let mut buf = Vec::new();
        let read_res = (&mut stdout)
            .take(MAX_CLI_STDOUT_BYTES + 1)
            .read_to_end(&mut buf)
            .await;
        drop(stdout);
        let status = child.wait().await;
        (read_res, status, buf)
    })
    .await;
    match outcome {
        Ok((Ok(_), Ok(status), buf))
            if status.success() && (buf.len() as u64) <= MAX_CLI_STDOUT_BYTES =>
        {
            String::from_utf8(buf).ok()
        }
        Ok(_) => None,
        Err(_) => {
            tracing::debug!(bin = %bin.display(), ?args, "tailscale CLI timed out");
            None
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CliStatus {
    pub backend_state: Option<String>,
    pub self_ips: Vec<IpAddr>,
    pub dns_name: Option<String>,
}

#[derive(Deserialize)]
struct RawCliStatus {
    #[serde(rename = "BackendState")]
    backend_state: Option<String>,
    #[serde(rename = "Self")]
    self_node: Option<RawSelfNode>,
}

#[derive(Deserialize)]
struct RawSelfNode {
    #[serde(rename = "TailscaleIPs")]
    tailscale_ips: Option<Vec<String>>,
    #[serde(rename = "DNSName")]
    dns_name: Option<String>,
}

pub(crate) fn parse_cli_status(raw: &str) -> Option<CliStatus> {
    let parsed: RawCliStatus = serde_json::from_str(raw).ok()?;
    let mut self_ips = Vec::new();
    let mut dns_name = None;
    if let Some(node) = parsed.self_node {
        if let Some(ips) = node.tailscale_ips {
            for s in ips {
                if let Ok(ip) = s.trim().parse::<IpAddr>()
                    && is_tailscale_ip(ip)
                    && !self_ips.contains(&ip)
                {
                    self_ips.push(ip);
                }
            }
        }
        if let Some(dns) = node.dns_name {
            let trimmed = dns.trim();
            let clean = trimmed
                .strip_suffix('.')
                .unwrap_or(trimmed)
                .to_ascii_lowercase();
            if is_valid_ts_net_host(&clean) {
                dns_name = Some(clean);
            }
        }
    }
    Some(CliStatus {
        backend_state: parsed.backend_state,
        self_ips,
        dns_name,
    })
}

#[derive(Deserialize)]
struct RawServeStatus {
    #[serde(rename = "TCP", default)]
    tcp: HashMap<String, RawServeTcp>,
    #[serde(rename = "Web", default)]
    web: HashMap<String, RawServeWeb>,
    #[serde(rename = "AllowFunnel", default)]
    allow_funnel: HashMap<String, bool>,
}

#[derive(Deserialize)]
struct RawServeTcp {
    #[serde(rename = "HTTPS", default)]
    https: bool,
}

#[derive(Deserialize)]
struct RawServeWeb {
    #[serde(rename = "Handlers", default)]
    handlers: HashMap<String, RawServeHandler>,
}

#[derive(Deserialize)]
struct RawServeHandler {
    #[serde(rename = "Proxy")]
    proxy: Option<String>,
}

fn parse_web_key(web_key: &str) -> Option<(String, u16)> {
    let (host_raw, port_str) = web_key.rsplit_once(':')?;
    let port: u16 = port_str.parse().ok()?;
    if port == 0 || port.to_string() != port_str {
        return None;
    }
    let trimmed = host_raw.trim();
    let host = trimmed
        .strip_suffix('.')
        .unwrap_or(trimmed)
        .to_ascii_lowercase();
    Some((host, port))
}

/// Parses `tailscale serve status --json` and returns a verified, non-Funnel
/// `https://*.ts.net` URL that proxies directly to `http://<local>:<local_port>`.
pub(crate) fn parse_serve_https_url(
    raw: &str,
    local_port: u16,
    expected_dns: Option<&str>,
) -> Option<String> {
    let parsed: RawServeStatus = serde_json::from_str(raw).ok()?;
    let funnel_targets: HashSet<(String, u16)> = parsed
        .allow_funnel
        .iter()
        .filter(|(_, enabled)| **enabled)
        .filter_map(|(key, _)| parse_web_key(key))
        .collect();

    let mut web_entries: Vec<(&String, &RawServeWeb)> = parsed.web.iter().collect();
    web_entries.sort_by_key(|(a, _)| *a);

    for (web_key, web) in web_entries {
        let Some((host, port)) = parse_web_key(web_key) else {
            continue;
        };
        // Never auto-select a public Tailscale Funnel endpoint (case/dot-normalized).
        if funnel_targets.contains(&(host.clone(), port)) {
            continue;
        }
        let port_key = port.to_string();
        if !parsed.tcp.get(&port_key).is_some_and(|tcp| tcp.https) {
            continue;
        }
        if !is_valid_ts_net_host(&host) {
            continue;
        }
        if let Some(expected) = expected_dns
            && !host.eq_ignore_ascii_case(expected)
        {
            continue;
        }

        let mut handlers: Vec<(&String, &RawServeHandler)> = web.handlers.iter().collect();
        handlers.sort_by(|(a, _), (b, _)| {
            let a_root = a.as_str() == "/";
            let b_root = b.as_str() == "/";
            b_root.cmp(&a_root).then_with(|| a.cmp(b))
        });

        for (mount, handler) in handlers {
            let Some(proxy) = handler.proxy.as_deref() else {
                continue;
            };
            if !proxy_targets_local_port(proxy, local_port) {
                continue;
            }
            let Some(clean_mount) = sanitize_mount_path(mount) else {
                continue;
            };
            let base = if port == 443 {
                format!("https://{host}")
            } else {
                format!("https://{host}:{port}")
            };
            return Some(format!("{base}{clean_mount}"));
        }
    }
    None
}

fn is_valid_ts_net_host(host: &str) -> bool {
    if host.is_empty() || host.len() > 253 || host.parse::<IpAddr>().is_ok() {
        return false;
    }
    if !host.ends_with(".ts.net") {
        return false;
    }
    let labels: Vec<&str> = host.split('.').collect();
    // Must be at least `<node>.<tailnet>.ts.net` (4 labels) or `<sub.ts.net>` (>= 3 labels).
    if labels.len() < 3 {
        return false;
    }
    labels.iter().all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    })
}

fn proxy_targets_local_port(proxy: &str, local_port: u16) -> bool {
    let Some(rest) = proxy.strip_prefix("http://") else {
        return false;
    };
    if rest.contains('@')
        || rest.contains('?')
        || rest.contains('#')
        || rest
            .bytes()
            .any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
    {
        return false;
    }
    let (authority, path) = match rest.split_once('/') {
        Some((a, p)) => (a, p),
        None => (rest, ""),
    };
    if !path.is_empty() {
        return false;
    }
    let (host, port_str) = if let Some(v6) = authority.strip_prefix('[') {
        let Some((ip, tail)) = v6.split_once(']') else {
            return false;
        };
        let Some(port) = tail.strip_prefix(':') else {
            return false;
        };
        (ip, port)
    } else {
        let Some((host, port)) = authority.rsplit_once(':') else {
            return false;
        };
        (host, port)
    };
    let Ok(port) = port_str.parse::<u16>() else {
        return false;
    };
    if port != local_port {
        return false;
    }
    host == "127.0.0.1" || host.eq_ignore_ascii_case("localhost") || host == "::1"
}

fn sanitize_mount_path(mount: &str) -> Option<String> {
    if mount == "/" {
        return Some(String::new());
    }
    if !mount.starts_with('/')
        || mount.contains("//")
        || mount.contains("..")
        || mount.contains('?')
        || mount.contains('#')
        || mount.contains('\\')
        || mount
            .bytes()
            .any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
    {
        return None;
    }
    Some(mount.trim_end_matches('/').to_owned())
}

/// Resolves the active Tailscale endpoint from enumerated network interfaces,
/// optional `tailscale status --json`, and optional verified `tailscale serve` URL.
pub(crate) fn resolve_discovery(
    interfaces: &[NetInterface],
    cli_status: Option<&CliStatus>,
    serve_url: Option<String>,
    os: &str,
) -> TailscaleDiscovery {
    if let Some(status) = cli_status
        && let Some(state) = status.backend_state.as_deref()
        && !state.eq_ignore_ascii_case("Running")
    {
        return TailscaleDiscovery::NotConnected {
            backend_state: state.to_owned(),
        };
    }

    if let Some(url) = serve_url {
        return TailscaleDiscovery::ServeHttps { url };
    }

    let active: Vec<&NetInterface> = interfaces
        .iter()
        .filter(|iface| {
            iface.is_up && iface.is_running && !iface.is_loopback && is_tailscale_ip(iface.ip)
        })
        .collect();

    if let Some(status) = cli_status
        && !status.self_ips.is_empty()
    {
        let mut matched: Vec<IpAddr> = status
            .self_ips
            .iter()
            .copied()
            .filter(|ip| active.iter().any(|iface| iface.ip == *ip))
            .collect();
        order_ips(&mut matched);
        if !matched.is_empty() {
            return TailscaleDiscovery::DirectIps(matched);
        }
        return TailscaleDiscovery::NotDetected;
    }

    // Pure-Rust fallback using active tunnel interfaces only (never physical/LAN/ISP interfaces).
    let mut by_iface: BTreeMap<&str, (Vec<Ipv4Addr>, Vec<Ipv6Addr>)> = BTreeMap::new();
    for iface in active {
        if !is_tailscale_tunnel_name(&iface.name, os) {
            continue;
        }
        let entry = by_iface.entry(iface.name.as_str()).or_default();
        match iface.ip {
            IpAddr::V4(v4) if !entry.0.contains(&v4) => entry.0.push(v4),
            IpAddr::V6(v6) if !entry.1.contains(&v6) => entry.1.push(v6),
            _ => {}
        }
    }

    // Priority 1: Tunnel interface carrying BOTH Tailscale IPv4 and Tailscale ULA IPv6.
    // `fd7a:115c:a1e0::/48` is unique to Tailscale, cleanly disambiguating other CGNAT VPNs.
    let mut both: Vec<IpAddr> = Vec::new();
    for (v4s, v6s) in by_iface.values() {
        if !v4s.is_empty() && !v6s.is_empty() {
            both.extend(v4s.iter().copied().map(IpAddr::V4));
            both.extend(v6s.iter().copied().map(IpAddr::V6));
        }
    }
    order_ips(&mut both);
    if !both.is_empty() {
        return TailscaleDiscovery::DirectIps(both);
    }

    // Priority 2: Exactly one tunnel interface carrying a Tailscale IPv4 (`100.64.0.0/10`).
    // If multiple IPv4-only tunnel interfaces exist without ULA/CLI confirmation, fail closed.
    let v4_ifaces: Vec<(&&str, &Vec<Ipv4Addr>)> = by_iface
        .iter()
        .filter(|(_, (v4s, _))| !v4s.is_empty())
        .map(|(name, (v4s, _))| (name, v4s))
        .collect();
    if v4_ifaces.len() == 1 {
        let mut ips: Vec<IpAddr> = v4_ifaces[0].1.iter().copied().map(IpAddr::V4).collect();
        order_ips(&mut ips);
        return TailscaleDiscovery::DirectIps(ips);
    }
    if v4_ifaces.len() > 1 {
        tracing::warn!(
            count = v4_ifaces.len(),
            "multiple CGNAT tunnel interfaces detected without Tailscale CLI confirmation; refusing to auto-bind"
        );
        return TailscaleDiscovery::NotDetected;
    }

    // Priority 3: Tailscale ULA IPv6-only tunnel interface(s).
    let mut v6_only: Vec<IpAddr> = by_iface
        .values()
        .flat_map(|(_, v6s)| v6s.iter().copied().map(IpAddr::V6))
        .collect();
    order_ips(&mut v6_only);
    if !v6_only.is_empty() {
        return TailscaleDiscovery::DirectIps(v6_only);
    }

    TailscaleDiscovery::NotDetected
}

fn order_ips(ips: &mut Vec<IpAddr>) {
    ips.sort_by_key(|ip| match ip {
        IpAddr::V4(v4) => (0u8, v4.octets().to_vec()),
        IpAddr::V6(v6) => (1u8, v6.octets().to_vec()),
    });
    ips.dedup();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn iface(name: &str, ip: &str, up: bool, running: bool, loopback: bool) -> NetInterface {
        NetInterface {
            name: name.into(),
            ip: ip.parse().unwrap(),
            is_up: up,
            is_running: running,
            is_loopback: loopback,
        }
    }

    #[test]
    fn ip_allowlist_accepts_only_tailscale_cgnat_and_ula() {
        for allowed in [
            "100.64.0.1",
            "100.117.74.1",
            "100.127.255.254",
            "fd7a:115c:a1e0::1",
            "fd7a:115c:a1e0:ab12:4843:cd96:6258:b240",
        ] {
            let ip: IpAddr = allowed.parse().unwrap();
            assert!(is_tailscale_ip(ip), "should accept {allowed}");
        }

        for rejected in [
            "0.0.0.0",
            "127.0.0.1",
            "10.0.0.5",
            "172.16.0.1",
            "172.31.255.254",
            "192.168.1.42",
            "169.254.1.1",
            "100.63.255.255",
            "100.128.0.0",
            "100.100.100.100",
            "8.8.8.8",
            "1.1.1.1",
            "::",
            "::1",
            "fe80::1",
            "fd00::1",
            "fd7a:115c:a1e1::1",
            "::ffff:100.64.0.7",
            "2001:db8::1",
        ] {
            let ip: IpAddr = rejected.parse().unwrap();
            assert!(!is_tailscale_ip(ip), "should reject {rejected}");
        }
    }

    #[test]
    fn rejects_lan_public_isp_cgnat_and_down_interfaces() {
        let ifaces = vec![
            iface("lo0", "127.0.0.1", true, true, true),
            iface("en0", "192.168.1.25", true, true, false),
            iface("en0", "100.64.10.20", true, true, false), // ISP CGNAT on physical NIC
            iface("eth0", "100.80.1.2", true, true, false),  // ISP CGNAT on Linux eth0
            iface("wlan0", "10.0.0.9", true, true, false),
            iface("docker0", "172.17.0.1", true, true, false),
            iface("utun4", "100.64.0.9", true, false, false), // not running
            iface("utun5", "100.64.0.10", false, true, false), // not up
            iface("utun6", "0.0.0.0", true, true, false),
        ];
        assert_eq!(
            resolve_discovery(&ifaces, None, None, "macos"),
            TailscaleDiscovery::NotDetected
        );
        assert_eq!(
            resolve_discovery(&ifaces, None, None, "linux"),
            TailscaleDiscovery::NotDetected
        );
    }

    #[test]
    fn detects_tailscale_on_macos_utun_and_linux_tailscale0_preferring_ipv4() {
        let mac_ifaces = vec![
            iface("lo0", "127.0.0.1", true, true, true),
            iface("en0", "192.168.1.10", true, true, false),
            iface("utun3", "fe80::1", true, true, false),
            iface("utun4", "fd7a:115c:a1e0::42", true, true, false),
            iface("utun4", "100.88.12.3", true, true, false),
        ];
        assert_eq!(
            resolve_discovery(&mac_ifaces, None, None, "macos"),
            TailscaleDiscovery::DirectIps(vec![
                "100.88.12.3".parse().unwrap(),
                "fd7a:115c:a1e0::42".parse().unwrap(),
            ])
        );

        let linux_ifaces = vec![
            iface("lo", "127.0.0.1", true, true, true),
            iface("eth0", "192.168.0.5", true, true, false),
            iface("tailscale0", "100.117.74.1", true, true, false),
        ];
        assert_eq!(
            resolve_discovery(&linux_ifaces, None, None, "linux"),
            TailscaleDiscovery::DirectIps(vec!["100.117.74.1".parse().unwrap()])
        );
    }

    #[test]
    fn disambiguates_tailscale_from_other_cgnat_vpn_via_ula_or_cli() {
        // utun3 is another CGNAT VPN (no Tailscale ULA), utun4 is Tailscale (has ULA).
        let ifaces = vec![
            iface("utun3", "100.64.5.5", true, true, false),
            iface("utun4", "100.99.8.7", true, true, false),
            iface("utun4", "fd7a:115c:a1e0::7", true, true, false),
        ];
        assert_eq!(
            resolve_discovery(&ifaces, None, None, "macos"),
            TailscaleDiscovery::DirectIps(vec![
                "100.99.8.7".parse().unwrap(),
                "fd7a:115c:a1e0::7".parse().unwrap(),
            ])
        );

        // Two ambiguous IPv4-only utuns without ULA and without CLI -> fail closed.
        let ambiguous = vec![
            iface("utun3", "100.64.5.5", true, true, false),
            iface("utun4", "100.99.8.7", true, true, false),
        ];
        assert_eq!(
            resolve_discovery(&ambiguous, None, None, "macos"),
            TailscaleDiscovery::NotDetected
        );

        // Same two utuns WITH Tailscale CLI confirmation -> picks exact Tailscale IP.
        let cli = CliStatus {
            backend_state: Some("Running".into()),
            self_ips: vec!["100.99.8.7".parse().unwrap()],
            dns_name: Some("mac.tail1234.ts.net".into()),
        };
        assert_eq!(
            resolve_discovery(&ambiguous, Some(&cli), None, "macos"),
            TailscaleDiscovery::DirectIps(vec!["100.99.8.7".parse().unwrap()])
        );
    }

    #[test]
    fn cli_non_running_state_reports_not_connected_even_if_stale_iface_exists() {
        let ifaces = vec![iface("utun4", "100.99.8.7", true, true, false)];
        let cli = CliStatus {
            backend_state: Some("NeedsLogin".into()),
            self_ips: vec!["100.99.8.7".parse().unwrap()],
            dns_name: None,
        };
        assert_eq!(
            resolve_discovery(&ifaces, Some(&cli), None, "macos"),
            TailscaleDiscovery::NotConnected {
                backend_state: "NeedsLogin".into()
            }
        );
    }

    #[test]
    fn parses_tailscale_status_json_and_filters_non_tailscale_ips() {
        let raw = r#"{
            "BackendState": "Running",
            "Self": {
                "DNSName": "My-Mac.Tail1234.ts.net.",
                "TailscaleIPs": ["100.88.12.3", "fd7a:115c:a1e0::1", "192.168.1.2", "100.100.100.100"]
            }
        }"#;
        let status = parse_cli_status(raw).unwrap();
        assert_eq!(status.backend_state.as_deref(), Some("Running"));
        assert_eq!(status.dns_name.as_deref(), Some("my-mac.tail1234.ts.net"));
        assert_eq!(
            status.self_ips,
            vec![
                "100.88.12.3".parse::<IpAddr>().unwrap(),
                "fd7a:115c:a1e0::1".parse::<IpAddr>().unwrap(),
            ]
        );
    }

    #[test]
    fn parses_verified_serve_https_and_rejects_funnel_wrong_port_or_evil_host() {
        let valid = r#"{
            "TCP": { "443": { "HTTPS": true } },
            "Web": {
                "my-mac.tail1234.ts.net:443": {
                    "Handlers": {
                        "/": { "Proxy": "http://127.0.0.1:4870" }
                    }
                }
            }
        }"#;
        assert_eq!(
            parse_serve_https_url(valid, 4870, Some("my-mac.tail1234.ts.net")),
            Some("https://my-mac.tail1234.ts.net".into())
        );
        // Wrong local port -> rejected.
        assert_eq!(
            parse_serve_https_url(valid, 9999, Some("my-mac.tail1234.ts.net")),
            None
        );
        // Mismatched DNSName -> rejected.
        assert_eq!(
            parse_serve_https_url(valid, 4870, Some("other.tail1234.ts.net")),
            None
        );

        // Funnel enabled -> rejected (never auto-expose public internet Funnel).
        let funnel = r#"{
            "TCP": { "443": { "HTTPS": true } },
            "AllowFunnel": { "my-mac.tail1234.ts.net:443": true },
            "Web": {
                "my-mac.tail1234.ts.net:443": {
                    "Handlers": {
                        "/": { "Proxy": "http://127.0.0.1:4870" }
                    }
                }
            }
        }"#;
        assert_eq!(parse_serve_https_url(funnel, 4870, None), None);

        // Funnel enabled with case/trailing-dot difference -> still rejected.
        let funnel_case = r#"{
            "TCP": { "443": { "HTTPS": true } },
            "AllowFunnel": { "MY-MAC.TAIL1234.TS.NET.:443": true },
            "Web": {
                "my-mac.tail1234.ts.net:443": {
                    "Handlers": {
                        "/": { "Proxy": "http://127.0.0.1:4870" }
                    }
                }
            }
        }"#;
        assert_eq!(parse_serve_https_url(funnel_case, 4870, None), None);

        // Double-slash mount path -> rejected.
        let double_slash = r#"{
            "TCP": { "443": { "HTTPS": true } },
            "Web": {
                "my-mac.tail1234.ts.net:443": {
                    "Handlers": {
                        "//evil.example": { "Proxy": "http://127.0.0.1:4870" }
                    }
                }
            }
        }"#;
        assert_eq!(parse_serve_https_url(double_slash, 4870, None), None);

        // Non-ts.net / spoofed suffix / userinfo proxy -> rejected.
        let evil = r#"{
            "TCP": { "443": { "HTTPS": true } },
            "Web": {
                "evil-ts.net:443": {
                    "Handlers": { "/": { "Proxy": "http://127.0.0.1:4870" } }
                },
                "my-mac.tail1234.ts.net:443": {
                    "Handlers": { "/": { "Proxy": "http://user@127.0.0.1:4870" } }
                }
            }
        }"#;
        assert_eq!(parse_serve_https_url(evil, 4870, None), None);

        // Non-443 HTTPS serve port with subpath -> preserved cleanly.
        let custom_port = r#"{
            "TCP": { "8443": { "HTTPS": true } },
            "Web": {
                "my-mac.tail1234.ts.net:8443": {
                    "Handlers": {
                        "/mango": { "Proxy": "http://localhost:4870/" }
                    }
                }
            }
        }"#;
        assert_eq!(
            parse_serve_https_url(custom_port, 4870, None),
            Some("https://my-mac.tail1234.ts.net:8443/mango".into())
        );
    }
}
