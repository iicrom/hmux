use anyhow::{Context, Result, bail};
use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};

/// Convert a listener's bound `SocketAddr` into a locally connectable `SocketAddr`.
///
/// Unspecified bind addresses (`0.0.0.0:port` or `[::]:port`) cannot be reliably
/// connected to across platforms, so they map to `127.0.0.1:port` / `[::1]:port`.
/// Specific loopback or LAN interface addresses are returned unchanged.
pub fn local_connect_addr(bound: SocketAddr) -> SocketAddr {
    if bound.ip().is_unspecified() {
        match bound {
            SocketAddr::V4(v4) => SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), v4.port()),
            SocketAddr::V6(v6) => SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), v6.port()),
        }
    } else {
        bound
    }
}

/// Format an HTTP base URL for a socket address (brackets IPv6 automatically via `SocketAddr`).
pub fn format_http_base_url(addr: SocketAddr) -> String {
    format!("http://{addr}")
}

/// Format a WebSocket URL for a socket address.
pub fn format_ws_url(addr: SocketAddr) -> String {
    format!("ws://{addr}/ws")
}

/// Normalize a user-provided `--server` URL into `(http_base_url, ws_url)`.
///
/// Accepts `http://host:port`, `https://host:port`, `host:port`, or `[ipv6]:port`,
/// strips trailing slashes, and rejects non-HTTP(S) schemes or empty hosts.
pub fn normalize_server_urls(raw: &str) -> Result<(String, String)> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        bail!("Server URL cannot be empty");
    }

    let with_scheme = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    };

    let (scheme, rest) = with_scheme
        .split_once("://")
        .context("Invalid server URL format")?;
    let scheme_lower = scheme.to_ascii_lowercase();
    let ws_scheme = match scheme_lower.as_str() {
        "http" => "ws",
        "https" => "wss",
        _ => bail!(
            "Unsupported server URL scheme '{scheme}' (expected http:// or https://)"
        ),
    };

    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty() {
        bail!("Invalid server URL '{raw}': missing host");
    }

    let http_base_url = format!("{scheme_lower}://{rest}");
    let ws_url = format!("{ws_scheme}://{rest}/ws");
    Ok((http_base_url, ws_url))
}

/// Constant-time byte comparison for access tokens.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn is_usable_lan_ipv4(ip: Ipv4Addr) -> bool {
    !ip.is_loopback()
        && !ip.is_unspecified()
        && !ip.is_link_local()
        && !ip.is_multicast()
        && !ip.is_broadcast()
}

fn ipv4_priority(ip: Ipv4Addr) -> u8 {
    let octets = ip.octets();
    // Standard RFC1918 LAN subnets first (192.168/16, 10/8, 172.16/12)
    if octets[0] == 192 && octets[1] == 168 {
        0
    } else if octets[0] == 10 {
        1
    } else if octets[0] == 172 && (16..=31).contains(&octets[1]) {
        2
    } else if octets[0] == 100 && (64..=127).contains(&octets[1]) {
        // CGNAT / Tailscale / ZeroTier style overlay networks
        3
    } else {
        4
    }
}

/// Discover the OS primary outbound IPv4 address using an unconnected UDP route lookup
/// (sends no network packets).
fn primary_outbound_ipv4() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    // Connecting a UDP socket only consults the local routing table; no packets are emitted.
    socket.connect(("192.0.2.1", 80)).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if is_usable_lan_ipv4(ip) => Some(ip),
        _ => None,
    }
}

#[cfg(unix)]
fn enumerate_interface_ipv4s() -> Vec<Ipv4Addr> {
    let mut result = Vec::new();
    let mut seen = HashSet::new();

    unsafe {
        let mut ifaddrs: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut ifaddrs) != 0 || ifaddrs.is_null() {
            return result;
        }

        let mut cur = ifaddrs;
        while !cur.is_null() {
            let ifa = &*cur;
            let flags = ifa.ifa_flags as i32;
            let is_up = (flags & libc::IFF_UP) != 0;
            let is_loopback = (flags & libc::IFF_LOOPBACK) != 0;

            if is_up && !is_loopback && !ifa.ifa_addr.is_null() {
                let sa_family = (*ifa.ifa_addr).sa_family as i32;
                if sa_family == libc::AF_INET {
                    let sin = &*(ifa.ifa_addr as *const libc::sockaddr_in);
                    let ip = Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr));
                    if is_usable_lan_ipv4(ip) && seen.insert(ip) {
                        result.push(ip);
                    }
                }
            }
            cur = ifa.ifa_next;
        }

        libc::freeifaddrs(ifaddrs);
    }

    result
}

#[cfg(not(unix))]
fn enumerate_interface_ipv4s() -> Vec<Ipv4Addr> {
    Vec::new()
}

/// Discover candidate LAN HTTP URLs reachable from other devices on the network
/// for a server listening on `bound`.
///
/// - Loopback bind (`127.0.0.1` / `::1`): returns empty list (not LAN-accessible).
/// - Specific non-loopback bind (e.g. `192.168.1.42:4321`): returns `[http://192.168.1.42:4321]`.
/// - Unspecified bind (`0.0.0.0:port` or `[::]:port`): enumerates active local IPv4 LAN
///   addresses with the primary outbound interface first.
pub fn detect_lan_urls(bound: SocketAddr) -> Vec<String> {
    if bound.ip().is_loopback() {
        return Vec::new();
    }

    if !bound.ip().is_unspecified() {
        return vec![format_http_base_url(bound)];
    }

    let port = bound.port();
    let primary = primary_outbound_ipv4();
    let mut ips = enumerate_interface_ipv4s();
    let mut seen: HashSet<Ipv4Addr> = ips.iter().copied().collect();

    if let Some(p) = primary
        && seen.insert(p)
    {
        ips.push(p);
    }

    ips.sort_by_key(|ip| {
        let is_not_primary = u8::from(Some(*ip) != primary);
        (is_not_primary, ipv4_priority(*ip), ip.octets())
    });

    ips.into_iter()
        .map(|ip| format!("http://{ip}:{port}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_connect_addr_maps_unspecified_to_loopback() {
        let v4: SocketAddr = "0.0.0.0:4321".parse().unwrap();
        assert_eq!(
            local_connect_addr(v4),
            "127.0.0.1:4321".parse::<SocketAddr>().unwrap()
        );

        let v6: SocketAddr = "[::]:4321".parse().unwrap();
        assert_eq!(
            local_connect_addr(v6),
            "[::1]:4321".parse::<SocketAddr>().unwrap()
        );

        let specific: SocketAddr = "192.168.1.42:4321".parse().unwrap();
        assert_eq!(local_connect_addr(specific), specific);

        let loopback: SocketAddr = "127.0.0.1:5000".parse().unwrap();
        assert_eq!(local_connect_addr(loopback), loopback);
    }

    #[test]
    fn normalize_server_urls_handles_variants() {
        assert_eq!(
            normalize_server_urls("192.168.1.42:4321").unwrap(),
            (
                "http://192.168.1.42:4321".to_string(),
                "ws://192.168.1.42:4321/ws".to_string()
            )
        );
        assert_eq!(
            normalize_server_urls("http://192.168.1.42:4321/").unwrap(),
            (
                "http://192.168.1.42:4321".to_string(),
                "ws://192.168.1.42:4321/ws".to_string()
            )
        );
        assert_eq!(
            normalize_server_urls("https://hmux.lan:8443/").unwrap(),
            (
                "https://hmux.lan:8443".to_string(),
                "wss://hmux.lan:8443/ws".to_string()
            )
        );
        assert!(normalize_server_urls("").is_err());
        assert!(normalize_server_urls("ftp://192.168.1.42:4321").is_err());
    }

    #[test]
    fn detect_lan_urls_for_loopback_and_specific_ip() {
        let loopback: SocketAddr = "127.0.0.1:4321".parse().unwrap();
        assert!(detect_lan_urls(loopback).is_empty());

        let specific: SocketAddr = "192.168.1.42:4321".parse().unwrap();
        assert_eq!(
            detect_lan_urls(specific),
            vec!["http://192.168.1.42:4321".to_string()]
        );
    }

    #[test]
    fn constant_time_eq_checks_equality() {
        assert!(constant_time_eq(b"secret-123", b"secret-123"));
        assert!(!constant_time_eq(b"secret-123", b"secret-124"));
        assert!(!constant_time_eq(b"secret", b"secret-123"));
    }
}
