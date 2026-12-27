use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    time::Duration,
};
const DNS_TIMEOUT: Duration = Duration::from_secs(4);
/// Checks whether an IPv4 address is non-public / forbidden for SSRF protection.
pub fn is_forbidden_ipv4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_unspecified()
        || ip.is_multicast()
        || o[0] == 0 // 0.0.0.0/8 ("this" network)
        || (o[0] == 100 && (o[1] & 0xc0) == 64) // 100.64.0.0/10 (CGNAT RFC 6598)
        || o[0] >= 240 // 240.0.0.0/4 (reserved/future use)
}

/// Checks whether an IPv6 address (including IPv4-mapped IPv6!) is non-public / forbidden.
pub fn is_forbidden_ipv6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_forbidden_ipv4(v4);
    }
    let s = ip.segments();
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || (s[0] & 0xfe00) == 0xfc00 // fc00::/7 Unique Local Address (ULA)
        || (s[0] & 0xffc0) == 0xfe80 // fe80::/10 Link-Local
        || (s[0] & 0xffc0) == 0xfec0 // fec0::/10 Deprecated Site-Local
}

/// Returns `true` if `ip` must be blocked by the `/lumapocket/proxy/1` SSRF guard.
pub fn is_forbidden_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_forbidden_ipv4(v4),
        IpAddr::V6(v6) => is_forbidden_ipv6(v6),
    }
}

fn is_forbidden_hostname(host_lower: &str) -> bool {
    let h = host_lower.trim_end_matches('.');
    h == "localhost"
        || h == "ip6-localhost"
        || h == "ip6-loopback"
        || h.ends_with(".localhost")
        || h.ends_with(".local")
        || h.ends_with(".localdomain")
        || h.ends_with(".internal")
}

/// Validates and canonicalizes a proxy tunnel `(host, port)` target against SSRF attacks.
pub async fn validate_tunnel_target(
    raw_host: &str,
    port: u16,
    has_explicit_proxy: bool,
    allow_loopback_test_only: bool,
) -> std::result::Result<String, (&'static str, String)> {
    if port == 0 {
        return Err(("invalid_port", "Port must be in range 1..=65535".to_owned()));
    }
    let trimmed = raw_host.trim();
    if trimmed.is_empty()
        || trimmed.len() > 253
        || trimmed.chars().any(|c| {
            c.is_control() || c.is_whitespace() || matches!(c, '/' | '\\' | '@' | '?' | '#' | ';')
        })
    {
        return Err(("invalid_host", "Invalid target host".to_owned()));
    }

    let unbracketed = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(trimmed);

    // Case 1: literal IPv4 or IPv6 address
    if let Ok(ip) = unbracketed.parse::<IpAddr>() {
        if allow_loopback_test_only && ip.is_loopback() {
            return Ok(ip.to_string());
        }
        if is_forbidden_ip(ip) {
            return Err((
                "ssrf_blocked",
                format!("Blocked non-public IP target: {ip}"),
            ));
        }
        return Ok(ip.to_string());
    }

    // Reject stray brackets or colons on non-IPv6 hostnames
    if trimmed.contains(['[', ']', ':']) {
        return Err(("invalid_host", "Malformed hostname".to_owned()));
    }

    let host_lower = trimmed.to_ascii_lowercase();
    if is_forbidden_hostname(&host_lower) {
        return Err((
            "ssrf_blocked",
            format!("Blocked local/internal hostname: {host_lower}"),
        ));
    }

    // Validate DNS label syntax
    let labels_target = host_lower.strip_suffix('.').unwrap_or(&host_lower);
    if labels_target.is_empty()
        || labels_target.split('.').any(|part| {
            part.is_empty()
                || part.len() > 63
                || part.starts_with('-')
                || part.ends_with('-')
                || !part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return Err(("invalid_host", "Invalid DNS hostname syntax".to_owned()));
    }

    // Resolve DNS to catch DNS-rebinding / split-horizon private IP aliases
    match tokio::time::timeout(DNS_TIMEOUT, tokio::net::lookup_host((labels_target, port))).await {
        Ok(Ok(addrs)) => {
            let mut saw_any = false;
            for sock in addrs {
                saw_any = true;
                let ip = sock.ip();
                if allow_loopback_test_only && ip.is_loopback() {
                    continue;
                }
                if is_forbidden_ip(ip) {
                    return Err((
                        "ssrf_blocked",
                        format!("Target hostname resolved to forbidden IP: {ip}"),
                    ));
                }
            }
            if !saw_any && !has_explicit_proxy {
                return Err((
                    "dns_failed",
                    "Hostname resolved to zero addresses".to_owned(),
                ));
            }
        }
        Ok(Err(e)) => {
            // If an explicit remote proxy is configured, allow remote DNS resolution on the proxy;
            // for direct mode, fail closed on unresolvable hostnames.
            if !has_explicit_proxy {
                return Err(("dns_failed", format!("DNS resolution failed: {e}")));
            }
        }
        Err(_) => {
            if !has_explicit_proxy {
                return Err(("dns_timeout", "DNS resolution timed out".to_owned()));
            }
        }
    }

    Ok(labels_target.to_owned())
}

pub(crate) async fn public_url(raw: &str) -> Option<String> {
    let u = crate::network::address::web_url(raw).ok()?;
    let host = u.host_str()?.trim_matches(['[', ']']);
    if !host.contains(['.', ':']) {
        return None;
    }
    if let Ok(std::net::IpAddr::V4(ip)) = host.parse()
        && (ip.is_documentation() || matches!(ip.octets(), [198, 18..=19, _, _]))
    {
        return None;
    }
    validate_tunnel_target(host, u.port_or_known_default()?, false, false)
        .await
        .ok()?;
    Some(raw.to_owned())
}
