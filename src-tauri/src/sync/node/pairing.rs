use super::types::{CODE_ALPHABET, PAIRING_CODE_LEN, ParsedPairingUri};
use crate::sync::framing::SyncResult;

use getrandom::rand_core::TryRng;
use iroh::EndpointId;
use std::net::SocketAddr;
use std::str::FromStr;
use url::{Url, form_urlencoded};

/// Constant-time byte slice equality check for pairing code verification.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Generates a 32-character CSPRNG one-time pairing code (~190.5 bits of entropy).
pub fn generate_pairing_code() -> SyncResult<String> {
    let mut rng = getrandom::SysRng;
    let mut code = String::with_capacity(PAIRING_CODE_LEN);
    let mut buf = [0u8; 64];
    // 248 = 62 * 4 -> unbiased rejection sampling over 62-char URL-safe alphabet
    const REJECT_THRESHOLD: u8 = 248;

    while code.len() < PAIRING_CODE_LEN {
        rng.try_fill_bytes(&mut buf)
            .map_err(|e| format!("CSPRNG failure: {e}"))?;
        for &byte in &buf {
            if byte < REJECT_THRESHOLD {
                code.push(CODE_ALPHABET[(byte % 62) as usize] as char);
                if code.len() == PAIRING_CODE_LEN {
                    break;
                }
            }
        }
    }
    Ok(code)
}

/// Builds a pairing QR URI per `SYNC_PROTOCOL_V2.md` §3.3.
pub fn build_pairing_uri(
    node_id: &EndpointId,
    code: &str,
    relay_url: Option<&str>,
    addrs: &[SocketAddr],
    device_name: &str,
    expires_at_sec: u64,
) -> String {
    let addrs_csv = addrs
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let query = form_urlencoded::Serializer::new(String::new())
        .append_pair("node", &node_id.to_string())
        .append_pair("code", code)
        .append_pair("relay", relay_url.unwrap_or(""))
        .append_pair("addrs", &addrs_csv)
        .append_pair("name", device_name)
        .append_pair("exp", &expires_at_sec.to_string())
        .finish();
    format!("lumapocket://pair/v2?{query}")
}

/// Parses and validates a `lumapocket://pair/v2?...` QR URI.
pub fn parse_pairing_uri(uri: &str) -> SyncResult<ParsedPairingUri> {
    let parsed = Url::parse(uri)?;
    if parsed.scheme() != "lumapocket"
        || parsed.host_str() != Some("pair")
        || parsed.path() != "/v2"
    {
        return Err("invalid lumapocket pairing URI scheme/path".into());
    }

    let mut node = None;
    let mut code = None;
    let mut relay = None;
    let mut addrs_raw = None;
    let mut name = None;
    let mut exp = None;

    for (k, v) in parsed.query_pairs() {
        match k.as_ref() {
            "node" => node = Some(v.into_owned()),
            "code" => code = Some(v.into_owned()),
            "relay" => {
                if !v.is_empty() {
                    relay = Some(v.into_owned());
                }
            }
            "addrs" => addrs_raw = Some(v.into_owned()),
            "name" => name = Some(v.into_owned()),
            "exp" => exp = Some(v.into_owned()),
            _ => {}
        }
    }

    let node_str = node.ok_or("missing node parameter in pairing URI")?;
    let node_id = EndpointId::from_str(&node_str)?;
    let code = code
        .filter(|c| c.len() == PAIRING_CODE_LEN)
        .ok_or("missing or invalid pairing code in URI")?;
    let name = name.unwrap_or_else(|| "LumaBrowse".to_owned());
    let expires_at_sec: u64 = exp.ok_or("missing exp parameter in pairing URI")?.parse()?;

    let mut addrs = Vec::new();
    if let Some(csv) = addrs_raw {
        for part in csv.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            if let Ok(addr) = SocketAddr::from_str(part) {
                addrs.push(addr);
            }
        }
    }

    Ok(ParsedPairingUri {
        node_id,
        code,
        relay_url: relay,
        addrs,
        name,
        expires_at_sec,
    })
}
