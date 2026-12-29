use super::cooldown::OVERLOADED;
use super::types::AiAccountEntry;
use crate::core::model::now_ms;
use serde_json::Value;
use std::time::SystemTime;

pub(super) fn header<'a>(h: &'a reqwest::header::HeaderMap, k: &str) -> Option<&'a str> {
    h.get(k)?.to_str().ok()
}
pub(super) fn until(s: &str) -> Option<i64> {
    let now = now_ms();
    if let Ok(date) = chrono::DateTime::parse_from_rfc3339(s) {
        return Some(date.timestamp_millis());
    }
    if let Ok(date) = httpdate::parse_http_date(s) {
        return Some(now + date.duration_since(SystemTime::now()).ok()?.as_millis() as i64);
    }
    let mut rest = s;
    let mut total = 0.;
    while !rest.is_empty() {
        let end = rest
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(rest.len());
        let amount = rest[..end].parse::<f64>().ok()?;
        rest = &rest[end..];
        let unit = if rest.starts_with("ms") {
            rest = &rest[2..];
            1.
        } else if rest.is_empty() {
            1000.
        } else {
            let factor = match rest.as_bytes()[0] {
                b's' => 1000.,
                b'm' => 60000.,
                b'h' => 3600000.,
                b'd' => 86400000.,
                _ => return None,
            };
            rest = &rest[1..];
            factor
        };
        total += amount * unit;
    }
    if total > 0. && total.is_finite() {
        now.checked_add(total.ceil() as i64)
    } else {
        None
    }
}
pub(super) fn rate(a: &mut AiAccountEntry, h: &reqwest::header::HeaderMap) {
    let mut lowest: Option<f64> = None;
    let mut labels = Vec::new();
    for dim in ["requests", "tokens"] {
        let (r, l, t) = if a.provider == "anthropic" {
            (
                format!("anthropic-ratelimit-{dim}-remaining"),
                format!("anthropic-ratelimit-{dim}-limit"),
                format!("anthropic-ratelimit-{dim}-reset"),
            )
        } else {
            (
                format!("x-ratelimit-remaining-{dim}"),
                format!("x-ratelimit-limit-{dim}"),
                format!("x-ratelimit-reset-{dim}"),
            )
        };
        if let Some(n) = header(h, &r).and_then(|v| v.parse::<u64>().ok()) {
            labels.push(format!(
                "{} {n}",
                if dim == "requests" { "请求" } else { "Token" }
            ));
            if let Some(limit) = header(h, &l)
                .and_then(|v| v.parse::<u64>().ok())
                .filter(|&x| x > 0)
            {
                let value = n as f64 * 100. / limit as f64;
                lowest = Some(lowest.unwrap_or(100.).min(value))
            }
            if let Some(t) = header(h, &t).and_then(until) {
                a.reset = a.reset.max(t)
            }
            if n == 0 {
                a.cool(if a.reset > now_ms() {
                    a.reset
                } else {
                    now_ms() + 300000
                });
                a.retry_until = a.retry_until.max(a.cooldown);
            }
        }
    }
    if !labels.is_empty() {
        a.balance = labels.join(" · ");
        a.remaining = lowest;
        if a.status != "cooldown" {
            a.status = if lowest.is_some_and(|n| n <= a.threshold) {
                "low"
            } else {
                "ready"
            }
            .into()
        }
    }
}
pub(super) fn shared_scope(h: &reqwest::header::HeaderMap, body: &Value) -> bool {
    [
        header(h, "x-ratelimit-scope"),
        body["error"]["scope"].as_str(),
        body["scope"].as_str(),
    ]
    .into_iter()
    .flatten()
    .any(|s| {
        matches!(
            s.trim().to_ascii_lowercase().as_str(),
            "global" | "shared" | "organization" | "org" | "project" | "workspace"
        )
    })
}

fn restricted(body: &Value) -> bool {
    let error = &body["error"];
    [
        &error["code"],
        &error["type"],
        &error["message"],
        error,
        &body["code"],
        &body["message"],
        body,
    ]
    .into_iter()
    .filter_map(Value::as_str)
    .any(|s| {
        let text = s.to_ascii_lowercase().replace(['_', '-'], " ");
        [
            "revoked",
            "suspend",
            "permission",
            "forbidden",
            "access denied",
            "invalid api key",
            "deactivated",
            "disabled",
            "not authorized",
            "unauthorized",
            "insufficient scope",
            "权限不足",
            "无权限",
            "已撤销",
            "已停用",
        ]
        .iter()
        .any(|pattern| text.contains(pattern))
    })
}

pub(super) fn failure(
    a: &mut AiAccountEntry,
    status: u16,
    h: &reqwest::header::HeaderMap,
    body: &Value,
) -> Option<&'static str> {
    let code = body["error"]["code"]
        .as_str()
        .or_else(|| body["error"]["type"].as_str())
        .unwrap_or("");
    let reason = if status == 402 || code == "insufficient_quota" {
        a.status = "exhausted".into();
        a.remaining = Some(0.);
        "额度耗尽"
    } else if status == 429 || code == "rate_limit_exceeded" {
        let mut until_ms = header(h, "retry-after")
            .and_then(until)
            .filter(|&n| n > now_ms())
            .unwrap_or(now_ms() + 300000);
        for key in [
            "anthropic-ratelimit-requests-reset",
            "anthropic-ratelimit-tokens-reset",
            "x-ratelimit-reset-requests",
            "x-ratelimit-reset-tokens",
        ] {
            if let Some(t) = header(h, key).and_then(until) {
                until_ms = until_ms.max(t)
            }
        }
        a.cool(until_ms);
        a.retry_until = a.retry_until.max(until_ms);
        "HTTP 429 限流自动切换"
    } else if status == 401 {
        a.status = "error".into();
        "HTTP 401 鉴权失败"
    } else if status == 403 && !shared_scope(h, body) && restricted(body) {
        a.status = "error".into();
        "HTTP 403 权限/凭据受限"
    } else if matches!(status, 500 | 502 | 503 | 504 | 529)
        || matches!(
            body["error"]["type"].as_str(),
            Some("overloaded_error" | "server_error")
        )
    {
        a.transient(OVERLOADED, header(h, "retry-after").and_then(until));
        return Some(OVERLOADED);
    } else {
        return None;
    };
    a.error = reason.into();
    a.checked = now_ms();
    Some(reason)
}
