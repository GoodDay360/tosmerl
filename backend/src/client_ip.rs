use std::net::{IpAddr, Ipv4Addr};

use ipnet::IpNet;

use crate::config::trusted_proxy_contains;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientIp(pub IpAddr);

/// Resolve the client address. Forwarding headers are honored only when the
/// direct peer is in TRUSTED_PROXIES; the right-most untrusted address wins so
/// a client cannot prepend a spoofed IP.
pub fn resolve_client_ip(
    peer: Option<IpAddr>,
    headers: &axum::http::HeaderMap,
    trusted_proxies: &[IpNet],
) -> IpAddr {
    let peer = peer.unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
    if trusted_proxies.is_empty() || !trusted_proxy_contains(trusted_proxies, peer) {
        return peer;
    }

    let mut chain: Vec<IpAddr> = Vec::new();
    for value in headers.get_all("x-forwarded-for").iter() {
        if let Ok(text) = value.to_str() {
            for part in text.split(',') {
                if let Ok(ip) = part.trim().parse::<IpAddr>() {
                    chain.push(ip);
                }
            }
        }
    }

    let mut current = peer;
    for ip in chain.into_iter().rev() {
        if !trusted_proxy_contains(trusted_proxies, ip) {
            return ip;
        }
        current = ip;
    }
    current
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;
    use std::str::FromStr;

    #[test]
    fn untrusted_peer_ignores_forwarded_header() {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert("x-forwarded-for", HeaderValue::from_static("203.0.113.9"));
        let proxies = vec![IpNet::from_str("10.0.0.0/8").unwrap()];
        let ip = resolve_client_ip(Some("198.51.100.4".parse().unwrap()), &headers, &proxies);
        assert_eq!(ip, "198.51.100.4".parse::<IpAddr>().unwrap());
    }

    #[test]
    fn trusted_peer_takes_rightmost_untrusted_address() {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(
            "x-forwarded-for",
            HeaderValue::from_static("203.0.113.9, 198.51.100.7, 10.0.0.5"),
        );
        let proxies = vec![IpNet::from_str("10.0.0.0/8").unwrap()];
        let ip = resolve_client_ip(Some("10.0.0.1".parse().unwrap()), &headers, &proxies);
        assert_eq!(ip, "198.51.100.7".parse::<IpAddr>().unwrap());
    }
}
