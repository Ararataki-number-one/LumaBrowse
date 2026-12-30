//! FZU CAS SSO authentication: password login, off-campus interactive SMS 2FA, and browser Cookie exchange.
//!
//! Protocol logic adapted with MIT attribution from `Mahiroa/fzu-auto-checkin`.

use super::crypto::{encrypt_ecb_block, generate_csrf_headers};
use super::model::{DEFAULT_SERVICE_URL, DEFAULT_SSO_URL, mask_phone};
use super::protocol::{html_summary, truncate_str};
use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::{Client, Method, Response, Url, header};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

const UA_SSO: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
    (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";
const SSO_MAX_REDIRECTS: usize = 6;
const MIN_TOKEN_LEN: usize = 20;
const SMS_BUSINESS_NO: &str = "0008";
const DEFAULT_SEND_INTERVAL_SECS: u64 = 120;
const DEFAULT_CODE_EXPIRE_SECS: u64 = 300;
const MAX_COOKIE_HEADER_LEN: usize = 4096;
const MAX_COOKIE_VALUE_LEN: usize = 2048;

const SESSION_COOKIE_NAMES: [&str; 5] = [
    "SESSION",
    "JSESSIONID",
    "CASTGC",
    "TGC",
    "iPlanetDirectoryPro",
];

const KNOWN_LOGIN_ERRORS: [&str; 9] = [
    "用户名或密码错误",
    "账号或密码错误",
    "密码错误",
    "用户不存在",
    "账号不存在",
    "账号已被锁定",
    "账号已锁定",
    "验证码错误",
    "账号未激活",
];

#[derive(Clone, Debug)]
pub struct SecondAuthInfo {
    pub tip: String,
    pub phone_raw: String,
    pub phone_masked: String,
    pub user_id: String,
}

#[derive(Clone, Debug)]
pub enum AuthOutcome {
    Token(String),
    SecondAuthRequired(PendingSecondAuth),
}

#[derive(Clone, Debug)]
pub struct SmsSendInfo {
    pub interval_secs: u64,
    pub expire_secs: u64,
}

/// Minimal in-memory cookie jar keyed by cookie name across CAS redirects.
#[derive(Clone, Debug, Default)]
pub struct SimpleCookieJar {
    cookies: BTreeMap<String, String>,
}

impl SimpleCookieJar {
    pub fn ingest_response(&mut self, resp: &Response) {
        for val in resp.headers().get_all(header::SET_COOKIE) {
            if let Ok(s) = val.to_str()
                && let Some(first) = s.split(';').next()
                && let Some((k, v)) = first.split_once('=')
            {
                let name = k.trim();
                let value = v.trim();
                if !name.is_empty() {
                    if value.is_empty() {
                        self.cookies.remove(name);
                    } else {
                        self.cookies.insert(name.to_owned(), value.to_owned());
                    }
                }
            }
        }
    }

    pub fn header_value(&self) -> Option<String> {
        if self.cookies.is_empty() {
            return None;
        }
        Some(
            self.cookies
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join("; "),
        )
    }
}

#[derive(Clone, Debug)]
pub struct PendingSecondAuth {
    pub login_url: String,
    pub service: String,
    pub jar: SimpleCookieJar,
    pub flow_key: String,
    pub phone: String,
    pub user_id: String,
    pub tip: String,
    pub created_at: Instant,
    pub last_send_at: Option<Instant>,
    pub interval_secs: u64,
    pub expire_secs: u64,
}

impl PendingSecondAuth {
    pub fn phone_masked(&self) -> String {
        mask_phone(&self.phone)
    }

    pub fn resend_after_secs(&self) -> u64 {
        let Some(last) = self.last_send_at else {
            return 0;
        };
        let elapsed = last.elapsed().as_secs();
        self.interval_secs.saturating_sub(elapsed)
    }

    pub async fn send_code(&mut self) -> Result<SmsSendInfo, String> {
        if self.phone.trim().is_empty() {
            return Err("该账号未绑定手机号，无法使用短信二次验证".into());
        }
        let client = build_no_redirect_client()?;
        let endpoint = format!(
            "{}/api/protected/sms/publicNoToken/sendSmsCode",
            sibling_origin(&self.login_url)?
        );
        let (csrf_key, csrf_val) = generate_csrf_headers()?;
        let mut req = client
            .post(&endpoint)
            .header("User-Agent", UA_SSO)
            .header("Referer", &self.login_url)
            .header("Csrf-Key", csrf_key)
            .header("Csrf-Value", csrf_val)
            .json(&json!({ "phone": self.phone, "businessNo": SMS_BUSINESS_NO }));
        if let Some(cookie) = self.jar.header_value() {
            req = req.header(header::COOKIE, cookie);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("发验证码请求失败: {e}"))?;
        self.jar.ingest_response(&resp);
        let status = resp.status();
        let raw = resp
            .text()
            .await
            .map_err(|e| format!("发验证码读取响应失败: {e}"))?;
        if status.as_u16() == 401 || raw.contains(r#""message":"Unauthorized""#) {
            return Err(format!("发验证码接口鉴权被拒（HTTP {}）", status.as_u16()));
        }
        let env: Value = serde_json::from_str(&raw)
            .map_err(|_| format!("发验证码响应非 JSON: {}", truncate_str(&raw, 180)))?;
        let code = json_code_i64(&env);
        let err_code = envelope_error_code(&env);
        let ok_res = env
            .pointer("/data/result")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if code == Some(200) && ok_res {
            let interval = env
                .pointer("/data/sendInterval")
                .and_then(Value::as_u64)
                .filter(|&v| v > 0)
                .unwrap_or(DEFAULT_SEND_INTERVAL_SECS);
            let expire = env
                .pointer("/data/expireTime")
                .and_then(Value::as_u64)
                .filter(|&v| v > 0)
                .unwrap_or(DEFAULT_CODE_EXPIRE_SECS);
            self.interval_secs = interval;
            self.expire_secs = expire;
            self.last_send_at = Some(Instant::now());
            return Ok(SmsSendInfo {
                interval_secs: interval,
                expire_secs: expire,
            });
        }
        match err_code {
            8000068 => {
                if let Some(rem) = remaining_seconds(&env) {
                    return Err(format!("验证码发送太频繁：请等待 {rem} 秒后再重发"));
                }
                Err("验证码发送太频繁，请稍后再试".into())
            }
            1320010 => Err("该账号没有绑定手机号，无法使用短信验证".into()),
            1320012 => Err("学校短信发送服务暂时异常（1320012），请稍后再试".into()),
            13001016 | 60008 | 10000001 => Err(format!(
                "学校短信通道限流（错误码 {err_code}）：今日发送次数达上限或过于频繁，请稍后再试或粘贴晚点名 token"
            )),
            _ => {
                let msg = env
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                Err(format!(
                    "发验证码失败（code={}）：{}",
                    code.map(|c| c.to_string()).unwrap_or_default(),
                    if msg.is_empty() {
                        truncate_str(&raw, 160)
                    } else {
                        msg.to_owned()
                    }
                ))
            }
        }
    }

    pub async fn verify_code(&mut self, code: &str) -> Result<String, String> {
        let code = code.trim();
        if code.is_empty() {
            return Err("验证码不能为空".into());
        }
        let client = build_no_redirect_client()?;
        let endpoint = format!(
            "{}/api/protected/sms/checkTokenResult",
            sibling_origin(&self.login_url)?
        );
        let (csrf_key, csrf_val) = generate_csrf_headers()?;
        let mut req = client
            .post(&endpoint)
            .header("User-Agent", UA_SSO)
            .header("Referer", &self.login_url)
            .header("Csrf-Key", csrf_key)
            .header("Csrf-Value", csrf_val)
            .json(&json!({ "phone": self.phone, "token": code, "delete": false }));
        if let Some(cookie) = self.jar.header_value() {
            req = req.header(header::COOKIE, cookie);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("校验验证码请求失败: {e}"))?;
        self.jar.ingest_response(&resp);
        let raw = resp
            .text()
            .await
            .map_err(|e| format!("校验验证码读取响应失败: {e}"))?;
        let env: Value = serde_json::from_str(&raw)
            .map_err(|_| format!("校验验证码响应非 JSON: {}", truncate_str(&raw, 160)))?;
        match envelope_error_code(&env) {
            1320009 => return Err("短信验证码不正确或已过期".into()),
            1320010 => return Err("该账号未绑定手机号".into()),
            _ => {}
        }
        if json_code_i64(&env) != Some(200) {
            return Err(format!("校验验证码失败: {}", truncate_str(&raw, 160)));
        }

        // Strategy 1: GET /login with already-authenticated jar (also refreshes flowkey if still on second-auth page).
        let target = login_target(&self.login_url, &self.service);
        if let Ok((token, body)) =
            follow_for_token(&client, &mut self.jar, Method::GET, &target, None, None).await
        {
            if let Some(tok) = token {
                return Ok(tok);
            }
            if let Some(sa) = second_auth_from(&body) {
                self.adopt_second_auth(&body, &sa);
            }
        }

        // Strategy 2: submit smsLogin form with phone, then fallback to user_id.
        let mut candidates = Vec::new();
        for u in [self.phone.trim(), self.user_id.trim()] {
            if !u.is_empty() && !candidates.iter().any(|x| x == u) {
                candidates.push(u.to_owned());
            }
        }
        let mut diags = Vec::new();
        for uname in candidates {
            if self.flow_key.is_empty() {
                break;
            }
            let form = format!(
                "type=smsLogin&_eventId=submit&geolocation=&execution={}&username={}&password={}",
                form_encode(&self.flow_key),
                form_encode(&uname),
                form_encode(code),
            );
            let origin = sibling_origin(&self.login_url).unwrap_or_default();
            match follow_for_token(
                &client,
                &mut self.jar,
                Method::POST,
                &target,
                Some(form),
                Some((origin, target.clone())),
            )
            .await
            {
                Ok((Some(tok), _)) => return Ok(tok),
                Ok((None, body)) => {
                    let still = second_auth_from(&body).is_some();
                    diags.push(format!(
                        "username={} 未换出票（仍在二次认证页={still}）",
                        mask_phone(&uname)
                    ));
                }
                Err(e) => diags.push(format!("username={} 异常: {e}", mask_phone(&uname))),
            }
        }
        Err(format!(
            "短信验证码校验通过，但换票未成功，请重新发起登录（{}）",
            diags.join("；")
        ))
    }

    fn adopt_second_auth(&mut self, page: &str, sa: &SecondAuthInfo) {
        if !sa.phone_raw.is_empty() {
            self.phone = sa.phone_raw.clone();
        }
        if !sa.user_id.is_empty() {
            self.user_id = sa.user_id.clone();
        }
        if !sa.tip.is_empty() {
            self.tip = sa.tip.clone();
        }
        if let Some(fk) = extract_element_text(page, "login-page-flowkey") {
            self.flow_key = fk;
        }
    }
}

pub async fn start_sso_login(username: &str, password: &str) -> Result<AuthOutcome, String> {
    start_sso_login_at(DEFAULT_SSO_URL, DEFAULT_SERVICE_URL, username, password).await
}

pub async fn start_sso_login_at(
    sso_base: &str,
    service: &str,
    username: &str,
    password: &str,
) -> Result<AuthOutcome, String> {
    let login_url = normalize_login_url(sso_base)?;
    let service = if service.trim().is_empty() {
        DEFAULT_SERVICE_URL
    } else {
        service.trim()
    };
    let username = username.trim();
    if username.is_empty() || password.is_empty() {
        return Err("SSO 登录需要填写学号和密码".into());
    }
    let client = build_no_redirect_client()?;
    let mut jar = SimpleCookieJar::default();
    let target = login_target(&login_url, service);

    let (tok_opt, page) =
        follow_for_token(&client, &mut jar, Method::GET, &target, None, None).await?;
    if let Some(tok) = tok_opt {
        return Ok(AuthOutcome::Token(tok));
    }
    if let Some(sa) = second_auth_from(&page) {
        let mut pending = PendingSecondAuth {
            login_url,
            service: service.to_owned(),
            jar,
            flow_key: String::new(),
            phone: sa.phone_raw.clone(),
            user_id: sa.user_id.clone(),
            tip: sa.tip.clone(),
            created_at: Instant::now(),
            last_send_at: None,
            interval_secs: DEFAULT_SEND_INTERVAL_SECS,
            expire_secs: DEFAULT_CODE_EXPIRE_SECS,
        };
        pending.adopt_second_auth(&page, &sa);
        return Ok(AuthOutcome::SecondAuthRequired(pending));
    }

    let croypto = extract_element_text(&page, "login-croypto")
        .ok_or_else(|| "登录页缺少 #login-croypto（页面结构可能变化或触发风控）".to_owned())?;
    let execution = extract_element_text(&page, "login-page-flowkey")
        .ok_or_else(|| "登录页缺少 #login-page-flowkey（页面结构可能变化或触发风控）".to_owned())?;
    let key_bytes = STANDARD
        .decode(croypto.trim())
        .map_err(|e| format!("登录页 croypto Base64 无效: {e}"))?;
    let enc_pwd = STANDARD.encode(encrypt_ecb_block(&key_bytes, password.as_bytes())?);

    let form = format!(
        "type=UsernamePassword&_eventId=submit&geolocation=&execution={}&croypto={}&username={}&password={}",
        form_encode(&execution),
        form_encode(&croypto),
        form_encode(username),
        form_encode(&enc_pwd),
    );
    let origin = sibling_origin(&login_url)?;
    let (tok_post, body) = follow_for_token(
        &client,
        &mut jar,
        Method::POST,
        &target,
        Some(form),
        Some((origin, target.clone())),
    )
    .await?;
    if let Some(tok) = tok_post {
        return Ok(AuthOutcome::Token(tok));
    }
    if let Some(sa) = second_auth_from(&body) {
        let mut pending = PendingSecondAuth {
            login_url,
            service: service.to_owned(),
            jar,
            flow_key: String::new(),
            phone: sa.phone_raw.clone(),
            user_id: sa.user_id.clone(),
            tip: sa.tip.clone(),
            created_at: Instant::now(),
            last_send_at: None,
            interval_secs: DEFAULT_SEND_INTERVAL_SECS,
            expire_secs: DEFAULT_CODE_EXPIRE_SECS,
        };
        pending.adopt_second_auth(&body, &sa);
        if pending.flow_key.is_empty() {
            return Err("二次认证页缺少 #login-page-flowkey，无法提交短信验证码".into());
        }
        return Ok(AuthOutcome::SecondAuthRequired(pending));
    }
    Err(format!("SSO 登录失败：{}", login_error_hint(&body)))
}

pub async fn cookie_login(raw_cookie: &str) -> Result<String, String> {
    cookie_login_at(DEFAULT_SSO_URL, DEFAULT_SERVICE_URL, raw_cookie).await
}

pub async fn cookie_login_at(
    sso_base: &str,
    service: &str,
    raw_cookie: &str,
) -> Result<String, String> {
    let login_url = normalize_login_url(sso_base)?;
    let service = if service.trim().is_empty() {
        DEFAULT_SERVICE_URL
    } else {
        service.trim()
    };
    let (cookie_header, _names) = parse_cookie_bundle(raw_cookie)?;
    let client = build_no_redirect_client()?;
    let mut jar = SimpleCookieJar::default();
    for part in cookie_header.split(';') {
        if let Some((k, v)) = part.trim().split_once('=') {
            jar.cookies.insert(k.trim().to_owned(), v.trim().to_owned());
        }
    }
    let target = login_target(&login_url, service);
    let (tok, page) = follow_for_token(&client, &mut jar, Method::GET, &target, None, None).await?;
    if let Some(t) = tok {
        return Ok(t);
    }
    if let Some(sa) = second_auth_from(&page) {
        return Err(format!(
            "统一身份认证要求短信二次验证（{}，手机 {}），请使用账号登录弹窗完成 6 位短信验证",
            sa.tip, sa.phone_masked
        ));
    }
    // Check clientredirect auto-redirect rule if present
    if let Some(client_name) = find_redirect_rule(&page) {
        let origin = sibling_origin(&login_url)?;
        let redirect_url = format!(
            "{origin}/clientredirect?client_name={}&service={}",
            form_encode(&client_name),
            form_encode(service),
        );
        if let Ok((Some(t), _)) =
            follow_for_token(&client, &mut jar, Method::GET, &redirect_url, None, None).await
        {
            return Ok(t);
        }
    }
    Err("浏览器 Cookie 已失效或未登录（SSO 返回了登录页），请重新粘贴有效 Cookie 或改用账密/短信登录".into())
}

/// Normalize 4 cookie input formats (header, cookies.json, Netscape cookies.txt, bare SESSION value).
pub fn parse_cookie_bundle(raw: &str) -> Result<(String, Vec<String>), String> {
    let mut text = raw.trim();
    if text.is_empty() {
        return Err("Cookie 不能为空：请粘贴 SESSION=...、cookies.json 或 SESSION 值".into());
    }
    if text.len() > 7 && text[..7].eq_ignore_ascii_case("cookie:") {
        text = text[7..].trim();
    }
    let mut pairs: Vec<(String, String, String)> = if text.starts_with('[') || text.starts_with('{')
    {
        parse_cookie_json(text)?
    } else if text.lines().any(|l| l.matches('\t').count() >= 6) {
        parse_cookie_netscape(text)
    } else {
        parse_cookie_header(text)
    };
    pairs.retain(|(k, v, _)| !k.is_empty() && !v.is_empty() && v.len() <= MAX_COOKIE_VALUE_LEN);
    pairs.sort_by_key(|(k, _, domain)| {
        let prio = SESSION_COOKIE_NAMES
            .iter()
            .position(|n| n.eq_ignore_ascii_case(k))
            .unwrap_or(99);
        let sso_bonus = if domain.to_ascii_lowercase().contains("sso.fzu.edu.cn") {
            0
        } else {
            1
        };
        (prio, sso_bonus)
    });
    let mut seen = BTreeMap::new();
    let mut ordered = Vec::new();
    for (k, v, _) in pairs {
        if !seen.contains_key(&k) {
            seen.insert(k.clone(), ());
            ordered.push((k, v));
        }
    }
    if ordered.is_empty() {
        return Err("未能从文本中解析出任何有效 Cookie".into());
    }
    let mut parts = Vec::new();
    let mut names = Vec::new();
    let mut total = 0usize;
    for (k, v) in ordered {
        let piece = format!("{k}={v}");
        if total + piece.len() + 2 > MAX_COOKIE_HEADER_LEN && !parts.is_empty() {
            break;
        }
        total += piece.len() + 2;
        parts.push(piece);
        names.push(k);
    }
    Ok((parts.join("; "), names))
}

fn parse_cookie_json(text: &str) -> Result<Vec<(String, String, String)>, String> {
    let val: Value =
        serde_json::from_str(text).map_err(|e| format!("cookies.json 格式非法: {e}"))?;
    let mut out = Vec::new();
    let push_arr = |arr: &[Value], out: &mut Vec<(String, String, String)>| {
        for it in arr {
            if let Some(obj) = it.as_object() {
                let n = obj.get("name").and_then(Value::as_str).unwrap_or("").trim();
                let v = obj
                    .get("value")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                let d = obj
                    .get("domain")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                if !n.is_empty() && !v.is_empty() {
                    out.push((n.to_owned(), v.to_owned(), d.to_owned()));
                }
            }
        }
    };
    if let Some(arr) = val.as_array() {
        push_arr(arr, &mut out);
    } else if let Some(obj) = val.as_object() {
        if let Some(arr) = obj.get("cookies").and_then(Value::as_array) {
            push_arr(arr, &mut out);
        } else {
            for (k, v) in obj {
                if let Some(s) = v.as_str() {
                    out.push((k.trim().to_owned(), s.trim().to_owned(), String::new()));
                }
            }
        }
    }
    Ok(out)
}

fn parse_cookie_netscape(text: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for raw_line in text.lines() {
        let line = raw_line.trim_end_matches('\r');
        let line = line.strip_prefix("#HttpOnly_").unwrap_or(line);
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() >= 7 {
            out.push((
                fields[5].trim().to_owned(),
                fields[6].trim().to_owned(),
                fields[0].trim().to_owned(),
            ));
        }
    }
    out
}

fn parse_cookie_header(text: &str) -> Vec<(String, String, String)> {
    let normalized = text.replace(['\r', '\n'], ";");
    let mut out = Vec::new();
    for item in normalized.split(';') {
        let item = item.trim();
        if item.is_empty() {
            continue;
        }
        if let Some((k, v)) = item.split_once('=') {
            let k = k.trim();
            let mut v = v.trim();
            if v.len() >= 2 && v.starts_with('"') && v.ends_with('"') {
                v = &v[1..v.len() - 1];
            }
            if !k.is_empty() && !v.is_empty() {
                out.push((k.to_owned(), v.to_owned(), String::new()));
            }
        } else if out.is_empty() && !item.contains(' ') && item.len() >= 12 {
            out.push(("SESSION".into(), item.to_owned(), String::new()));
        }
    }
    out
}

async fn follow_for_token(
    client: &Client,
    jar: &mut SimpleCookieJar,
    first_method: Method,
    first_url: &str,
    first_form: Option<String>,
    origin_referer: Option<(String, String)>,
) -> Result<(Option<String>, String), String> {
    let mut current_url = first_url.to_owned();
    let mut method = first_method;
    let mut body_opt = first_form;
    let mut orig_ref = origin_referer;

    for _hop in 0..=SSO_MAX_REDIRECTS {
        if let Some(tok) = token_from_url(&current_url) {
            return Ok((Some(tok), String::new()));
        }
        let mut req = client
            .request(method.clone(), &current_url)
            .header("User-Agent", UA_SSO);
        if let Some(cookie) = jar.header_value() {
            req = req.header(header::COOKIE, cookie);
        }
        if let Some((origin, referer)) = orig_ref.take() {
            req = req.header("Origin", origin).header("Referer", referer);
        }
        if let Some(form) = body_opt.take() {
            req = req
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(form);
        }
        let resp = req.send().await.map_err(|e| format!("SSO 请求失败: {e}"))?;
        jar.ingest_response(&resp);
        let status = resp.status();
        if status.is_redirection()
            && let Some(loc) = resp
                .headers()
                .get(header::LOCATION)
                .and_then(|v| v.to_str().ok())
        {
            let next_url = resolve_redirect(&current_url, loc)?;
            if let Some(tok) = token_from_url(&next_url) {
                return Ok((Some(tok), String::new()));
            }
            current_url = next_url;
            method = Method::GET;
            continue;
        }
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| format!("SSO 响应读取失败: {e}"))?;
        let text = String::from_utf8_lossy(&bytes[..bytes.len().min(1024 * 1024)]).into_owned();
        if let Some(tok) = token_from_url(&current_url) {
            return Ok((Some(tok), text));
        }
        return Ok((None, text));
    }
    Err(format!(
        "SSO 重定向超过 {SSO_MAX_REDIRECTS} 跳且未获取到 token"
    ))
}

fn build_no_redirect_client() -> Result<Client, String> {
    Client::builder()
        .timeout(Duration::from_secs(25))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| format!("创建 SSO HTTP 客户端失败: {e}"))
}

fn normalize_login_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let s = if trimmed.is_empty() {
        DEFAULT_SSO_URL
    } else {
        trimmed
    };
    let parsed = Url::parse(s).map_err(|e| format!("SSO 地址非法: {e}"))?;
    Ok(parsed.to_string())
}

fn sibling_origin(raw_url: &str) -> Result<String, String> {
    let u = Url::parse(raw_url).map_err(|e| format!("解析 SSO Origin 失败: {e}"))?;
    let host = u
        .host_str()
        .ok_or_else(|| "SSO URL 缺少主机名".to_owned())?;
    Ok(match u.port() {
        Some(p) => format!("{}://{host}:{p}", u.scheme()),
        None => format!("{}://{host}", u.scheme()),
    })
}

fn resolve_redirect(base: &str, location: &str) -> Result<String, String> {
    if location.starts_with("http://") || location.starts_with("https://") {
        return Ok(location.to_owned());
    }
    let u = Url::parse(base).map_err(|e| format!("解析基址失败: {e}"))?;
    u.join(location)
        .map(|j| j.to_string())
        .map_err(|e| format!("拼接重定向地址失败: {e}"))
}

fn login_target(login_url: &str, service: &str) -> String {
    let sep = if login_url.contains('?') { '&' } else { '?' };
    format!("{login_url}{sep}service={}", form_encode(service))
}

fn form_encode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

pub fn token_from_url(raw: &str) -> Option<String> {
    for marker in ["?token=", "&token="] {
        if let Some(pos) = raw.find(marker) {
            let rest = &raw[pos + marker.len()..];
            let tok: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect();
            if tok.len() >= MIN_TOKEN_LEN {
                return Some(tok);
            }
        }
    }
    None
}

/// Extract text inside `<tag ... id="<id>" ...>TEXT</tag>`.
pub fn extract_element_text(html: &str, id: &str) -> Option<String> {
    let needle_dq = format!("id=\"{id}\"");
    let needle_sq = format!("id='{id}'");
    let idx = html.find(&needle_dq).or_else(|| html.find(&needle_sq))?;
    let after = &html[idx..];
    let gt = after.find('>')?;
    let inner = &after[gt + 1..];
    let lt = inner.find('<')?;
    let text = inner[..lt].trim();
    (!text.is_empty()).then(|| text.to_owned())
}

pub fn second_auth_from(page: &str) -> Option<SecondAuthInfo> {
    let tip = extract_element_text(page, "second-auth-tip").unwrap_or_default();
    let flag = extract_element_text(page, "sso-second")
        .unwrap_or_default()
        .to_ascii_lowercase();
    if flag != "true" && tip.is_empty() {
        return None;
    }
    let phone_raw = extract_element_text(page, "phone-number").unwrap_or_default();
    let user_id = extract_element_text(page, "second-auth-user-id").unwrap_or_default();
    Some(SecondAuthInfo {
        tip,
        phone_masked: mask_phone(&phone_raw),
        phone_raw,
        user_id,
    })
}

fn find_redirect_rule(page: &str) -> Option<String> {
    let mut cursor = page;
    while let Some(pos) = cursor.find("class=\"code\"") {
        let rest = &cursor[pos..];
        let gt = rest.find('>')?;
        let after_gt = &rest[gt + 1..];
        let end_code = after_gt.find("</div>")?;
        let code = after_gt[..end_code].trim();
        let tail = &after_gt[end_code..];
        if let Some(ir_pos) = tail.find("class=\"isRedirect\"")
            && ir_pos < 400
        {
            let ir_rest = &tail[ir_pos..];
            if let Some(igt) = ir_rest.find('>') {
                let iafter = &ir_rest[igt + 1..];
                if let Some(iend) = iafter.find("</div>")
                    && iafter[..iend].trim().eq_ignore_ascii_case("true")
                    && !code.is_empty()
                {
                    return Some(code.to_owned());
                }
            }
        }
        cursor = &after_gt[end_code..];
    }
    None
}

fn login_error_hint(body: &str) -> String {
    if let Some(msg) = extract_element_text(body, "login-error-msg") {
        return msg;
    }
    if extract_element_text(body, "captchaId").is_some()
        || extract_element_text(body, "netEaseCaptchaId").is_some()
    {
        return "学校要求图形验证码（连续失败触发风控），请稍后再试或粘贴浏览器 Cookie / 晚点名 token".into();
    }
    for phrase in KNOWN_LOGIN_ERRORS {
        if body.contains(phrase) {
            return phrase.to_owned();
        }
    }
    if let Some(code) = extract_element_text(body, "login-error-code") {
        return format!("统一身份认证返回错误码 {code}");
    }
    format!("未获取到 token（{}）", html_summary(body))
}

fn json_code_i64(env: &Value) -> Option<i64> {
    env.get("code").and_then(|v| {
        v.as_i64()
            .or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
    })
}

fn envelope_error_code(env: &Value) -> i64 {
    if let Some(n) = env.pointer("/data/errorCode").and_then(Value::as_i64)
        && n != 0
    {
        return n;
    }
    env.get("message")
        .and_then(Value::as_str)
        .and_then(|s| s.trim().parse::<i64>().ok())
        .unwrap_or(0)
}

fn remaining_seconds(env: &Value) -> Option<i64> {
    let raw = env.pointer("/data/errorMessage").and_then(Value::as_str)?;
    let inner: Value = serde_json::from_str(raw).ok()?;
    inner
        .get("remaining")
        .and_then(Value::as_i64)
        .filter(|&v| v > 0)
}
