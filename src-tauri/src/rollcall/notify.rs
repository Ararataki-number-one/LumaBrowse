//! External push notification channels (ServerChan, PushPlus, Bark, WeCom).

use super::model::RollCallNotifyConfig;
use reqwest::Client;
use serde_json::{Value, json};
use std::time::Duration;

const SERVERCHAN_BASE: &str = "https://sctapi.ftqq.com";
const PUSHPLUS_URL: &str = "https://www.pushplus.plus/send";

pub async fn send_notification(
    notify: &RollCallNotifyConfig,
    title: &str,
    content: &str,
) -> Result<(), String> {
    send_notification_with_endpoints(notify, title, content, SERVERCHAN_BASE, PUSHPLUS_URL).await
}

pub async fn send_notification_with_endpoints(
    notify: &RollCallNotifyConfig,
    title: &str,
    content: &str,
    serverchan_base: &str,
    pushplus_url: &str,
) -> Result<(), String> {
    let channel = notify.notify_type.trim().to_ascii_lowercase();
    if channel.is_empty() || channel == "none" {
        return Ok(());
    }
    let client = Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| format!("初始化推送客户端失败: {e}"))?;

    match channel.as_str() {
        "serverchan" => {
            let key = notify.serverchan_key.trim();
            if key.is_empty() {
                return Err("Server酱 SendKey 未配置".into());
            }
            let url = format!("{}/{}.send", serverchan_base.trim_end_matches('/'), key);
            let resp = client
                .post(&url)
                .form(&[("title", title), ("desp", content)])
                .send()
                .await
                .map_err(|e| format!("Server酱请求失败: {e}"))?;
            let status = resp.status();
            let body = resp
                .text()
                .await
                .map_err(|e| format!("Server酱读取响应失败: {e}"))?;
            if !status.is_success() || !json_code_eq(&body, "code", 0) {
                return Err(format!(
                    "Server酱推送失败（HTTP {}）: {}",
                    status.as_u16(),
                    snippet(&body)
                ));
            }
            Ok(())
        }
        "pushplus" => {
            let token = notify.pushplus_token.trim();
            if token.is_empty() {
                return Err("PushPlus Token 未配置".into());
            }
            let resp = client
                .post(pushplus_url)
                .json(&json!({ "token": token, "title": title, "content": content }))
                .send()
                .await
                .map_err(|e| format!("PushPlus 请求失败: {e}"))?;
            let status = resp.status();
            let body = resp
                .text()
                .await
                .map_err(|e| format!("PushPlus 读取响应失败: {e}"))?;
            if !status.is_success() || !json_code_eq(&body, "code", 200) {
                return Err(format!(
                    "PushPlus 推送失败（HTTP {}）: {}",
                    status.as_u16(),
                    snippet(&body)
                ));
            }
            Ok(())
        }
        "bark" => {
            let endpoint = notify.bark_url.trim();
            if endpoint.is_empty() {
                return Err("Bark 推送地址未配置".into());
            }
            let resp = client
                .post(endpoint)
                .json(&json!({ "title": title, "body": content }))
                .send()
                .await
                .map_err(|e| format!("Bark 请求失败: {e}"))?;
            let status = resp.status();
            let body = resp
                .text()
                .await
                .map_err(|e| format!("Bark 读取响应失败: {e}"))?;
            if !status.is_success() {
                return Err(format!(
                    "Bark 推送失败（HTTP {}）: {}",
                    status.as_u16(),
                    snippet(&body)
                ));
            }
            Ok(())
        }
        "wecom" => {
            let webhook = notify.wecom_webhook.trim();
            if webhook.is_empty() {
                return Err("企业微信 Webhook 未配置".into());
            }
            let text = format!("{title}\n{content}");
            let resp = client
                .post(webhook)
                .json(&json!({ "msgtype": "text", "text": { "content": text } }))
                .send()
                .await
                .map_err(|e| format!("企业微信请求失败: {e}"))?;
            let status = resp.status();
            let body = resp
                .text()
                .await
                .map_err(|e| format!("企业微信读取响应失败: {e}"))?;
            if !status.is_success() || !json_code_eq(&body, "errcode", 0) {
                return Err(format!(
                    "企业微信推送失败（HTTP {}）: {}",
                    status.as_u16(),
                    snippet(&body)
                ));
            }
            Ok(())
        }
        other => Err(format!(
            "未知推送渠道 {other}（可选 none|serverchan|pushplus|bark|wecom）"
        )),
    }
}

fn json_code_eq(body: &str, key: &str, want: i64) -> bool {
    let Ok(val) = serde_json::from_str::<Value>(body) else {
        return false;
    };
    val.get(key)
        .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
        == Some(want)
}

fn snippet(s: &str) -> String {
    let trimmed = s.trim();
    if trimmed.len() <= 200 {
        return trimmed.to_owned();
    }
    let mut end = 200;
    while end > 0 && !trimmed.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &trimmed[..end])
}
