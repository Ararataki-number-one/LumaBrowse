use super::headers::failure;
use super::headers::rate;
use super::http::bounded;
use super::http::request;
use super::types::AiAccountEntry;
use super::types::NETWORK;
use super::types::Result;
use crate::core::model::now_ms;
use serde_json::Value;

pub(super) fn number(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|x| x.is_finite())
}
pub(super) fn credit(a: &mut AiAccountEntry, amount: f64, total: Option<f64>, unit: &str) {
    a.balance = format!("{unit} {amount:.2}");
    a.remaining = total
        .filter(|n| *n > 0.)
        .map(|n| (100. * amount / n).clamp(0., 100.));
    if let Some(t) = total {
        a.balance.push_str(&format!(" / {t:.2}"))
    }
    a.status = if amount <= 0. {
        "exhausted"
    } else if a.remaining.is_some_and(|v| v <= a.threshold) {
        "low"
    } else {
        "ready"
    }
    .into();
}
pub(super) async fn probe(http: &reqwest::Client, a: &mut AiAccountEntry) -> Result<()> {
    let provider = a.provider.clone();
    let path = match provider.as_str() {
        "openrouter" => "/api/v1/key",
        "deepseek" => "/user/balance",
        "gemini" => "/v1beta/models",
        "new_api" | "one_api" => "/v1/dashboard/billing/subscription",
        _ => "/v1/models",
    };
    let get = |path: &str| request(http, a, reqwest::Method::GET, path);
    let mut r = get(path)?.send().await.map_err(|_| NETWORK)?;
    if provider == "openrouter" && matches!(r.status().as_u16(), 404 | 405) {
        r = get("/api/v1/auth/key")?.send().await.map_err(|_| NETWORK)?;
    }
    let status = r.status();
    let headers = r.headers().clone();
    let data: Value =
        serde_json::from_slice(&bounded(r, 2 * 1024 * 1024).await?).unwrap_or_default();
    if !status.is_success() || data.get("error").is_some_and(|x| !x.is_null()) {
        if failure(a, status.as_u16(), &headers, &data).is_some() {
            return Ok(());
        }
        return Err("服务拒绝请求");
    }
    if !data.is_object() {
        return Err("额度响应格式无效");
    }
    a.status = "ready".into();
    a.error.clear();
    a.reset = 0;
    a.cooldown = 0;
    a.remaining = None;
    a.balance = "可用 · 未提供额度".into();
    rate(a, &headers);
    let missing = "未返回额度";
    match provider.as_str() {
        "openrouter" => {
            let d = &data["data"];
            if let Some(n) = number(&d["limit_remaining"]) {
                credit(a, n, number(&d["limit"]), "密钥额度 $")
            } else if let Some(used) = number(&d["usage"]) {
                a.balance = format!("已用 ${used:.2} · 无额度上限")
            }
        }
        "deepseek" => {
            let balances = data["balance_infos"].as_array().ok_or(missing)?;
            let mut amounts = vec![];
            for item in balances {
                if let Some(n) = number(&item["total_balance"]) {
                    amounts.push(format!(
                        "{} {n:.2}",
                        match item["currency"].as_str() {
                            Some("USD") => "USD",
                            Some("CNY") => "CNY",
                            _ => "余额",
                        }
                    ))
                }
            }
            if amounts.is_empty() {
                return Err(missing);
            }
            if data["is_available"] == false
                || balances
                    .iter()
                    .all(|b| number(&b["total_balance"]).is_some_and(|x| x <= 0.))
            {
                a.status = "exhausted".into()
            }
            a.balance = amounts.join(" · ");
        }
        "new_api" | "one_api" => {
            let total = number(&data["hard_limit_usd"]).ok_or(missing)?;
            let start = chrono::DateTime::from_timestamp_millis(now_ms()).ok_or(NETWORK)?;
            let path = format!(
                "/v1/dashboard/billing/usage?start_date={}&end_date={}",
                start.format("%Y-%m-01"),
                (start + chrono::Duration::days(1)).format("%Y-%m-%d")
            );
            let usage = request(http, a, reqwest::Method::GET, &path)?
                .send()
                .await
                .map_err(|_| NETWORK)?;
            if !usage.status().is_success() {
                let h = usage.headers().clone();
                if failure(a, usage.status().as_u16(), &h, &Value::Null).is_some() {
                    return Ok(());
                }
                return Err(NETWORK);
            }
            let u: Value =
                serde_json::from_slice(&bounded(usage, 65536).await?).map_err(|_| missing)?;
            credit(
                a,
                total - number(&u["total_usage"]).ok_or(missing)? / 100.,
                Some(total),
                "$",
            )
        }
        _ => {}
    }
    Ok(())
}
