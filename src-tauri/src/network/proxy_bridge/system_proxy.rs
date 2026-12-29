use super::limits::SYS_PROXY_CACHE_TTL;
use super::route::Upstream;
use crate::core::RecoverLock;
use crate::network::address;
use std::net::IpAddr;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::Instant;
use zeroize::Zeroizing;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SystemProxyConfig {
    pub(super) http: Option<Upstream>,
    pub(super) https: Option<Upstream>,
    pub(super) socks: Option<Upstream>,
    pub(super) default_proxy: Option<Upstream>,
    pub(super) overrides: Vec<String>,
}

pub(super) fn parse_sys_endpoint(val: &str, default_socks: bool) -> Option<Upstream> {
    let trimmed = val.trim();
    if trimmed.is_empty() {
        return None;
    }
    let normalized = if trimmed.contains("://") {
        let lower = trimmed.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("https://") {
            format!("http://{}", &trimmed[trimmed.len() - rest.len()..])
        } else if let Some(rest) = lower.strip_prefix("socks://") {
            format!("socks5://{}", &trimmed[trimmed.len() - rest.len()..])
        } else if let Some(rest) = lower.strip_prefix("socks4://") {
            format!("socks5://{}", &trimmed[trimmed.len() - rest.len()..])
        } else {
            trimmed.to_owned()
        }
    } else if default_socks {
        format!("socks5://{trimmed}")
    } else {
        format!("http://{trimmed}")
    };
    let normalized = Zeroizing::new(normalized);
    match address::proxy_parts(&normalized).ok()? {
        Some(mut p) if p.scheme == "http" => Some(Upstream::Http {
            host_port: std::mem::take(&mut p.host_port),
            credentials: p.credentials.take(),
        }),
        Some(mut p) => Some(Upstream::Socks5 {
            host_port: std::mem::take(&mut p.host_port),
            credentials: p.credentials.take(),
        }),
        None => None,
    }
}

pub(super) fn parse_system_proxy_server(
    server_raw: &str,
    override_raw: &str,
) -> Option<SystemProxyConfig> {
    let raw = server_raw.trim();
    if raw.is_empty() {
        return None;
    }
    let overrides: Vec<String> = override_raw
        .split([';', ' ', '\t', '\r', '\n'])
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    let mut cfg = SystemProxyConfig {
        http: None,
        https: None,
        socks: None,
        default_proxy: None,
        overrides,
    };

    if raw.contains('=') {
        for part in raw.split(';') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            if let Some((proto, addr)) = part.split_once('=') {
                match proto.trim().to_ascii_lowercase().as_str() {
                    "http" => cfg.http = parse_sys_endpoint(addr, false),
                    "https" => cfg.https = parse_sys_endpoint(addr, false),
                    "socks" | "socks5" | "socks4" => cfg.socks = parse_sys_endpoint(addr, true),
                    _ => {}
                }
            }
        }
    } else {
        cfg.default_proxy = parse_sys_endpoint(raw, false);
    }

    if cfg.http.is_none()
        && cfg.https.is_none()
        && cfg.socks.is_none()
        && cfg.default_proxy.is_none()
    {
        return None;
    }
    Some(cfg)
}

pub(super) fn is_loopback_host(host: &str) -> bool {
    let clean = host.trim().trim_matches(['[', ']']);
    if clean.eq_ignore_ascii_case("localhost") || clean == "::1" || clean == "0.0.0.0" {
        return true;
    }
    if let Ok(ip) = clean.parse::<IpAddr>() {
        return ip.is_loopback() || ip.is_unspecified();
    }
    false
}

pub(super) fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<u8> = pattern.bytes().map(|b| b.to_ascii_lowercase()).collect();
    let t: Vec<u8> = text.bytes().map(|b| b.to_ascii_lowercase()).collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_idx, mut match_idx) = (None, 0usize);

    while ti < t.len() {
        if pi < p.len() && (p[pi] == b'?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == b'*' {
            star_idx = Some(pi);
            match_idx = ti;
            pi += 1;
        } else if let Some(si) = star_idx {
            pi = si + 1;
            match_idx += 1;
            ti = match_idx;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == b'*' {
        pi += 1;
    }
    pi == p.len()
}

pub(super) fn host_matches_override(host: &str, port: u16, overrides: &[String]) -> bool {
    let clean = host.trim().trim_matches(['[', ']']).to_ascii_lowercase();
    if is_loopback_host(&clean) {
        return true;
    }
    let host_port = format!("{clean}:{port}");
    for raw_pat in overrides {
        if raw_pat == "<local>" {
            if !clean.contains('.') && !clean.contains(':') {
                return true;
            }
            continue;
        }
        let pat = raw_pat
            .strip_prefix("http://")
            .or_else(|| raw_pat.strip_prefix("https://"))
            .unwrap_or(raw_pat);
        if pat.is_empty() {
            continue;
        }
        if pat.contains(':') && !pat.starts_with('[') {
            if wildcard_match(pat, &host_port) {
                return true;
            }
        } else if let Some(suffix) = pat.strip_prefix('.') {
            if clean == suffix || clean.ends_with(pat) {
                return true;
            }
        } else if wildcard_match(pat, &clean) {
            return true;
        }
    }
    false
}

pub(super) fn upstream_endpoint(upstream: &Upstream) -> Option<&str> {
    match upstream {
        Upstream::Direct => None,
        Upstream::Http { host_port, .. } | Upstream::Socks5 { host_port, .. } => Some(host_port),
    }
}

pub(super) fn is_self_proxy(upstream: &Upstream, self_port: u16) -> bool {
    let Some(ep) = upstream_endpoint(upstream) else {
        return false;
    };
    let Some((h, p_str)) = ep.rsplit_once(':') else {
        return false;
    };
    p_str.parse::<u16>().ok() == Some(self_port) && is_loopback_host(h)
}

pub(super) fn resolve_system_proxy_from_config(
    cfg: &SystemProxyConfig,
    host: &str,
    port: u16,
    is_connect: bool,
    self_port: u16,
) -> Option<Upstream> {
    if host_matches_override(host, port, &cfg.overrides) {
        return None;
    }
    let chosen = if is_connect {
        cfg.https
            .as_ref()
            .or(cfg.default_proxy.as_ref())
            .or(cfg.http.as_ref())
            .or(cfg.socks.as_ref())
    } else {
        cfg.http
            .as_ref()
            .or(cfg.default_proxy.as_ref())
            .or(cfg.https.as_ref())
            .or(cfg.socks.as_ref())
    }?;
    if is_self_proxy(chosen, self_port) {
        return None;
    }
    Some(chosen.clone())
}

#[cfg(windows)]
pub(super) fn read_windows_system_proxy_raw() -> Option<SystemProxyConfig> {
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW,
    };
    use windows::core::w;

    let subkey = w!(r"Software\Microsoft\Windows\CurrentVersion\Internet Settings");
    let mut enabled: u32 = 0;
    let mut enabled_len: u32 = size_of::<u32>() as u32;
    // SAFETY: Both key strings are NUL-terminated. The return buffer is an
    // aligned live DWORD of exactly enabled_len bytes, limited to REG_DWORD.
    let rc = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey,
            w!("ProxyEnable"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut enabled as *mut u32).cast()),
            Some(&mut enabled_len),
        )
    };
    if rc.is_err() || enabled == 0 {
        return None;
    }

    let mut srv_buf = [0u16; 1024];
    let mut srv_bytes: u32 = (srv_buf.len() * 2) as u32;
    // SAFETY: srv_bytes is the writable byte capacity of the live UTF-16 array.
    // The API takes the buffers only for the duration of this call.
    let rc_srv = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey,
            w!("ProxyServer"),
            RRF_RT_REG_SZ,
            None,
            Some(srv_buf.as_mut_ptr().cast()),
            Some(&mut srv_bytes),
        )
    };
    if rc_srv.is_err() || srv_bytes < 2 || !srv_bytes.is_multiple_of(2) {
        return None;
    }
    let srv_slice = srv_buf.get(..srv_bytes as usize / 2 - 1)?;
    let server_raw = String::from_utf16_lossy(srv_slice);

    let mut ovr_buf = [0u16; 2048];
    let mut ovr_bytes: u32 = (ovr_buf.len() * 2) as u32;
    // SAFETY: NUL-terminated value name and bounded UTF-16 destination are
    // valid until the synchronous registry read returns.
    let rc_ovr = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey,
            w!("ProxyOverride"),
            RRF_RT_REG_SZ,
            None,
            Some(ovr_buf.as_mut_ptr().cast()),
            Some(&mut ovr_bytes),
        )
    };
    let override_raw = if rc_ovr.is_ok() && ovr_bytes >= 2 && ovr_bytes.is_multiple_of(2) {
        let ovr_slice = ovr_buf.get(..ovr_bytes as usize / 2 - 1)?;
        String::from_utf16_lossy(ovr_slice)
    } else {
        String::new()
    };

    parse_system_proxy_server(&server_raw, &override_raw)
}

#[cfg(not(windows))]
pub(super) fn read_windows_system_proxy_raw() -> Option<SystemProxyConfig> {
    None
}

pub(super) type SystemProxyCache = Mutex<Option<(Instant, Option<SystemProxyConfig>)>>;

#[cfg(test)]
pub(super) type TestSysProxyOverride = Mutex<Option<Option<SystemProxyConfig>>>;

#[cfg(test)]
pub(super) static TEST_SYS_PROXY_OVERRIDE: OnceLock<TestSysProxyOverride> = OnceLock::new();

pub(super) fn read_system_proxy_cached() -> Option<SystemProxyConfig> {
    #[cfg(test)]
    if let Some(guard) = TEST_SYS_PROXY_OVERRIDE.get()
        && let Some(overridden) = guard.lock().or_recover().clone()
    {
        return overridden;
    }

    static CACHE: OnceLock<SystemProxyCache> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    {
        let guard = cache.lock().or_recover();
        if let Some((ts, ref cfg)) = *guard
            && ts.elapsed() < SYS_PROXY_CACHE_TTL
        {
            return cfg.clone();
        }
    }
    let fresh = read_windows_system_proxy_raw();
    *cache.lock().or_recover() = Some((Instant::now(), fresh.clone()));
    fresh
}

pub(super) fn resolve_system_proxy(
    host: &str,
    port: u16,
    is_connect: bool,
    self_port: u16,
) -> Option<Upstream> {
    let cfg = read_system_proxy_cached()?;
    resolve_system_proxy_from_config(&cfg, host, port, is_connect, self_port)
}

/// Returns the current Windows system proxy as a reqwest-compatible URL (e.g. `http://127.0.0.1:7897`
/// or `socks5://127.0.0.1:10808`) for external hosts, reusing the same cached registry reader.
pub fn system_proxy_url_for_host(host: &str, port: u16, is_https: bool) -> Option<String> {
    match &resolve_system_proxy(host, port, is_https, 0)? {
        Upstream::Direct => None,
        Upstream::Http { host_port, .. } => Some(format!("http://{host_port}")),
        Upstream::Socks5 { host_port, .. } => Some(format!("socks5://{host_port}")),
    }
}
