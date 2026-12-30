//! Data models, address normalization, and secret scrubbing for evening roll-call check-in.
//!
//! Protocol design adapted with MIT attribution from `Mahiroa/fzu-auto-checkin`.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const DEFAULT_BASE_URL: &str = "https://yzsxg.fzu.edu.cn";
pub const DEFAULT_SSO_URL: &str = "https://sso.fzu.edu.cn/login";
pub const DEFAULT_SERVICE_URL: &str =
    "https://yzsxg.fzu.edu.cn/livecloud/project/fzu/attn/oauth2/callback.action";
pub const DEFAULT_JITTER_RADIUS_M: f64 = 200.0;
pub const ACTUAL_LOCATION_CAMPUS: &str = "旗山校区";
const ACTUAL_NEAR_SEP: &str = "靠近";
const ACTUAL_DUP_RUNES: usize = 3;
const ACTUAL_MERGE_RUNES: usize = 4;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RollCallLocationItem {
    #[serde(default)]
    pub longitude: String,
    #[serde(default)]
    pub latitude: String,
    #[serde(default)]
    pub actual_location: String,
    #[serde(default = "default_weight")]
    pub weight: f64,
}

fn default_weight() -> f64 {
    1.0
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RollCallScheduleConfig {
    #[serde(default = "default_window_start")]
    pub window_start: String,
    #[serde(default = "default_window_end")]
    pub window_end: String,
    #[serde(default = "default_times")]
    pub times: Vec<String>,
    #[serde(default = "default_time_jitter")]
    pub time_jitter_minutes: f64,
}

fn default_window_start() -> String {
    "21:30".into()
}
fn default_window_end() -> String {
    "23:59".into()
}
fn default_times() -> Vec<String> {
    vec!["21:35".into(), "22:15".into(), "23:00".into()]
}
fn default_time_jitter() -> f64 {
    5.0
}

impl Default for RollCallScheduleConfig {
    fn default() -> Self {
        Self {
            window_start: default_window_start(),
            window_end: default_window_end(),
            times: default_times(),
            time_jitter_minutes: default_time_jitter(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RollCallVacationRange {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub start: String,
    #[serde(default)]
    pub end: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RollCallNotifyConfig {
    #[serde(default = "default_notify_type")]
    pub notify_type: String,
    #[serde(default)]
    pub serverchan_key: String,
    #[serde(default)]
    pub pushplus_token: String,
    #[serde(default)]
    pub bark_url: String,
    #[serde(default)]
    pub wecom_webhook: String,
}

fn default_notify_type() -> String {
    "none".into()
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RollCallConfig {
    #[serde(default)]
    pub auto_enabled: bool,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub token: String,
    #[serde(default)]
    pub cookie: String,
    #[serde(default)]
    pub longitude: String,
    #[serde(default)]
    pub latitude: String,
    #[serde(default)]
    pub actual_location: String,
    #[serde(default)]
    pub locations: Vec<RollCallLocationItem>,
    #[serde(default = "default_jitter_m")]
    pub location_jitter_m: f64,
    #[serde(default)]
    pub schedule: RollCallScheduleConfig,
    #[serde(default)]
    pub skip_ranges: Vec<RollCallVacationRange>,
    #[serde(default)]
    pub notify: RollCallNotifyConfig,
    #[serde(default)]
    pub updated_at_ms: u64,
}

fn default_jitter_m() -> f64 {
    DEFAULT_JITTER_RADIUS_M
}

impl Default for RollCallConfig {
    fn default() -> Self {
        Self {
            auto_enabled: false,
            username: String::new(),
            password: String::new(),
            token: String::new(),
            cookie: String::new(),
            longitude: String::new(),
            latitude: String::new(),
            actual_location: String::new(),
            locations: Vec::new(),
            location_jitter_m: DEFAULT_JITTER_RADIUS_M,
            schedule: RollCallScheduleConfig::default(),
            skip_ranges: Vec::new(),
            notify: RollCallNotifyConfig::default(),
            updated_at_ms: 0,
        }
    }
}

impl RollCallConfig {
    pub fn has_any_credential(&self) -> bool {
        !self.token.trim().is_empty()
            || !self.cookie.trim().is_empty()
            || (!self.username.trim().is_empty() && !self.password.is_empty())
    }

    pub fn has_login_credential(&self) -> bool {
        !self.cookie.trim().is_empty()
            || (!self.username.trim().is_empty() && !self.password.is_empty())
    }

    pub fn has_location(&self) -> bool {
        if !self.locations.is_empty() {
            return self.locations.iter().all(|l| {
                l.longitude.trim().parse::<f64>().is_ok()
                    && l.latitude.trim().parse::<f64>().is_ok()
            });
        }
        self.longitude.trim().parse::<f64>().is_ok() && self.latitude.trim().parse::<f64>().is_ok()
    }

    pub fn masked_view(&self) -> RollCallConfigView {
        RollCallConfigView {
            auto_enabled: self.auto_enabled,
            username: self.username.clone(),
            has_password: !self.password.is_empty(),
            has_token: !self.token.trim().is_empty(),
            token_preview: mask_secret(&self.token),
            has_cookie: !self.cookie.trim().is_empty(),
            longitude: self.longitude.clone(),
            latitude: self.latitude.clone(),
            actual_location: self.actual_location.clone(),
            locations: self.locations.clone(),
            location_jitter_m: self.location_jitter_m,
            schedule: self.schedule.clone(),
            skip_ranges: self.skip_ranges.clone(),
            notify: RollCallNotifyView {
                notify_type: self.notify.notify_type.clone(),
                has_serverchan_key: !self.notify.serverchan_key.trim().is_empty(),
                has_pushplus_token: !self.notify.pushplus_token.trim().is_empty(),
                bark_url_set: !self.notify.bark_url.trim().is_empty(),
                wecom_webhook_set: !self.notify.wecom_webhook.trim().is_empty(),
            },
            updated_at_ms: self.updated_at_ms,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RollCallNotifyView {
    pub notify_type: String,
    pub has_serverchan_key: bool,
    pub has_pushplus_token: bool,
    pub bark_url_set: bool,
    pub wecom_webhook_set: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RollCallConfigView {
    pub auto_enabled: bool,
    pub username: String,
    pub has_password: bool,
    pub has_token: bool,
    pub token_preview: String,
    pub has_cookie: bool,
    pub longitude: String,
    pub latitude: String,
    pub actual_location: String,
    pub locations: Vec<RollCallLocationItem>,
    pub location_jitter_m: f64,
    pub schedule: RollCallScheduleConfig,
    pub skip_ranges: Vec<RollCallVacationRange>,
    pub notify: RollCallNotifyView,
    pub updated_at_ms: u64,
}

/// Patch request from UI: `None` preserves existing secret; `Some("")` clears it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RollCallConfigPatch {
    pub auto_enabled: Option<bool>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub token: Option<String>,
    pub cookie: Option<String>,
    pub longitude: Option<String>,
    pub latitude: Option<String>,
    pub actual_location: Option<String>,
    pub locations: Option<Vec<RollCallLocationItem>>,
    pub location_jitter_m: Option<f64>,
    pub schedule: Option<RollCallScheduleConfig>,
    pub skip_ranges: Option<Vec<RollCallVacationRange>>,
    pub notify_type: Option<String>,
    pub serverchan_key: Option<String>,
    pub pushplus_token: Option<String>,
    pub bark_url: Option<String>,
    pub wecom_webhook: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DayPlanCache {
    pub date: String,
    pub start: String,
    pub end: String,
    pub late_line: String,
    pub has_plan: bool,
    pub checked: bool,
    pub fstate: String,
    pub polygon_count: usize,
    pub fetched_at_ms: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RollCallRuntimeState {
    pub last_success_date: String,
    pub last_attempt_ms: u64,
    pub last_run_id: String,
    pub last_slot_key: String,
    pub day_cache: Option<DayPlanCache>,
    #[serde(default)]
    pub notified: BTreeMap<String, Vec<String>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunLocation {
    pub lon: f64,
    pub lat: f64,
    pub label: String,
    pub jittered: bool,
    pub actual_location: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunRecord {
    pub id: String,
    pub mode: String,
    pub status: String,
    pub started_at_ms: u64,
    pub finished_at_ms: u64,
    pub campus: String,
    pub is_late: bool,
    pub location: Option<RunLocation>,
    pub error: String,
    pub logs: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingSmsView {
    pub session_id: String,
    pub phone_masked: String,
    pub tip: String,
    pub resend_after_secs: u64,
    pub expire_secs: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RollCallStatusSnapshot {
    pub config: RollCallConfigView,
    pub state: RollCallRuntimeState,
    pub running: bool,
    pub has_credential: bool,
    pub has_location: bool,
    pub today_date: String,
    pub today_done: bool,
    pub active_vacation: Option<String>,
    pub pending_sms: Option<PendingSmsView>,
    pub recent_runs: Vec<RunRecord>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SsoStartResponse {
    pub status: String,
    pub message: String,
    pub token_preview: String,
    pub pending_sms: Option<PendingSmsView>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SmsSendResponse {
    pub ok: bool,
    pub message: String,
    pub resend_after_secs: u64,
    pub expire_secs: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActionResult {
    pub ok: bool,
    pub message: String,
    pub run: Option<RunRecord>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedPlace {
    pub lon: f64,
    pub lat: f64,
    pub actual_location: String,
    pub label: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct CampusHit {
    pub id: String,
    pub name: String,
}

/// Mask secret string showing at most first 4 and last 4 characters.
pub fn mask_secret(raw: &str) -> String {
    let s = raw.trim();
    if s.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= 8 {
        return "****".into();
    }
    let head: String = chars.iter().take(4).collect();
    let tail: String = chars.iter().skip(chars.len() - 4).collect();
    format!("{head}****{tail}")
}

/// Mask phone number keeping first 3 and last 4 digits.
pub fn mask_phone(raw: &str) -> String {
    let s = raw.trim();
    let chars: Vec<char> = s.chars().collect();
    if chars.len() < 7 {
        return s.to_owned();
    }
    let head: String = chars.iter().take(3).collect();
    let tail: String = chars.iter().skip(chars.len() - 4).collect();
    format!("{head}****{tail}")
}

/// Scrub configured secrets out of error/log messages before saving or showing.
pub fn scrub_secrets(text: &str, cfg: &RollCallConfig) -> String {
    let mut out = text.to_owned();
    for secret in [
        cfg.password.as_str(),
        cfg.token.trim(),
        cfg.cookie.trim(),
        cfg.notify.serverchan_key.trim(),
        cfg.notify.pushplus_token.trim(),
        cfg.notify.bark_url.trim(),
        cfg.notify.wecom_webhook.trim(),
    ] {
        if secret.len() >= 4 {
            out = out.replace(secret, "***");
        }
    }
    if out.len() > 600 {
        let mut end = 600;
        while end > 0 && !out.is_char_boundary(end) {
            end -= 1;
        }
        out.truncate(end);
        out.push('…');
    }
    out
}

/// Exact 4-rule idempotent location text normalizer matching `fzu-auto-checkin` `address.go`.
pub fn normalize_actual_location(raw: &str) -> String {
    let text = collapse_location_space(raw);
    if text.is_empty() {
        return String::new();
    }
    let (body, tagged) = split_campus_tag(&text);
    let body = body
        .strip_prefix(ACTUAL_LOCATION_CAMPUS)
        .unwrap_or(body)
        .trim();
    let body = merge_near_clauses(body);
    let body = collapse_adjacent_repeat(&body);
    let body = body.trim();
    if body.is_empty() {
        return if tagged {
            ACTUAL_LOCATION_CAMPUS.into()
        } else {
            String::new()
        };
    }
    if tagged || has_admin_prefix(body) {
        format!("{ACTUAL_LOCATION_CAMPUS} {body}")
    } else {
        body.to_owned()
    }
}

fn collapse_location_space(raw: &str) -> String {
    let cleaned = raw.replace(['\u{200b}', '\u{feff}', '\u{00a0}', '\u{3000}'], " ");
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn split_campus_tag(text: &str) -> (&str, bool) {
    if let Some(rest) = text.strip_prefix(ACTUAL_LOCATION_CAMPUS) {
        (rest.trim(), true)
    } else {
        (text, false)
    }
}

fn has_admin_prefix(body: &str) -> bool {
    ["福建省", "福州市", "闽侯县"]
        .iter()
        .any(|head| body.starts_with(head))
}

fn merge_near_clauses(text: &str) -> String {
    let mut parts = text.split(ACTUAL_NEAR_SEP);
    let Some(first) = parts.next() else {
        return String::new();
    };
    let mut acc = first.trim().to_owned();
    for part in parts {
        acc = merge_head_tail(&acc, part.trim());
    }
    acc
}

fn merge_head_tail(head: &str, tail: &str) -> String {
    if tail.is_empty() {
        return head.to_owned();
    }
    if head.is_empty() {
        return tail.to_owned();
    }
    if head.contains(tail) {
        return head.to_owned();
    }
    if tail.contains(head) {
        return tail.to_owned();
    }
    let h: Vec<char> = head.chars().collect();
    let t: Vec<char> = tail.chars().collect();
    let limit = h.len().min(t.len());
    for k in (ACTUAL_MERGE_RUNES..=limit).rev() {
        if h[h.len() - k..] == t[..k] {
            let suffix: String = t[k..].iter().collect();
            return format!("{head}{suffix}");
        }
    }
    format!("{head}{ACTUAL_NEAR_SEP}{tail}")
}

fn collapse_adjacent_repeat(text: &str) -> String {
    let mut runes: Vec<char> = text.chars().collect();
    loop {
        let mut changed = false;
        let mut i = 0;
        while i + 2 * ACTUAL_DUP_RUNES <= runes.len() {
            let max_k = (runes.len() - i) / 2;
            let mut found = None;
            for k in (ACTUAL_DUP_RUNES..=max_k).rev() {
                if runes[i..i + k] == runes[i + k..i + 2 * k] {
                    found = Some(k);
                    break;
                }
            }
            if let Some(k) = found {
                runes.drain(i + k..i + 2 * k);
                changed = true;
                break;
            }
            i += 1;
        }
        if !changed {
            return runes.into_iter().collect();
        }
    }
}
