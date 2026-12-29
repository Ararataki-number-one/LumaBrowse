use super::types::AiAccountEntry;
use super::types::INVALID;
use super::types::Result;
use super::types::Usage;
use crate::core::RecoverLock;
use crate::core::context::AppState;
use crate::core::model::now_ms;
use serde_json::Value;
use serde_json::json;

impl AiAccountEntry {
    pub(super) fn latency_ms(&self) -> u32 {
        if self.avg_latency_ms == 0 {
            // Older pools have daily totals but no EMA yet.
            self.usage.average()
        } else {
            self.avg_latency_ms
        }
    }
    pub(super) fn health_score(&self) -> u8 {
        if !self.enabled {
            return 0;
        }
        let base: u8 = match self.status.as_str() {
            "ready" | "low" if self.retry_until > now_ms() => 20,
            "ready" => 100,
            "low" => 75,
            "cooldown" => 20,
            _ => return 0,
        };
        let quota = ((100. - self.remaining.unwrap_or(100.).clamp(0., 100.)) / 10.).round() as u8;
        // Interrupted attempts include failures that triggered a switch. Don't
        // penalize the healthy account for successfully taking over a request.
        let failed = self.usage.interrupted;
        let attempts = self.usage.completed.saturating_add(failed).max(1);
        let reliability = (u128::from(failed) * 30 / u128::from(attempts)) as u8;
        let latency = self.latency_ms().saturating_sub(2000).div_ceil(250).min(20) as u8;
        base.saturating_sub(
            quota + reliability + latency + self.consecutive_errors.min(5) as u8 * 6,
        )
    }
    pub(super) fn next_reset_secs(&self) -> i64 {
        let deadline = self.reset.max(self.cooldown).max(self.retry_until);
        deadline.saturating_sub(now_ms()).max(0).saturating_add(999) / 1000
    }
    pub(super) fn ready(&self) -> bool {
        self.enabled
            && self.retry_until <= now_ms()
            && matches!(self.status.as_str(), "ready" | "low")
    }
    pub(super) fn supports(&self, model: Option<&str>) -> bool {
        self.model_filter.is_empty()
            || model.is_none_or(|m| {
                self.model_filter
                    .split(',')
                    .any(|prefix| m.starts_with(prefix))
            })
    }
    pub(super) fn web(&self) -> bool {
        self.mode == "browser_profile"
    }
    pub(super) fn revive(&mut self) -> bool {
        if self.status == "cooldown" && self.cooldown <= now_ms() {
            self.recovery = true;
            self.cooldown = 0;
            self.reset = 0;
            self.status = "ready".into();
            self.error.clear();
            self.remaining = None;
            self.balance.clear();
            true
        } else {
            false
        }
    }
    pub(super) fn cool(&mut self, until: i64) {
        self.status = "cooldown".into();
        self.cooldown = self.cooldown.max(until);
        self.reset = self.cooldown;
        self.recovery = true;
        self.generation = self.generation.saturating_add(1);
    }
    pub(super) fn masked(&self) -> String {
        if self.key.is_empty() {
            String::new()
        } else if self.key.len() < 10 {
            "••••".into()
        } else {
            format!(
                "••••…{}",
                self.key.get(self.key.len() - 4..).unwrap_or_default()
            )
        }
    }
    pub(super) fn view(&self, running: Option<&std::collections::HashSet<u32>>) -> Value {
        let mut v = json!({"id":self.id,"name":self.name,"provider":self.provider,"mode":self.mode,"maskedKey":self.masked(),"profileId":self.profile,"syncUuid":self.uuid,"status":self.status,"remainingPercent":self.remaining,"balanceText":self.balance,"resetAtMs":self.reset,"cooldownUntilMs":self.cooldown,"priority":self.priority,"enabled":self.enabled,"lastCheckedMs":self.checked,"lastError":self.error});
        v["providerRetryUntilMs"] = json!(if self.retry_until > now_ms() {
            self.retry_until
        } else {
            0
        });
        v["modelFilter"] = json!(self.model_filter);
        v["todayRequests"] = json!(self.usage.requests);
        v["todayTokens"] = json!(self.usage.tokens);
        v["avgLatencyMs"] = json!(self.latency_ms());
        v["healthScore"] = json!(self.health_score());
        v["consecutiveErrors"] = json!(self.consecutive_errors);
        v["nextResetSecs"] = json!(self.next_reset_secs());
        if self.retry_until > now_ms() && self.status == "ready" {
            v["resetAtMs"] = json!(self.retry_until);
            v["lastError"] = json!("仍需等待服务商重置");
        }
        if let Some(running) = running {
            v["group"] = json!(self.group);
            v["lowThresholdPercent"] = json!(self.threshold);
            v["windowSec"] = json!(self.window);
            v["running"] = json!(self.web() && running.contains(&self.profile));
        }
        v
    }
}
pub(super) fn safe_label(raw: &str) -> Result<String> {
    let s = raw.trim();
    if s.len() > 100
        || s.contains(['@', '/', '\\', '?', '='])
        || s.chars().any(char::is_control)
        || ["sk-", "aiza", "bearer ", "api_key"]
            .iter()
            .any(|t| s.to_ascii_lowercase().contains(t))
    {
        return Err(INVALID);
    }
    Ok(s.to_owned())
}
pub(super) fn base(provider: &str, custom: &str) -> Result<String> {
    let url = match provider {
        "openai" => "https://api.openai.com",
        // A local Messages-compatible relay must be explicitly addressed by
        // literal loopback IP. Never redirect the built-in provider to another host.
        "anthropic" if custom.starts_with("http://127.0.0.1:") => custom,
        "anthropic" => "https://api.anthropic.com",
        "gemini" => "https://generativelanguage.googleapis.com",
        "openrouter" => "https://openrouter.ai",
        "deepseek" => "https://api.deepseek.com",
        "siliconflow" => "https://api.siliconflow.cn",
        "new_api" | "one_api" | "openai_compatible" => custom.trim(),
        _ => return Err(INVALID),
    };
    let u = crate::network::address::web_url(url).map_err(|_| INVALID)?;
    if (u.scheme() != "https" && u.host_str() != Some("127.0.0.1"))
        || u.query().is_some()
        || u.fragment().is_some()
        || u.port() == Some(17890)
    {
        return Err("请选择 HTTPS 上游或本机回环模拟服务");
    }
    Ok(u.as_str()
        .trim_end_matches('/')
        .trim_end_matches("/v1")
        .into())
}
pub(super) fn account(state: &AppState, p: &Value) -> Result<AiAccountEntry> {
    account_for(&state.library.read().or_recover(), p)
}
pub(super) fn account_for(lib: &crate::core::model::Library, p: &Value) -> Result<AiAccountEntry> {
    let text = |k: &str| p[k].as_str().unwrap_or_default();
    let name = safe_label(text("name"))?;
    let group = safe_label(text("group"))?;
    let key = text("apiKey").trim();
    let provider = text("provider");
    let web = text("mode") == "browser_profile";
    let (endpoint, profile, uuid) = if web {
        let id = u32::try_from(p["profileId"].as_u64().ok_or(INVALID)?).map_err(|_| INVALID)?;
        let window = lib.get(id).map_err(|_| INVALID)?;
        if window.archived
            || window.trashed != 0
            || !matches!(provider, "openai" | "anthropic" | "gemini" | "deepseek")
        {
            return Err(INVALID);
        }
        let url = crate::network::address::web_url(text("url")).map_err(|_| INVALID)?;
        if url.scheme() != "https" || url.query().is_some() || url.fragment().is_some() {
            return Err(INVALID);
        }
        (url.to_string(), id, window.sync_uuid.clone())
    } else {
        if text("mode") != "api_key"
            || !(8..=4096).contains(&key.len())
            || !key.bytes().all(|b| b.is_ascii_graphic())
            || name.contains(key)
            || group.contains(key)
        {
            return Err(INVALID);
        }
        (base(provider, text("baseUrl"))?, 0, String::new())
    };
    if name.is_empty() {
        return Err(INVALID);
    }
    let filter = clean_filter(text("modelFilter"))?;
    if !key.is_empty() && filter.contains(key) {
        return Err(INVALID);
    }
    Ok(AiAccountEntry {
        avg_latency_ms: 0,
        consecutive_errors: 0,
        model_filter: filter,
        usage: Usage::default(),
        retry_until: 0,
        generation: 0,
        recovery: false,
        id: uuid::Uuid::new_v4().to_string(),
        name,
        group,
        provider: provider.into(),
        mode: text("mode").into(),
        key: if web { String::new() } else { key.into() },
        base: endpoint,
        profile,
        uuid,
        priority: p["priority"].as_u64().unwrap_or(1).clamp(1, 999) as u32,
        threshold: p["lowThresholdPercent"]
            .as_f64()
            .unwrap_or(15.)
            .clamp(0., 100.),
        window: p["windowSec"].as_u64().unwrap_or(18000).clamp(60, 604800),
        enabled: true,
        status: "ready".into(),
        balance: String::new(),
        remaining: None,
        cooldown: 0,
        checked: 0,
        reset: 0,
        error: String::new(),
    })
}
pub(super) fn clean_filter(value: &str) -> Result<String> {
    if value.len() > 256 {
        return Err(INVALID);
    }
    let mut parts = vec![];
    for part in value.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if part.len() > 80
            || !part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_./:".contains(&b))
            || part.to_ascii_lowercase().starts_with("sk-")
        {
            return Err(INVALID);
        }
        if !parts.contains(&part) {
            parts.push(part)
        }
    }
    Ok(parts.join(","))
}
pub(super) fn clear_cooldown(a: &mut AiAccountEntry) -> Result<()> {
    a.generation = a.generation.saturating_add(1);
    if !matches!(a.status.as_str(), "cooldown" | "error") {
        return Err("该账号没有可解除的冷却");
    }
    a.status = "ready".into();
    a.error.clear();
    a.cooldown = 0;
    a.reset = 0;
    a.remaining = None;
    a.balance.clear();
    Ok(())
}
