use crate::core::clock::now;
use crate::network::address::proxy_display;
use crate::network::address::proxy_parts;
use crate::network::geo_policy::ProbeResult;
use serde::Deserialize;
use serde::Serialize;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeduplicateRoutesReport {
    pub removed: usize,
    pub kept: usize,
    pub remapped_profiles: usize,
}

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Route {
    pub id: String,
    pub name: String,
    pub address: String,
    pub note: String,
    pub group: String,
    pub country: String,
    pub country_code: String,
    pub city: String,
    pub timezone: String,
    pub asn: String,
    pub isp: String,
    pub last_ip: String,
    pub last_latency_ms: Option<u64>,
    #[serde(default)]
    pub recent_latencies: Vec<i32>,
    pub last_error: String,
    pub last_checked_at: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cached_probe: Option<ProbeResult>,
    pub created: u64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RouteView {
    pub id: String,
    pub name: String,
    pub address_display: String,
    pub scheme: String,
    pub host_port: String,
    pub has_auth: bool,
    pub note: String,
    pub group: String,
    pub country: String,
    pub country_code: String,
    pub city: String,
    pub timezone: String,
    pub asn: String,
    pub isp: String,
    pub last_ip: String,
    pub last_latency_ms: Option<u64>,
    pub recent_latencies: Vec<i32>,
    pub last_error: String,
    pub last_checked_at: u64,
    pub created: u64,
}

impl Route {
    pub fn record_probe(&mut self, result: &ProbeResult) {
        self.last_checked_at = result.at;
        self.last_error.clone_from(&result.error);
        self.record_probe_latency(result.ok, result.ms);
        self.last_latency_ms = result.ok.then_some(result.ms);
        self.cached_probe = None;
        if !result.ok {
            return;
        }
        self.last_ip.clone_from(&result.ip);
        // Even an IP-only response replaces the previous exit's region.
        self.country.clone_from(&result.country);
        self.country_code.clone_from(&result.country_code);
        self.city.clone_from(&result.city);
        self.timezone.clone_from(&result.timezone);
        self.asn.clone_from(&result.asn);
        self.isp.clone_from(&result.isp);
        if !result.timezone.is_empty() {
            self.cached_probe = Some(result.clone());
        }
    }

    pub fn fresh_geo(&self, at: u64) -> Option<&ProbeResult> {
        const MAX_AGE_SECONDS: u64 = 15 * 60;
        let probe = self.cached_probe.as_ref()?;
        (probe.ok
            && self.last_error.is_empty()
            && !probe.timezone.trim().is_empty()
            && probe.at == self.last_checked_at
            && probe.at > 0
            && at.checked_sub(probe.at)? <= MAX_AGE_SECONDS)
            .then_some(probe)
    }

    pub fn record_probe_latency(&mut self, ok: bool, ms: u64) {
        let sample: i32 = if ok {
            (ms.min(i32::MAX as u64) as i32).max(1)
        } else {
            -1
        };
        self.recent_latencies.push(sample);
        if self.recent_latencies.len() > 6 {
            let drain = self.recent_latencies.len() - 6;
            self.recent_latencies.drain(0..drain);
        }
    }

    pub fn new_id() -> String {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        format!(
            "rt-{}-{}-{}",
            now(),
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )
    }

    pub fn view(&self) -> RouteView {
        let parts = proxy_parts(&self.address).ok().flatten();
        RouteView {
            id: self.id.clone(),
            name: self.name.clone(),
            address_display: proxy_display(&self.address),
            scheme: parts
                .as_ref()
                .map(|p| p.scheme.clone())
                .unwrap_or_else(|| "http".into()),
            host_port: parts
                .as_ref()
                .map(|p| p.host_port.clone())
                .unwrap_or_default(),
            has_auth: parts.is_some_and(|p| p.credentials.is_some()),
            note: self.note.clone(),
            group: self.group.clone(),
            country: self.country.clone(),
            country_code: self.country_code.clone(),
            city: self.city.clone(),
            timezone: self.timezone.clone(),
            asn: self.asn.clone(),
            isp: self.isp.clone(),
            last_ip: self.last_ip.clone(),
            last_latency_ms: self.last_latency_ms,
            recent_latencies: self.recent_latencies.clone(),
            last_error: self.last_error.clone(),
            last_checked_at: self.last_checked_at,
            created: self.created,
        }
    }
}
