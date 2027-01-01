//! In-memory, session-scoped activity. Never store page contents, scripts or typed text.
use crate::browser::dashboard_url::is_dashboard_url;
use crate::core::{RecoverLock, clock::now};
use crate::network::address::web_url;
use serde::Serialize;
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
};

use std::time::{Duration, Instant};

const EVENT_LIMIT: usize = 40;

#[derive(Clone, Debug, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiActivityEvent {
    pub id: u64,
    pub timestamp: u64,
    pub kind: String,
    pub summary: String,
    pub detail: Option<String>,
    pub url: Option<String>,
    pub duration_ms: Option<u64>,
    pub ok: bool,
    pub severity: String,
}

#[derive(Clone, Debug, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiProfileSummary {
    pub profile_id: u32,
    pub status: String,
    pub last_action: Option<String>,
    pub last_action_at: Option<u64>,
    pub alert_reason: Option<String>,
    pub human_takeover: bool,
    pub takeover_until: Option<u64>,
    pub takeover_remaining_secs: u64,
    pub takeover_reason: Option<String>,
    pub recent_events: Vec<AiActivityEvent>,
}

fn clipped(s: &str, limit: usize) -> String {
    crate::core::validation::activity_text(s)
        .chars()
        .filter(|c| !c.is_control())
        .take(limit)
        .collect()
}

fn safe_url(raw: &str) -> Option<String> {
    let mut url = web_url(raw).ok()?;
    url.set_query(None);
    url.set_fragment(None);
    Some(clipped(url.as_str(), 240))
}

/// Match checkpoint titles and URL path segments, never arbitrary query strings
/// (e.g. search results about a captcha or a redirect back to a login page).
pub fn detect_human_attention_cue(url: &str, title: &str) -> Option<String> {
    let t = title.trim().to_ascii_lowercase();
    let path = url
        .split(['?', '#'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let route = path
        .split_once("://")
        .and_then(|(_, rest)| rest.split_once('/'))
        .map_or("", |(_, p)| p.trim_matches('/'));
    let segment = route.rsplit('/').next().unwrap_or_default();
    let head = t
        .split(['|', '–', '—'])
        .next()
        .unwrap_or_default()
        .split(" - ")
        .next()
        .unwrap_or_default()
        .trim_end_matches(['.', '…', '!', '！'])
        .trim();
    let reason = if matches!(
        head,
        "captcha"
            | "recaptcha"
            | "hcaptcha"
            | "turnstile"
            | "just a moment"
            | "verify you are human"
            | "verify that you are human"
            | "are you human?"
            | "cloudflare challenge"
            | "security verification"
            | "安全验证"
            | "人机验证"
            | "请完成人机验证"
            | "请稍候"
    ) || t.contains("verify you are human")
        || t.contains("verify that you are human")
        || t.contains("checking your browser")
        || t.contains("人机验证")
        || head.starts_with("please complete the captcha")
        || head.starts_with("please solve the captcha")
        || t.contains("captcha challenge")
        || t.contains("captcha verification")
        || t.contains("cloudflare turnstile")
        || t.ends_with(" | cloudflare") && t.contains("attention required")
        || route.contains("cdn-cgi/challenge")
        || path.starts_with("https://challenges.cloudflare.com/")
        || matches!(
            segment,
            "captcha" | "recaptcha" | "hcaptcha" | "turnstile" | "verify-human"
        ) {
        "检测到人机验证，请人工接管"
    } else if head.starts_with("access denied")
        || head.starts_with("403 forbidden")
        || head.starts_with("http 403 forbidden")
        || matches!(
            head,
            "403" | "http 403" | "error 403" | "拒绝访问" | "访问被拒绝"
        )
        || matches!(segment, "403" | "access-denied")
    {
        "访问被拒绝（403），请人工检查"
    } else if head.starts_with("too many requests")
        || head.starts_with("429 too many requests")
        || head.starts_with("http 429 too many requests")
        || matches!(head, "429" | "http 429" | "error 429" | "请求过多")
        || segment == "429"
    {
        "请求过多（429），请人工检查"
    } else if matches!(
        head,
        "login" | "log in" | "sign in" | "登录" | "登陆" | "请登录" | "账号登录" | "用户登录"
    ) || head.starts_with("sign in to ")
        || head.starts_with("log in to ")
        || matches!(
            segment,
            "login" | "signin" | "sign-in" | "log-in" | "login.html" | "login.aspx"
        )
    {
        "页面需要登录，请人工接管"
    } else {
        return None;
    };
    Some(reason.into())
}

#[derive(Default)]
struct Profile {
    events: VecDeque<AiActivityEvent>,
    alert: Option<String>,
    until: Option<u64>,
    generation: u64,
    revision: u64,
    active: usize,
    quiet_since: Option<Instant>,
    last_attempt: Option<Instant>,
    collection_round: usize,
    reason: Option<String>,
    last_mcp: Option<u64>,
    // Only for session recovery. This value is never serialized in a timeline.
    recovery_url: Option<String>,
}

impl Profile {
    fn push(
        &mut self,
        kind: &str,
        summary: &str,
        ok: bool,
        at: u64,
    ) -> Option<&mut AiActivityEvent> {
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        if self.events.len() >= EVENT_LIMIT {
            self.events.pop_back();
        } else if self.events.len() == self.events.capacity() && self.events.len() > EVENT_LIMIT / 2
        {
            // Grow lazily, but the last allocation only needs the remaining
            // slots. Ordinary geometric growth would keep 64 slots per busy profile.
            self.events.reserve_exact(EVENT_LIMIT - self.events.len());
        }
        let event = AiActivityEvent {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            timestamp: at,
            kind: kind.into(),
            summary: clipped(summary, 160),
            detail: None,
            url: None,
            duration_ms: None,
            ok,
            severity: if ok {
                "info"
            } else if matches!(kind, "alert" | "takeover") {
                "warn"
            } else {
                "error"
            }
            .into(),
        };
        self.touch();
        self.events.push_front(event);
        self.events.front_mut()
    }

    fn touch(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.quiet_since = Some(Instant::now());
    }

    fn unattended(&self) -> bool {
        self.active == 0 && self.until.is_none_or(|end| end <= now()) && self.alert.is_none()
    }

    fn remaining(&self, at: Instant, interval: Duration) -> Duration {
        if !self.unattended() {
            return interval;
        }
        let since = self.quiet_since.max(self.last_attempt).unwrap_or(at);
        interval.saturating_sub(at.saturating_duration_since(since))
    }

    fn expire(&mut self, at: u64) {
        if self.until.is_some_and(|end| end <= at) {
            self.until = None;
            self.reason = None;
            self.push("takeover", "人工接管到期，已交还 AI", true, at);
        }
    }

    fn summary(&self, profile_id: u32, limit: usize, at: u64) -> AiProfileSummary {
        let status = if self.until.is_some() {
            "human_takeover"
        } else if self.alert.is_some() {
            "needs_human"
        } else if self.last_mcp.is_some_and(|ts| at.saturating_sub(ts) < 30) {
            "ai_working"
        } else {
            "idle"
        };
        AiProfileSummary {
            profile_id,
            status: status.into(),
            last_action: self.events.front().map(|ev| ev.summary.clone()),
            last_action_at: self.events.front().map(|ev| ev.timestamp),
            alert_reason: self.alert.clone(),
            human_takeover: self.until.is_some(),
            takeover_until: self.until,
            takeover_remaining_secs: self.until.unwrap_or_default().saturating_sub(at),
            takeover_reason: self.reason.clone(),
            recent_events: self.events.iter().take(limit).cloned().collect(),
        }
    }
}

type Profiles = Arc<Mutex<BTreeMap<u32, Profile>>>;
type OnChange = Box<dyn Fn(u32) + Send + Sync>;

/// Scoped to a single launch. A late return from a disconnected client must
/// never decrement the active count of a replacement browser.
#[must_use]
pub(crate) struct ActivityGuard {
    profiles: Profiles,
    id: u32,
    generation: u64,
}

impl Drop for ActivityGuard {
    fn drop(&mut self) {
        if let Some(p) = self.profiles.lock().or_recover().get_mut(&self.id)
            && p.generation == self.generation
        {
            p.active -= 1;
            p.touch();
        }
    }
}

#[derive(Clone, Default)]
pub struct AiActivityTracker {
    profiles: Profiles,
    notify: Arc<OnceLock<OnChange>>,
}

impl AiActivityTracker {
    pub fn on_change(&self, notify: impl Fn(u32) + Send + Sync + 'static) {
        let _ = self.notify.set(Box::new(notify));
    }

    pub fn start_profile(&self, id: u32) {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        self.profiles.lock().or_recover().insert(
            id,
            Profile {
                generation: NEXT.fetch_add(1, Ordering::Relaxed),
                quiet_since: Some(Instant::now()),
                ..Default::default()
            },
        );
    }

    pub(crate) fn engage(&self, id: u32) -> Option<ActivityGuard> {
        let mut profiles = self.profiles.lock().or_recover();
        let profile = profiles.get_mut(&id)?;
        profile.active += 1;
        profile.touch();
        Some(ActivityGuard {
            profiles: self.profiles.clone(),
            id,
            generation: profile.generation,
        })
    }

    pub(crate) fn engage_all(&self, ids: &[u32]) -> Vec<ActivityGuard> {
        ids.iter().filter_map(|&id| self.engage(id)).collect()
    }

    /// A collection attempt is not user activity and cannot postpone hibernation.
    pub(crate) fn idle_revision(&self, id: u32, interval: Duration) -> Option<u64> {
        let profiles = self.profiles.lock().or_recover();
        let p = profiles.get(&id)?;
        (p.unattended() && p.quiet_since?.elapsed() >= interval).then_some(p.revision)
    }

    pub(crate) fn remaining(&self, id: u32, at: Instant, interval: Duration) -> Option<Duration> {
        Some(
            self.profiles
                .lock()
                .or_recover()
                .get(&id)?
                .remaining(at, interval),
        )
    }

    /// Charge failures and timeouts as well. Only one sweep may claim this interval.
    pub(crate) fn claim_reclaim(
        &self,
        id: u32,
        at: Instant,
        interval: Duration,
    ) -> Option<(u64, usize)> {
        let mut profiles = self.profiles.lock().or_recover();
        let profile = profiles.get_mut(&id)?;
        if !profile.remaining(at, interval).is_zero() {
            return None;
        }
        profile.last_attempt = Some(at);
        let round = profile.collection_round;
        profile.collection_round = round.wrapping_add(1);
        Some((profile.revision, round))
    }

    pub fn clear_profile(&self, id: u32) {
        if self.remove_profile(id) {
            self.notify_removed(id);
        }
    }
    pub(crate) fn remove_profile(&self, id: u32) -> bool {
        self.profiles.lock().or_recover().remove(&id).is_some()
    }
    pub(crate) fn notify_removed(&self, id: u32) {
        if let Some(notify) = self.notify.get() {
            notify(id);
        }
    }

    // Reads, action gates and writes share the same lazy expiry boundary.
    // A delayed response after process exit must never recreate the entry.
    fn access<T>(&self, id: u32, f: impl FnOnce(&mut Profile, u64) -> T) -> Option<T> {
        let mut profiles = self.profiles.lock().or_recover();
        let p = profiles.get_mut(&id)?;
        let before = p.events.front().map(|e| e.id);
        let at = now();
        p.expire(at);
        let result = f(p, at);
        let changed = before != p.events.front().map(|e| e.id);
        drop(profiles);
        if changed && let Some(notify) = self.notify.get() {
            notify(id);
        }
        Some(result)
    }

    pub fn summary(&self, id: u32, limit: usize) -> Option<AiProfileSummary> {
        self.access(id, |p, at| p.summary(id, limit, at))
    }

    /// Check and enqueue a nonblocking lifecycle command under the takeover lock.
    /// Never wait for a browser reply here. The revision also detects a takeover
    /// that started and ended between two idle checks.
    pub(crate) fn while_unattended<T>(&self, id: u32, action: impl FnOnce(u64) -> T) -> Option<T> {
        let profiles = self.profiles.lock().or_recover();
        let profile = profiles.get(&id)?;
        if !profile.unattended() {
            return None;
        }
        Some(action(profile.revision))
    }

    pub fn set_takeover(
        &self,
        id: u32,
        active: bool,
        duration: Option<u64>,
        reason: Option<&str>,
    ) -> Option<AiProfileSummary> {
        self.access(id, |p, at| {
            p.until = active.then(|| at + duration.unwrap_or(120).clamp(15, 3600));
            p.reason = reason
                .filter(|s| active && !s.trim().is_empty())
                .map(|s| clipped(s.trim(), 300));
            p.alert = None;
            p.last_mcp = None;
            let title = if active {
                "人工接管，已暂停 AI 写入"
            } else {
                "已交还 AI"
            };
            let detail = p.reason.clone();
            if let Some(e) = p.push("takeover", title, true, at) {
                e.detail = detail;
            }
            p.summary(id, EVENT_LIMIT, at)
        })
    }

    pub fn takeover_block_message(&self, id: u32) -> Option<String> {
        self.access(id, |p, at| {
            let rem = p.until?.saturating_sub(at);
            let msg = format!("窗口 #{id} 正在由人工接管中（剩余 {rem}s），已暂停外部 AI 写入；人工点击「交还 AI」后即可继续");
            if let Some(e) = p.push("takeover", "已阻止外部 AI 写入", false, at) { e.detail = Some(msg.clone()); }
            Some(msg)
        }).flatten()
    }

    pub fn action(&self, id: u32, kind: &str, summary: &str, ms: u64, ok: bool) {
        self.access(id, |p, at| {
            if kind == "mcp" && p.until.is_none() {
                p.last_mcp = Some(at);
            }
            if let Some(e) = p.push(kind, summary, ok, at) {
                e.duration_ms = Some(ms);
            }
        });
    }

    pub fn recovery_url(&self, id: u32) -> Option<String> {
        self.access(id, |p, _| p.recovery_url.clone()).flatten()
    }

    pub fn navigation(&self, id: u32, url: &str, title: &str) {
        self.access(id, |p, at| {
            let display_url = safe_url(url);
            if display_url.is_some()
                && !is_dashboard_url(url)
                && p.recovery_url.as_deref() != Some(url)
            {
                p.recovery_url = Some(url.into());
            }
            let label = if title.trim().is_empty() || title.contains("://") {
                display_url.as_deref().unwrap_or("新标签页")
            } else {
                title.trim()
            };
            let summary = format!("页面 · {}", clipped(label, 150));
            if let Some(e) = p.push("navigation", &summary, true, at) {
                e.url = display_url;
            }
        });
    }

    pub fn attention(&self, id: u32, cue: Option<String>) {
        self.access(id, |p, at| {
            if p.until.is_some() || cue == p.alert {
                return;
            }
            if let Some(reason) = cue.as_deref() {
                p.push("alert", reason, false, at);
            } else {
                p.push("system", "已离开人工验证页面", true, at);
            }
            p.alert = cue;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activity_redacts_sensitive_titles_and_takeover_reasons() {
        let t = AiActivityTracker::default();
        t.start_profile(1);
        t.navigation(1, "https://example.org/?token=private", "Bearer private");
        t.set_takeover(1, true, None, Some("otpauth://totp/private"));
        t.action(1, "mcp", "http://user:private@localhost", 5, false);
        let s = serde_json::to_string(&t.summary(1, 10)).unwrap();
        assert!(!s.contains("private"));
    }

    #[test]
    fn bounded_newest_first_and_pruned() -> crate::core::Result<()> {
        let t = AiActivityTracker::default();
        t.start_profile(1);
        for i in 0..55 {
            t.action(1, "mcp", &format!("点击 {i}"), i, true);
        }
        let s = t.summary(1, 40).ok_or("missing")?;
        assert_eq!(s.status, "ai_working");
        assert_eq!(s.recent_events.len(), 40);
        assert_eq!(t.access(1, |p, _| p.events.capacity()), Some(EVENT_LIMIT));
        assert_eq!(s.recent_events[0].duration_ms, Some(54));
        assert!(s.recent_events.windows(2).all(|e| e[0].id > e[1].id));
        t.navigation(
            1,
            "https://example.org/p?token=secret#frag",
            &"中".repeat(200),
        );
        let s = t.summary(1, 8).ok_or("missing")?;
        assert_eq!(s.recent_events.len(), 8);
        assert_eq!(
            s.recent_events[0].url.as_deref(),
            Some("https://example.org/p")
        );
        assert!(s.recent_events[0].summary.chars().count() <= 160);
        assert!(safe_url("https://name:pass@example.org").is_none());
        t.clear_profile(1);
        t.action(1, "mcp", "late", 1, true);
        assert!(t.summary(1, 40).is_none());
        Ok(())
    }

    #[test]
    fn repeated_title_updates_keep_one_recovery_url_and_redact_display() {
        let t = AiActivityTracker::default();
        let raw = "https://example.org/article?token=private#state";
        t.start_profile(4);
        t.navigation(4, raw, "Article");
        let previous = t.access(4, |p, _| p.recovery_url.as_deref().map(str::as_ptr));
        t.navigation(4, raw, "Article (2)");
        assert_eq!(
            previous,
            t.access(4, |p, _| p.recovery_url.as_deref().map(str::as_ptr))
        );
        assert_eq!(t.recovery_url(4).as_deref(), Some(raw));
        assert!(
            !serde_json::to_string(&t.summary(4, 40))
                .unwrap()
                .contains("private")
        );
    }

    #[test]
    fn checkpoints_are_deduplicated_and_clear() -> crate::core::Result<()> {
        let t = AiActivityTracker::default();
        t.start_profile(1);
        for title in [
            "CAPTCHA",
            "Just a moment...",
            "Verify you are human",
            "Cloudflare Turnstile",
            "Cloudflare challenge",
            "Access Denied",
            "HTTP 429",
            "HTTP 429 Too Many Requests",
            "Too Many Requests",
            "403 Forbidden",
            "登录",
            "Sign in - Mail",
        ] {
            assert!(detect_human_attention_cue("", title).is_some(), "{title}");
        }
        assert!(detect_human_attention_cue("https://test.net/login?next=/", "").is_some());
        assert!(
            detect_human_attention_cue(
                "https://test.net/search?q=captcha",
                "How to design a login form"
            )
            .is_none()
        );
        for _ in 0..3 {
            t.attention(1, detect_human_attention_cue("", "Just a moment..."));
        }
        let s = t.summary(1, 40).ok_or("missing")?;
        assert_eq!(s.status, "needs_human");
        assert_eq!(s.recent_events.len(), 1);
        t.attention(1, None);
        assert_eq!(t.summary(1, 40).ok_or("missing")?.status, "idle");
        Ok(())
    }

    #[test]
    fn takeover_gate_release_and_lazy_expiry() -> crate::core::Result<()> {
        let t = AiActivityTracker::default();
        t.start_profile(7);
        t.attention(7, Some("验证".into()));
        let s = t
            .set_takeover(7, true, None, Some("登录"))
            .ok_or("missing")?;
        assert!(s.alert_reason.is_none());
        assert_eq!(s.takeover_remaining_secs, 120);
        assert!(
            t.takeover_block_message(7)
                .is_some_and(|m| m.contains("#7"))
        );
        t.attention(7, Some("验证".into()));
        assert_eq!(t.summary(7, 40).ok_or("missing")?.status, "human_takeover");
        let s = t.set_takeover(7, false, None, None).ok_or("missing")?;
        assert!(s.takeover_reason.is_none() && t.takeover_block_message(7).is_none());
        for (secs, expected) in [(1, 15), (9999, 3600)] {
            let s = t
                .set_takeover(7, true, Some(secs), Some("验证"))
                .ok_or("missing")?;
            assert_eq!(s.takeover_remaining_secs, expected);
        }
        t.access(7, |p, at| p.until = Some(at));
        assert!(t.takeover_block_message(7).is_none());
        let s = t.summary(7, 40).ok_or("missing")?;
        assert!(!s.human_takeover && s.takeover_reason.is_none() && s.takeover_until.is_none());
        assert_eq!(s.takeover_remaining_secs, 0);
        Ok(())
    }
}
