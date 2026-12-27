//! User-configured account health and local, authenticated API failover.
//! Pool secrets never serialize to a view. Only the encrypted document is persisted.
use super::SyncEventEmitter;
use crate::core::RecoverLock;
use crate::core::{model::now_ms, state::AppState, storage::atomic_write, vault};
use futures_util::{StreamExt, stream};
use http_body_util::{BodyExt, Full, Limited, StreamBody, combinators::UnsyncBoxBody};
use hyper::{
    Request, Response,
    body::{Bytes, Frame, Incoming},
    service::service_fn,
};
use hyper_util::rt::TokioIo;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    convert::Infallible,
    sync::{Arc, Mutex, Weak},
    time::{Duration, SystemTime},
};
use tokio::{net::TcpListener, time::timeout};
use zeroize::{Zeroize, Zeroizing};
type Result<T> = std::result::Result<T, &'static str>;
const STORE: &str = "quota_pool.dpapi";
const INVALID: &str = "账号配置无效";
const IO: &str = "无法安全存取账号池";
const NETWORK: &str = "服务暂时不可用";
#[derive(Default)]
pub struct Radar {
    probe_client: std::sync::OnceLock<reqwest::Client>,
    recovering: Mutex<std::collections::HashSet<String>>,
    pub(super) pool: Arc<Mutex<Pool>>,
    listener: Mutex<Option<tokio::task::JoinHandle<()>>>,
    manage: tokio::sync::Mutex<()>,
    probing: tokio::sync::Mutex<()>,
    emit: Mutex<Option<SyncEventEmitter>>,
}
#[derive(Serialize, Deserialize, Clone)]
pub(super) struct Pool {
    #[serde(skip)]
    pending: u32,
    #[serde(skip)]
    scheduled: bool,
    #[serde(skip)]
    exiting: bool,
    #[serde(default)]
    usage: Usage,
    accounts: Vec<AiAccountEntry>,
    active: String,
    strategy: String,
    token: String,
    port: u16,
    updated: i64,
    recent: Vec<Value>,
    #[serde(skip)]
    cursor: usize,
}
impl Default for Pool {
    fn default() -> Self {
        Self {
            usage: Usage::default(),
            pending: 0,
            scheduled: false,
            exiting: false,
            accounts: vec![],
            active: String::new(),
            strategy: "priority".into(),
            token: String::new(),
            port: 17892,
            updated: 0,
            recent: vec![],
            cursor: 0,
        }
    }
}
#[derive(Serialize, Deserialize, Clone)]
struct AiAccountEntry {
    #[serde(skip)]
    generation: u64,
    #[serde(default)]
    recovery: bool,
    #[serde(default, rename = "modelFilter")]
    model_filter: String,
    #[serde(default)]
    usage: Usage,
    #[serde(default)]
    retry_until: i64,
    id: String,
    name: String,
    provider: String,
    mode: String,
    key: String,
    base: String,
    group: String,
    profile: u32,
    uuid: String,
    priority: u32,
    threshold: f64,
    enabled: bool,
    window: u64,
    status: String,
    remaining: Option<f64>,
    balance: String,
    reset: i64,
    cooldown: i64,
    checked: i64,
    error: String,
}
impl AiAccountEntry {
    fn ready(&self) -> bool {
        self.enabled
            && self.retry_until <= now_ms()
            && matches!(self.status.as_str(), "ready" | "low")
    }
    fn supports(&self, model: Option<&str>) -> bool {
        self.model_filter.is_empty()
            || model.is_none_or(|m| {
                self.model_filter
                    .split(',')
                    .any(|prefix| m.starts_with(prefix))
            })
    }
    fn web(&self) -> bool {
        self.mode == "browser_profile"
    }
    fn revive(&mut self) -> bool {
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
    fn cool(&mut self, until: i64) {
        self.status = "cooldown".into();
        self.cooldown = self.cooldown.max(until);
        self.reset = self.cooldown;
        self.recovery = true;
        self.generation = self.generation.saturating_add(1);
    }
    fn masked(&self) -> String {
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
    fn view(&self, local: bool, state: &AppState) -> Value {
        let mut v = json!({"id":self.id,"name":self.name,"provider":self.provider,"mode":self.mode,"maskedKey":self.masked(),"profileId":self.profile,"syncUuid":self.uuid,"status":self.status,"remainingPercent":self.remaining,"balanceText":self.balance,"resetAtMs":self.reset,"cooldownUntilMs":self.cooldown,"priority":self.priority,"enabled":self.enabled,"lastCheckedMs":self.checked,"lastError":self.error});
        v["providerRetryUntilMs"] = json!(if self.retry_until > now_ms() {
            self.retry_until
        } else {
            0
        });
        v["modelFilter"] = json!(self.model_filter);
        v["todayRequests"] = json!(self.usage.requests);
        v["todayTokens"] = json!(self.usage.tokens);
        v["avgLatencyMs"] = json!(self.usage.average());
        if self.retry_until > now_ms() && self.status == "ready" {
            v["resetAtMs"] = json!(self.retry_until);
            v["lastError"] = json!("仍需等待服务商重置");
        }
        if local {
            v["group"] = json!(self.group);
            v["lowThresholdPercent"] = json!(self.threshold);
            v["windowSec"] = json!(self.window);
            v["running"] = json!(self.web() && state.running_ids().contains(&self.profile));
        }
        v
    }
}
fn safe_label(raw: &str) -> Result<String> {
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
fn base(provider: &str, custom: &str) -> Result<String> {
    let url = match provider {
        "openai" => "https://api.openai.com",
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
fn account(state: &AppState, p: &Value) -> Result<AiAccountEntry> {
    account_for(&state.library.read().or_recover(), p)
}
fn account_for(lib: &crate::core::model::Library, p: &Value) -> Result<AiAccountEntry> {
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
// Protect temporary JSON copies, including early returns during validation.
#[derive(Clone, Serialize)]
#[serde(transparent)]
pub(super) struct SensitiveJson(Value);
impl std::ops::Deref for SensitiveJson {
    type Target = Value;
    fn deref(&self) -> &Value {
        &self.0
    }
}
impl Drop for SensitiveJson {
    fn drop(&mut self) {
        fn wipe(v: &mut Value) {
            match v {
                Value::String(s) => s.zeroize(),
                Value::Array(items) => items.iter_mut().for_each(wipe),
                Value::Object(obj) => obj.values_mut().for_each(wipe),
                _ => {}
            }
        }
        wipe(&mut self.0)
    }
}
const METRIC_BATCH: u32 = 128;
const FLUSH_DELAY: Duration = Duration::from_secs(2);

impl Drop for AiAccountEntry {
    fn drop(&mut self) {
        self.key.zeroize();
    }
}
impl Drop for Pool {
    fn drop(&mut self) {
        self.token.zeroize();
    }
}

impl Pool {
    pub(super) fn encoded(&self) -> Result<Vec<u8>> {
        let data = Zeroizing::new(serde_json::to_string(self).map_err(|_| IO)?);
        let secret = vault::protect_string(&data).map_err(|_| IO)?;
        Ok(secret.into_bytes())
    }
    fn save(&mut self, root: &std::path::Path) -> Result<()> {
        atomic_write(&root.join(STORE), &self.encoded()?).map_err(|_| IO)?;
        self.pending = 0;
        Ok(())
    }
    fn flush(&mut self, root: &std::path::Path) -> Result<()> {
        if self.pending != 0 {
            self.save(root)?;
        }
        Ok(())
    }
}

impl Radar {
    pub(crate) fn begin_shutdown(&self) {
        self.pool.lock().or_recover().exiting = true;
    }
    pub(crate) fn flush(&self, root: &std::path::Path) -> Result<()> {
        self.pool.lock().or_recover().flush(root)
    }

    // The pool lock serializes snapshots, flushes and immediate configuration
    // commits. A failed write leaves the dirty count intact for retry.
    fn metrics(
        &self,
        state: &AppState,
        kind: &str,
        apply: impl FnOnce(&mut Pool) -> Result<()>,
    ) -> Result<()> {
        let mut p = self.pool.lock().or_recover();
        p.rollover();
        apply(&mut p)?;
        p.updated = now_ms();
        p.pending = p.pending.saturating_add(1);
        if p.exiting || p.pending >= METRIC_BATCH {
            p.save(&state.data_dir)?;
        } else if !p.scheduled {
            let pool = Arc::downgrade(&self.pool);
            let root = state.data_dir.clone();
            p.scheduled = true;
            if std::thread::Builder::new()
                .name("quota-flush".into())
                .spawn(move || {
                    loop {
                        std::thread::sleep(FLUSH_DELAY);
                        let Some(pool) = pool.upgrade() else { break };
                        let mut p = pool.lock().or_recover();
                        if p.flush(&root).is_ok() || p.exiting {
                            p.scheduled = false;
                            break;
                        }
                    }
                })
                .is_err()
            {
                p.scheduled = false;
                p.save(&state.data_dir)?;
            }
        }
        let event = if kind == "account_switched" {
            p.recent.first().cloned().unwrap_or_default()
        } else {
            json!({"updatedAtMs":p.updated})
        };
        drop(p);
        self.notify(state, kind, event);
        Ok(())
    }

    fn notify(&self, state: &AppState, kind: &str, event: Value) {
        state
            .sync
            .events
            .publish(None, "ai_quota", kind, event.clone());
        let emit = self.emit.lock().or_recover().clone();
        if let Some(e) = emit {
            e("ai-quota-changed", json!({"kind":kind,"payload":event}))
        }
    }

    pub fn init(&self, state: &AppState) {
        if let Ok(raw) = std::fs::read_to_string(state.data_dir.join(STORE))
            && vault::is_protected(&raw)
            && let Ok(data) = vault::unprotect_string(&raw).map(Zeroizing::new)
            && let Ok(pool) = serde_json::from_str(&data)
        {
            *self.pool.lock().or_recover() = pool
        }
    }
    pub fn set_emitter(&self, e: SyncEventEmitter) {
        *self.emit.lock().or_recover() = Some(e)
    }
    fn change<T>(
        &self,
        state: &AppState,
        kind: &str,
        apply: impl FnOnce(&mut Pool) -> Result<T>,
    ) -> Result<T> {
        let mut guard = self.pool.lock().or_recover();
        let mut p = guard.clone();
        p.rollover();
        let result = apply(&mut p)?;
        let config_changed = guard.accounts.len() != p.accounts.len()
            || guard
                .accounts
                .iter()
                .zip(&p.accounts)
                .any(|(a, b)| a.id != b.id || a.model_filter != b.model_filter);
        p.updated = now_ms();
        p.save(&state.data_dir)?;
        let event = if kind == "account_switched" {
            p.recent.first().cloned().unwrap_or_default()
        } else {
            json!({"updatedAtMs":p.updated})
        };
        *guard = p;
        drop(guard);
        if config_changed {
            state.sync.auto_cloud.pool_changed(&state.data_dir)
        }
        self.notify(state, kind, event);
        Ok(result)
    }
    pub fn view(&self, state: &AppState, local: bool) -> Value {
        let running = self
            .listener
            .lock()
            .or_recover()
            .as_ref()
            .is_some_and(|t| !t.is_finished());
        let mut p = self.pool.lock().or_recover();
        p.rollover();
        for a in &mut p.accounts {
            a.revive();
        }
        json!({"todayRequests":p.usage.requests,"todayFailovers":p.usage.failovers,"todayTokens":p.usage.tokens,"gatewayRunning":running,"gatewayPort":p.port,"strategy":p.strategy,"activeAccountId":p.active,"updatedAtMs":p.updated,"accounts":p.accounts.iter().map(|a|a.view(local,state)).collect::<Vec<_>>(),"recentSwitches":p.recent})
    }
    pub fn stop(&self) {
        if let Some(t) = self.listener.lock().or_recover().take() {
            t.abort()
        }
    }
}
fn switched(p: &mut Pool, from: &str, to: &str, reason: &str) {
    let label = |id: &str| {
        p.accounts
            .iter()
            .find(|a| a.id == id)
            .map(|a| a.name.as_str())
            .unwrap_or_default()
    };
    let row = json!({"fromName":label(from),"toName":label(to),"reason":reason,"atMs":now_ms()});
    p.active = to.into();
    p.recent.insert(0, row);
    p.recent.truncate(12);
}
pub async fn command(state: Arc<AppState>, input: Value, local: bool) -> Result<Value> {
    let radar = &state.sync.ai;
    let input = SensitiveJson(input);
    let action = input["action"].as_str().unwrap_or_default();
    let id = input["accountId"].as_str().unwrap_or_default();
    match action {
        "status" => {
            if input["refresh"] == true {
                refresh(&state, "").await?
            }
            return Ok(radar.view(&state, local));
        }
        "refresh_all" => refresh(&state, "").await?,
        "probe" if local => refresh(&state, id).await?,
        "gateway" if local => {
            let _guard = radar.manage.lock().await;
            if input["enabled"] == true {
                if input["independent"] != true {
                    return Err("请确认只在独立授权、允许故障转移的上游之间切换");
                }
                let port = input["port"].as_u64().unwrap_or(17892);
                if !(1024..=65535).contains(&port) || port == 17890 {
                    return Err("端口不可用");
                }
                let token = input["token"].as_str().unwrap_or_default();
                if !(20..=256).contains(&token.len())
                    || !token.bytes().all(|b| b.is_ascii_graphic())
                {
                    return Err("请输入 20 至 256 位本机令牌");
                }
                let listener = TcpListener::bind(("127.0.0.1", port as u16))
                    .await
                    .map_err(|_| "端口已被占用")?;
                radar.change(&state, "quota_updated", |p| {
                    if p.accounts.iter().any(|a| {
                        a.key == token
                            || a.name.contains(token)
                            || a.group.contains(token)
                            || a.model_filter.contains(token)
                    }) {
                        return Err(INVALID);
                    }
                    p.token.zeroize();
                    p.token = token.into();
                    p.port = port as u16;
                    Ok(())
                })?;
                radar.stop();
                *radar.listener.lock().or_recover() =
                    Some(tokio::spawn(serve(Arc::downgrade(&state), listener)));
            } else {
                radar.stop();
                radar.change(&state, "quota_updated", |p| {
                    p.token.zeroize();
                    Ok(())
                })?;
            }
        }
        "add" if local => {
            let a = account(&state, &input)?;
            radar.change(&state, "quota_updated", move |p| {
                if p.accounts.len() >= 64
                    || p.accounts.iter().any(|b| {
                        (!a.web() && a.key == b.key)
                            || (a.web() && b.profile == a.profile)
                            || (!b.key.is_empty()
                                && (a.name.contains(&b.key)
                                    || a.group.contains(&b.key)
                                    || a.model_filter.contains(&b.key)))
                    })
                    || (!p.token.is_empty()
                        && (a.key == p.token
                            || a.name.contains(&p.token)
                            || a.group.contains(&p.token)
                            || a.model_filter.contains(&p.token)))
                    || (!a.key.is_empty()
                        && p.accounts.iter().any(|b| {
                            b.name.contains(&a.key)
                                || b.group.contains(&a.key)
                                || b.model_filter.contains(&a.key)
                        }))
                {
                    return Err("账号已存在或配置不安全");
                }
                if p.active.is_empty() {
                    p.active = a.id.clone()
                }
                p.accounts.push(a);
                Ok(())
            })?
        }
        "delete" | "toggle" if local => radar.change(&state, "quota_updated", |p| {
            let a = p.accounts.iter_mut().find(|a| a.id == id).ok_or(INVALID)?;
            if action == "delete" {
                p.accounts.retain(|a| a.id != id)
            } else {
                a.enabled = !a.enabled
            }
            if p.active == id {
                p.active = p
                    .accounts
                    .iter()
                    .find(|a| a.ready())
                    .map(|a| a.id.clone())
                    .unwrap_or_default()
            }
            Ok(())
        })?,
        "set_strategy" => radar.change(&state, "quota_updated", |p| {
            let st = input["strategy"].as_str().unwrap_or_default();
            if !matches!(st, "priority" | "round_robin" | "highest_quota") {
                return Err(INVALID);
            }
            p.strategy = st.into();
            p.cursor = 0;
            Ok(())
        })?,
        "set_filter" if local => radar.change(&state, "quota_updated", |p| {
            let value = clean_filter(input["modelFilter"].as_str().ok_or(INVALID)?)?;
            if (!p.token.is_empty() && value.contains(&p.token))
                || p.accounts
                    .iter()
                    .any(|a| !a.key.is_empty() && value.contains(&a.key))
            {
                return Err(INVALID);
            }
            let a = p
                .accounts
                .iter_mut()
                .find(|a| a.id == id && !a.web())
                .ok_or(INVALID)?;
            a.model_filter = value;
            Ok(())
        })?,
        "clear_cooldown" => radar.change(&state, "quota_updated", |p| {
            let a = p.accounts.iter_mut().find(|a| a.id == id).ok_or(INVALID)?;
            clear_cooldown(a)
        })?,
        "mark_cooldown" => radar.change(&state, "quota_updated", |p| {
            let a = p.accounts.iter_mut().find(|a| a.id == id).ok_or(INVALID)?;
            a.revive();
            if !a.ready() {
                return Err("当前账号已有额度限制，请等待重置或重新检测");
            }
            let until = input["resetAtMs"].as_i64().unwrap_or_else(|| {
                now_ms()
                    + 1000
                        * input["cooldownSec"]
                            .as_u64()
                            .unwrap_or(a.window)
                            .clamp(1, 2592000) as i64
            });
            if until <= now_ms() || until > now_ms() + 2592000000 {
                return Err(INVALID);
            }
            a.cool(until);
            Ok(())
        })?,
        "activate" | "next_ready" => {
            let (from, target) = {
                let mut p = radar.pool.lock().or_recover();
                for a in &mut p.accounts {
                    a.revive();
                }
                let source = if action == "next_ready" && !id.is_empty() {
                    id
                } else {
                    &p.active
                };
                let from = p.accounts.iter().find(|a| a.id == source).cloned();
                let to = p
                    .accounts
                    .iter()
                    .filter(|a| {
                        a.ready()
                            && if action == "activate" {
                                a.id == id
                            } else {
                                a.id != source
                                    && from.as_ref().is_none_or(|f| {
                                        f.web() == a.web()
                                            && (a.web()
                                                || (f.provider == "anthropic")
                                                    == (a.provider == "anthropic"))
                                    })
                                    && a.status == "ready"
                            }
                    })
                    .min_by_key(|a| a.priority)
                    .cloned()
                    .ok_or("暂无可用账号")?;
                (from, to)
            };
            if target.web() {
                let valid = state
                    .library
                    .read()
                    .or_recover()
                    .get(target.profile)
                    .is_ok_and(|p| !p.archived && p.trashed == 0 && p.sync_uuid == target.uuid);
                if !valid || !super::rpc::launch_url(&state, target.profile, &target.base).await {
                    return Err("无法打开绑定环境");
                }
            }
            radar.change(&state, "account_switched", |p| {
                if !p.accounts.iter().any(|a| a.id == target.id && a.ready()) {
                    return Err(INVALID);
                }
                if target.web()
                    && action == "next_ready"
                    && let Some(a) = p
                        .accounts
                        .iter_mut()
                        .find(|a| from.as_ref().is_some_and(|f| a.id == f.id))
                {
                    a.cool(now_ms() + a.window as i64 * 1000)
                }
                let old = p.active.clone();
                switched(p, &old, &target.id, "手动选择");
                Ok(())
            })?;
        }
        _ => return Err("不支持的操作"),
    }
    if local {
        return Ok(radar.view(&state, true));
    }
    let p = radar.pool.lock().or_recover();
    Ok(
        json!({"ok":true,"action":action,"activeAccountId":p.active,"activeAccountName":p.accounts.iter().find(|a|a.id==p.active).map(|a|a.name.as_str()).unwrap_or_default(),"message":"设置已更新"}),
    )
}

fn client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .connect_timeout(Duration::from_secs(8))
        .read_timeout(Duration::from_secs(90))
        .timeout(Duration::from_secs(300))
        .build()
        .map_err(|_| NETWORK)
}
fn request(
    http: &reqwest::Client,
    a: &AiAccountEntry,
    method: reqwest::Method,
    path: &str,
) -> Result<reqwest::RequestBuilder> {
    let r = http.request(method, format!("{}{path}", a.base));
    let api_key = || {
        let mut value = reqwest::header::HeaderValue::from_str(&a.key).map_err(|_| INVALID)?;
        value.set_sensitive(true);
        Ok::<_, &'static str>(value)
    };
    Ok(match a.provider.as_str() {
        "anthropic" => r
            .header("x-api-key", api_key()?)
            .header("anthropic-version", "2023-06-01"),
        "gemini" if path == "/v1beta/models" => r.header("x-goog-api-key", api_key()?),
        _ => r.bearer_auth(&a.key),
    })
}
fn header<'a>(h: &'a reqwest::header::HeaderMap, k: &str) -> Option<&'a str> {
    h.get(k)?.to_str().ok()
}
fn until(s: &str) -> Option<i64> {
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
fn rate(a: &mut AiAccountEntry, h: &reqwest::header::HeaderMap) {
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
fn failure(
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
    } else {
        return None;
    };
    a.error = reason.into();
    a.checked = now_ms();
    Some(reason)
}
async fn bounded(mut r: reqwest::Response, cap: usize) -> Result<Vec<u8>> {
    let mut b = Vec::new();
    while let Some(chunk) = r.chunk().await.map_err(|_| NETWORK)? {
        if b.len() + chunk.len() > cap {
            return Err(NETWORK);
        }
        b.extend_from_slice(&chunk)
    }
    Ok(b)
}
fn number(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|x| x.is_finite())
}
fn credit(a: &mut AiAccountEntry, amount: f64, total: Option<f64>, unit: &str) {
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
async fn probe(http: &reqwest::Client, a: &mut AiAccountEntry) -> Result<()> {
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
/// Only health fields cross the asynchronous boundary. Never replace usage,
/// credentials, filters, or manual configuration with a stale request copy.
struct AccountOutcome<'a> {
    observed: &'a AiAccountEntry,
    probe: bool,
}
impl AccountOutcome<'_> {
    fn merge(self, current: &mut AiAccountEntry) {
        let a = self.observed;
        let stale = current.generation != a.generation;
        current.retry_until = current.retry_until.max(a.retry_until);
        current.recovery |= a.recovery;
        let auth = |a: &AiAccountEntry| a.error.starts_with("HTTP 401");
        if !auth(a)
            && (stale || !self.probe)
            && (auth(current) || current.status == "exhausted" && a.status != "exhausted")
        {
            return;
        }
        if stale && !auth(a) && a.status != "exhausted" && a.status != "cooldown" {
            return;
        }
        if current.cooldown > now_ms()
            && !matches!(a.status.as_str(), "cooldown" | "exhausted")
            && !auth(a)
        {
            return;
        }
        current.generation = current.generation.saturating_add(1);
        current.checked = current.checked.max(a.checked);
        current.status.clone_from(&a.status);
        current.error.clone_from(&a.error);
        current.remaining = a.remaining;
        current.balance.clone_from(&a.balance);
        current.cooldown = if a.status == "cooldown" {
            current.cooldown.max(a.cooldown).max(current.retry_until)
        } else {
            0
        };
        current.reset = a.reset.max(current.cooldown).max(current.retry_until);
        if self.probe && a.ready() {
            current.retry_until = 0;
            current.recovery = false;
        }
    }
}
struct RecoveryLease<'a> {
    radar: &'a Radar,
    id: String,
}
impl Drop for RecoveryLease<'_> {
    fn drop(&mut self) {
        self.radar.recovering.lock().or_recover().remove(&self.id);
    }
}
impl Radar {
    fn claim(&self, id: &str) -> Option<RecoveryLease<'_>> {
        self.recovering
            .lock()
            .or_recover()
            .insert(id.to_owned())
            .then(|| RecoveryLease {
                radar: self,
                id: id.into(),
            })
    }
}
async fn refresh(state: &Arc<AppState>, id: &str) -> Result<()> {
    let radar = &state.sync.ai;
    let _lock = radar.probing.try_lock().map_err(|_| "正在检测")?;
    let batch: Vec<_> = radar
        .pool
        .lock()
        .or_recover()
        .accounts
        .iter()
        .filter(|a| {
            a.enabled
                && !a.web()
                && (id.is_empty() || a.id == id)
                && a.retry_until <= now_ms()
                && a.cooldown <= now_ms()
                && now_ms() - a.checked > 2000
        })
        .cloned()
        .collect();
    if batch.is_empty() {
        return Ok(());
    }
    if radar.probe_client.get().is_none() {
        let _ = radar.probe_client.set(client()?);
    }
    let http = radar.probe_client.get().ok_or(NETWORK)?;
    let results: Vec<_> = stream::iter(batch.into_iter().filter_map(|mut a| {
        let lease = radar.claim(&a.id)?;
        let http = http.clone();
        Some(async move {
            let generation = a.generation;
            if let Err(e) = timeout(Duration::from_secs(15), probe(&http, &mut a))
                .await
                .unwrap_or(Err(NETWORK))
            {
                a.status = "error".into();
                a.error = e.into();
            }
            a.checked = now_ms();
            a.generation = generation;
            (a, lease)
        })
    }))
    .buffer_unordered(4)
    .collect()
    .await;
    radar.change(state, "quota_updated", |p| {
        for (a, _lease) in results {
            if let Some(saved) = p.accounts.iter_mut().find(|x| x.id == a.id) {
                AccountOutcome {
                    observed: &a,
                    probe: true,
                }
                .merge(saved)
            }
        }
        Ok(())
    })
}

type Out = Response<UnsyncBoxBody<Bytes, std::io::Error>>;
fn reply(status: u16, data: impl Into<Bytes>) -> Out {
    Response::builder()
        .status(status)
        .header("Content-Type", "application/json")
        .header("Cache-Control", "no-store")
        .body(
            Full::new(data.into())
                .map_err(|never| match never {})
                .boxed_unsync(),
        )
        .unwrap_or_else(|_| {
            Response::new(
                Full::new(Bytes::new())
                    .map_err(|never| match never {})
                    .boxed_unsync(),
            )
        })
}
fn denied(status: u16) -> Out {
    reply(
        status,
        json!({"error":{"message":"Gateway request unavailable","status":status}}).to_string(),
    )
}
fn choices(p: &mut Pool, path: &str, model: Option<&str>) -> Vec<AiAccountEntry> {
    for a in &mut p.accounts {
        a.revive();
    }
    let accepts = |a: &AiAccountEntry| {
        !a.web() && a.supports(model) && ((path == "/v1/messages") == (a.provider == "anthropic"))
    };
    let primary = p
        .accounts
        .iter()
        .find(|a| a.enabled && a.id == p.active && accepts(a))
        .or_else(|| {
            p.accounts
                .iter()
                .filter(|a| a.enabled && accepts(a))
                .min_by_key(|a| a.priority)
        });
    let mut list: Vec<_> = p
        .accounts
        .iter()
        .filter(|a| a.ready() && accepts(a) && primary.is_some_and(|b| b.group == a.group))
        .cloned()
        .collect();
    list.sort_by_key(|a| a.priority);
    if !list.is_empty() {
        match p.strategy.as_str() {
            "highest_quota" => list.sort_by(|a, b| {
                b.remaining
                    .partial_cmp(&a.remaining)
                    .unwrap_or(std::cmp::Ordering::Equal)
            }),
            "round_robin" => {
                let index = p.cursor % list.len();
                list.rotate_left(index);
                p.cursor = p.cursor.wrapping_add(1);
            }
            _ => list.sort_by_key(|a| a.id != p.active),
        }
    }
    list
}
fn authorize(radar: &Radar, req: &Request<Incoming>) -> std::result::Result<(), u16> {
    let method = req.method();
    let path = req.uri().path();
    if req.uri().authority().is_some()
        || req.uri().query().is_some()
        || req.headers().contains_key("origin")
        || !matches!(
            (method.as_str(), path),
            ("GET", "/v1/models")
                | (
                    "POST",
                    "/v1/chat/completions" | "/v1/responses" | "/v1/messages"
                )
        )
    {
        return Err(404);
    }
    {
        let p = radar.pool.lock().or_recover();
        let h = req.headers();
        if p.token.is_empty()
            || h.get_all("authorization").iter().count() != 1
            || !header(h, "authorization").is_some_and(|v| {
                super::node::constant_time_eq(
                    v.as_bytes(),
                    Zeroizing::new(format!("Bearer {}", p.token)).as_bytes(),
                )
            })
        {
            return Err(401);
        }
        if !header(h, "host").is_some_and(|v| {
            v == format!("127.0.0.1:{}", p.port) || v == format!("localhost:{}", p.port)
        }) {
            return Err(403);
        }
    }
    Ok(())
}
#[derive(Deserialize)]
struct ModelOnly<'a> {
    #[serde(borrow)]
    model: Option<&'a serde_json::value::RawValue>,
}
fn request_model(bytes: &[u8]) -> Result<String> {
    if bytes.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
        return Err(INVALID);
    }
    let body: ModelOnly = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
    Ok(body
        .model
        .and_then(|m| serde_json::from_str::<String>(m.get()).ok())
        .unwrap_or_default())
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Tokens {
    prompt_tokens: Option<u64>,
    input_tokens: Option<u64>,
    completion_tokens: Option<u64>,
    output_tokens: Option<u64>,
    total_tokens: Option<u64>,
}
#[derive(Deserialize)]
struct Envelope<'a> {
    #[serde(borrow)]
    usage: Option<&'a serde_json::value::RawValue>,
    #[serde(borrow)]
    error: Option<&'a serde_json::value::RawValue>,
    #[serde(borrow)]
    message: Option<&'a serde_json::value::RawValue>,
    #[serde(borrow)]
    response: Option<&'a serde_json::value::RawValue>,
}
impl Envelope<'_> {
    fn apply(&self, counter: &mut TokenCounter) {
        #[derive(Deserialize)]
        struct Nested {
            usage: Option<Tokens>,
        }
        let nested = |raw: &serde_json::value::RawValue| {
            serde_json::from_str::<Nested>(raw.get()).ok()?.usage
        };
        for u in [
            self.usage
                .and_then(|raw| serde_json::from_str::<Tokens>(raw.get()).ok()),
            self.message.and_then(nested),
            self.response.and_then(nested),
        ]
        .into_iter()
        .flatten()
        {
            counter.reported = true;
            counter.input = counter
                .input
                .max(u.prompt_tokens.or(u.input_tokens).unwrap_or_default());
            counter.output = counter
                .output
                .max(u.completion_tokens.or(u.output_tokens).unwrap_or_default());
            counter.total = counter.total.max(u.total_tokens.unwrap_or_default());
        }
    }
}
// The permit lives with the downstream Bytes, including slow local readers.
static BODY_BUDGET: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(192 * 1024 * 1024);
struct BudgetedBody {
    bytes: Vec<u8>,
    _permit: tokio::sync::SemaphorePermit<'static>,
}
impl AsRef<[u8]> for BudgetedBody {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}
async fn gateway(state: Arc<AppState>, req: Request<Incoming>, http: reqwest::Client) -> Out {
    let method = req.method().clone();
    let path = req.uri().path().to_owned();

    let radar = &state.sync.ai;
    match authorize(radar, &req) {
        Ok(()) => (),
        Err(status) => {
            // Windows resets a connection closed with unread request data. Drain short rejected
            // messages before replying. Never wait for an unbounded or slow unauthenticated body.
            let _ = timeout(
                Duration::from_secs(2),
                Limited::new(req.into_body(), 64 * 1024).collect(),
            )
            .await;
            return denied(status);
        }
    };
    let size = header(req.headers(), "content-length")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(8 * 1024 * 1024);
    if size > 8 * 1024 * 1024 {
        return denied(413);
    }
    let Ok(_request) = BODY_BUDGET.try_acquire_many(size as u32) else {
        return denied(503);
    };
    let Ok(Ok(body)) = timeout(
        Duration::from_secs(15),
        Limited::new(req.into_body(), size).collect(),
    )
    .await
    else {
        return denied(413);
    };
    let bytes = body.to_bytes();
    let model = if method == hyper::Method::POST {
        let Ok(model) = request_model(&bytes) else {
            return denied(400);
        };
        Some(model)
    } else {
        None
    };
    let list = choices(&mut radar.pool.lock().or_recover(), &path, model.as_deref());
    let mut previous = None;
    let mut last = 503;
    for mut a in list {
        if previous.is_some() && a.status != "ready" {
            continue;
        }
        if !radar
            .pool
            .lock()
            .or_recover()
            .accounts
            .iter()
            .any(|x| x.id == a.id && x.ready() && (x.generation == a.generation || !x.recovery))
        {
            continue;
        }
        let _lease = if a.recovery || a.retry_until > 0 {
            let Some(lease) = radar.claim(&a.id) else {
                continue;
            };
            Some(lease)
        } else {
            None
        };
        let target = match a.provider.as_str() {
            "openrouter" => format!("/api{path}"),
            "gemini" => format!("/v1beta/openai{}", path.trim_start_matches("/v1")),
            _ => path.clone(),
        };
        let Ok(mut rq) = request(&http, &a, method.clone(), &target) else {
            return denied(502);
        };
        if method == hyper::Method::POST {
            rq = rq
                .header("content-type", "application/json")
                .body(bytes.clone())
        }
        let mut meter = RequestMeter::new(state.clone(), a.id.clone(), previous.is_some());
        let sent = rq.send().await;
        meter.header_ms = Some(meter.elapsed_ms());
        let Ok(resp) = sent else {
            let _ = radar.change(&state, "quota_updated", |p| {
                let x = p
                    .accounts
                    .iter_mut()
                    .find(|x| x.id == a.id && x.ready())
                    .ok_or(INVALID)?;
                if x.generation != a.generation {
                    return Ok(());
                }
                x.generation = x.generation.saturating_add(1);
                x.error = NETWORK.into();
                x.status = "error".into();
                x.checked = now_ms();
                Ok(())
            });
            return denied(502);
        };
        meter.phase = Phase::HeadersReceived;
        let status = resp.status();
        let h = resp.headers().clone();
        if status.is_redirection() {
            return denied(502);
        }
        let sse = status.is_success()
            && header(&h, "content-type").is_some_and(|c| c.starts_with("text/event-stream"));
        let mut non_stream = None;
        let mut stream_response = Some(resp);
        if !sse {
            let Some(response) = stream_response.take() else {
                return denied(502);
            };
            let capacity = response
                .content_length()
                .unwrap_or(16 * 1024 * 1024)
                .min(16 * 1024 * 1024) as usize;
            let Ok(permit) = BODY_BUDGET.try_acquire_many(capacity as u32) else {
                return denied(503);
            };
            let Ok(buf) = bounded(response, capacity).await else {
                return denied(502);
            };
            let envelope = serde_json::from_slice::<Envelope>(&buf).ok();
            if let Some(e) = &envelope {
                e.apply(&mut meter.usage)
            }
            let error = envelope.as_ref().and_then(|e| e.error);
            let parsed = if let Some(raw) = error {
                #[derive(Deserialize)]
                struct ErrorFields {
                    code: Option<String>,
                    #[serde(rename = "type")]
                    kind: Option<String>,
                    scope: Option<String>,
                }
                if let Ok(f) = serde_json::from_str::<ErrorFields>(raw.get()) {
                    json!({"error":{"code":f.code,"type":f.kind,"scope":f.scope}})
                } else {
                    json!({"error":true})
                }
            } else if envelope.is_some() {
                json!({})
            } else {
                serde_json::from_slice(&buf).unwrap_or_default()
            };
            meter.finish(true);
            let generation = a.generation;
            if let Some(reason) = failure(&mut a, status.as_u16(), &h, &parsed) {
                a.generation = generation;
                last = if status.is_success() {
                    429
                } else {
                    status.as_u16()
                };
                let id = a.id.clone();
                if radar
                    .change(&state, "quota_updated", |p| {
                        let old = p.accounts.iter_mut().find(|x| x.id == id).ok_or(INVALID)?;
                        AccountOutcome {
                            observed: &a,
                            probe: false,
                        }
                        .merge(old);
                        Ok(())
                    })
                    .is_err()
                {
                    return denied(503);
                }
                let scope = parsed["error"]["scope"]
                    .as_str()
                    .or_else(|| header(&h, "x-ratelimit-scope"))
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                if matches!(
                    scope.as_str(),
                    "global" | "shared" | "organization" | "project" | "workspace"
                ) {
                    return denied(last);
                }
                previous = Some((id, reason));
                continue;
            }
            if !status.is_success()
                || parsed.is_null()
                || a.key.is_empty()
                || buf.windows(a.key.len()).any(|w| w == a.key.as_bytes())
                || parsed.get("error").is_some_and(|v| !v.is_null())
            {
                return denied(if status.is_success() {
                    502
                } else {
                    status.as_u16()
                });
            }

            non_stream = Some(Bytes::from_owner(BudgetedBody {
                bytes: buf,
                _permit: permit,
            }))
        }
        let kind = if previous.is_some() {
            "account_switched"
        } else {
            "quota_updated"
        };
        let _ = radar.metrics(&state, kind, |p| {
            let old = p
                .accounts
                .iter_mut()
                .find(|x| x.id == a.id && x.ready())
                .ok_or(INVALID)?;
            if old.generation != a.generation {
                return Ok(());
            }
            old.generation = old.generation.saturating_add(1);
            old.retry_until = 0;
            old.recovery = false;
            old.checked = now_ms();
            old.error.clear();
            rate(old, &h);
            if let Some((from, reason)) = previous {
                switched(p, &from, &a.id, reason)
            } else {
                p.active = a.id.clone()
            }
            Ok(())
        });
        if let Some(data) = non_stream {
            return reply(status.as_u16(), data);
        }
        meter.phase = Phase::Streaming;
        let Some(response) = stream_response else {
            return denied(502);
        };
        let mut upstream = response.bytes_stream();
        let stream = stream::poll_fn(move |cx| {
            use std::task::Poll;
            match upstream.poll_next_unpin(cx) {
                Poll::Ready(Some(Ok(bytes))) => {
                    meter.usage.feed(&bytes);
                    Poll::Ready(Some(Ok(Frame::data(bytes))))
                }
                Poll::Ready(Some(Err(_))) => {
                    meter.finish(false);
                    Poll::Ready(Some(Err(std::io::Error::other("stream ended"))))
                }
                Poll::Ready(None) => {
                    meter.finish(true);
                    Poll::Ready(None)
                }
                Poll::Pending => Poll::Pending,
            }
        });
        return Response::builder()
            .status(status)
            .header("content-type", "text/event-stream")
            .header("cache-control", "no-store")
            .body(BodyExt::boxed_unsync(StreamBody::new(stream)))
            .unwrap_or_else(|_| denied(502));
    }
    denied(last)
}
async fn serve(state: Weak<AppState>, listener: TcpListener) {
    let Ok(http) = client() else { return };
    static GATEWAY: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(32);
    let mut workers = tokio::task::JoinSet::new();
    while let Ok((socket, _)) = listener.accept().await {
        while workers.try_join_next().is_some() {}
        let Ok(permit) = GATEWAY.try_acquire() else {
            continue;
        };
        let Some(owner) = state.upgrade() else { break };
        let client = http.clone();
        workers.spawn(async move {
            let _permit = permit;
            let activity = crate::network::idle::Activity::new();
            let service = service_fn(move |req| {
                let s = owner.clone();
                let http = client.clone();
                async move { Ok::<_, Infallible>(gateway(s, req, http).await) }
            });
            let conn = hyper::server::conn::http1::Builder::new()
                .keep_alive(false)
                .max_headers(64)
                .header_read_timeout(Duration::from_secs(15))
                .timer(hyper_util::rt::TokioTimer::new())
                .serve_connection(TokioIo::new(activity.track(socket)), service);
            tokio::select! {
                _=activity.idle(Duration::from_secs(100))=>{},
                _=timeout(Duration::from_secs(320),conn)=>{}
            }
        });
    }
}

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
struct Usage {
    completed: u64,
    interrupted: u64,
    unreported: u64,
    previous: Option<Box<Usage>>,
    day: i32,
    requests: u64,
    failovers: u64,
    tokens: u64,
    latency_sum: u64,
}
fn day() -> i32 {
    use chrono::Datelike;
    chrono::Local::now().date_naive().num_days_from_ce()
}
impl Usage {
    fn rollover(&mut self, today: i32) {
        if self.day != today {
            self.previous = None;
            let old = std::mem::take(self);
            *self = Self {
                previous: (old.day != 0).then(|| Box::new(old)),
                day: today,
                ..Self::default()
            }
        }
    }
    fn average(&self) -> u32 {
        self.latency_sum
            .checked_div(self.requests)
            .unwrap_or_default()
            .min(u32::MAX as u64) as u32
    }
}
impl Pool {
    fn rollover(&mut self) {
        let today = day();
        self.usage.rollover(today);
        for a in &mut self.accounts {
            a.usage.rollover(today)
        }
    }
}
fn clean_filter(value: &str) -> Result<String> {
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
#[derive(Default)]
struct TokenCounter {
    event: Vec<u8>,
    reported: bool,
    discard_event: bool,
    line: Vec<u8>,
    oversized: bool,
    input: u64,
    output: u64,
    total: u64,
}
impl TokenCounter {
    #[cfg(test)]
    fn read(&mut self, v: &Value) {
        for usage in [&v["usage"], &v["message"]["usage"], &v["response"]["usage"]] {
            let Some(map) = usage.as_object() else {
                continue;
            };
            self.reported = true;
            let count = |a: &str, b: &str| {
                map.get(a)
                    .or_else(|| map.get(b))
                    .and_then(Value::as_u64)
                    .unwrap_or_default()
            };
            self.input = self.input.max(count("prompt_tokens", "input_tokens"));
            self.output = self.output.max(count("completion_tokens", "output_tokens"));
            self.total = self.total.max(count("total_tokens", "total_tokens"));
        }
    }
    fn tokens(&self) -> u64 {
        self.total.max(self.input.saturating_add(self.output))
    }
    fn feed(&mut self, chunk: &[u8]) -> u64 {
        let before = self.tokens();
        for b in chunk {
            if *b == b'\n' {
                let line = self.line.strip_suffix(b"\r").unwrap_or(&self.line);
                if self.oversized {
                    self.discard_event = true;
                } else if line.is_empty() {
                    self.event.clear();
                    self.discard_event = false;
                } else if !self.discard_event
                    && let Some(data) = line.strip_prefix(b"data:")
                {
                    if self.event.len() + data.len() + 1 > 256 * 1024 {
                        self.discard_event = true;
                    } else {
                        if !self.event.is_empty() {
                            self.event.push(b'\n');
                        }
                        self.event
                            .extend_from_slice(data.strip_prefix(b" ").unwrap_or(data));
                        // Some providers omit the blank separator between complete JSON lines.
                        if let Ok(v) = serde_json::from_slice::<Envelope>(&self.event) {
                            let mut part = Self::default();
                            v.apply(&mut part);
                            self.input = self.input.max(part.input);
                            self.output = self.output.max(part.output);
                            self.total = self.total.max(part.total);
                            self.reported |= part.reported;
                            self.event.clear();
                        }
                    }
                }
                self.line.clear();
                self.oversized = false;
            } else if self.line.len() < 256 * 1024 {
                self.line.push(*b)
            } else {
                self.oversized = true
            }
        }
        self.tokens().saturating_sub(before)
    }
}
#[derive(PartialEq)]
enum Phase {
    Started,
    HeadersReceived,
    Streaming,
    Completed,
    Interrupted,
}
struct RequestMeter {
    state: Arc<AppState>,
    account: String,
    phase: Phase,
    usage: TokenCounter,
    started_day: i32,
    header_ms: Option<u64>,
    start: std::time::Instant,
    failover: bool,
}
impl RequestMeter {
    fn new(state: Arc<AppState>, account: String, failover: bool) -> Self {
        Self {
            state,
            account,
            phase: Phase::Started,
            usage: TokenCounter::default(),
            started_day: day(),
            header_ms: None,
            start: std::time::Instant::now(),
            failover,
        }
    }
    fn elapsed_ms(&self) -> u64 {
        self.start.elapsed().as_millis().clamp(1, u32::MAX as u128) as u64
    }
    fn finish(&mut self, complete: bool) {
        if matches!(self.phase, Phase::Completed | Phase::Interrupted) {
            return;
        }
        self.phase = if complete {
            Phase::Completed
        } else {
            Phase::Interrupted
        };
        let _ = self
            .state
            .sync
            .ai
            .metrics(&self.state, "quota_updated", |p| {
                let a = p
                    .accounts
                    .iter_mut()
                    .find(|a| a.id == self.account)
                    .ok_or(INVALID)?;
                for (u, global) in [(&mut p.usage, true), (&mut a.usage, false)] {
                    u.record(self, global);
                }
                Ok(())
            });
    }
}
impl Drop for RequestMeter {
    fn drop(&mut self) {
        self.finish(false)
    }
}
impl Usage {
    // Late completions are attributed to the request start date, never
    // incrementing today's counters with yesterday's tokens.
    fn record(&mut self, m: &RequestMeter, global: bool) {
        if self.day != m.started_day {
            let old = self.previous.get_or_insert_with(|| {
                Box::new(Usage {
                    day: m.started_day,
                    ..Default::default()
                })
            });
            if old.day != m.started_day {
                **old = Usage {
                    day: m.started_day,
                    ..Default::default()
                };
            }
            old.record(m, global);
            return;
        }
        if !global || !m.failover {
            self.requests = self.requests.saturating_add(1);
        }
        if m.failover {
            self.failovers = self.failovers.saturating_add(1);
        }
        self.latency_sum = self
            .latency_sum
            .saturating_add(m.header_ms.unwrap_or_else(|| m.elapsed_ms()));
        self.tokens = self.tokens.saturating_add(m.usage.tokens());
        if m.phase == Phase::Completed {
            self.completed = self.completed.saturating_add(1)
        } else {
            self.interrupted = self.interrupted.saturating_add(1)
        }
        if !m.usage.reported {
            self.unreported = self.unreported.saturating_add(1)
        }
    }
}
#[cfg(test)]
fn record_attempt(state: &AppState, id: &str, failover: bool, start: std::time::Instant) {
    let ms = start.elapsed().as_millis().clamp(1, u32::MAX as u128) as u64;
    let _ = state.sync.ai.metrics(state, "quota_updated", |p| {
        let a = p.accounts.iter_mut().find(|a| a.id == id).ok_or(INVALID)?;
        a.usage.requests = a.usage.requests.saturating_add(1);
        a.usage.latency_sum = a.usage.latency_sum.saturating_add(ms);
        if failover {
            p.usage.failovers = p.usage.failovers.saturating_add(1);
            a.usage.failovers = a.usage.failovers.saturating_add(1)
        } else {
            p.usage.requests = p.usage.requests.saturating_add(1)
        }
        Ok(())
    });
}
#[cfg(test)]
fn record_tokens(state: &AppState, id: &str, n: u64) {
    if n == 0 {
        return;
    }
    let _ = state.sync.ai.metrics(state, "quota_updated", |p| {
        let a = p.accounts.iter_mut().find(|a| a.id == id).ok_or(INVALID)?;
        a.usage.tokens = a.usage.tokens.saturating_add(n);
        p.usage.tokens = p.usage.tokens.saturating_add(n);
        Ok(())
    });
}

/// No local gateway credential, active pointer, statistics or recent activity belongs in a backup.
pub(super) fn seal_pool(state: &AppState, pass: &str) -> Result<(Value, usize)> {
    use age::secrecy::SecretString;
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let entries:Vec<_>=state.sync.ai.pool.lock().or_recover().accounts.iter().map(|a|json!({
 "mode":a.mode,"provider":a.provider,"name":a.name,"priority":a.priority,"group":a.group,
 "modelFilter":a.model_filter,"syncUuid":a.uuid,"windowSec":a.window,"lowThresholdPercent":a.threshold,
 "baseUrl":if a.web(){""}else{&a.base},"url":if a.web(){&a.base}else{""},"apiKey":a.key
 })).collect();
    let count = entries.len();
    let entries = SensitiveJson(Value::Array(entries));
    let mut encrypted = Vec::new();
    let mut writer = age::Encryptor::with_user_passphrase(SecretString::from(pass.to_owned()))
        .wrap_output(&mut encrypted)
        .map_err(|_| IO)?;
    #[derive(Serialize)]
    struct Backup {
        schema: &'static str,
        entries: SensitiveJson,
    }
    serde_json::to_writer(
        &mut writer,
        &Backup {
            schema: "lumapocket.ai-pool.v1",
            entries,
        },
    )
    .map_err(|_| IO)?;
    writer.finish().map_err(|_| IO)?;
    Ok((
        json!({"format":"age-v1","ciphertext":STANDARD.encode(encrypted)}),
        count,
    ))
}
pub(super) fn open_pool(sealed: &Value, pass: &str) -> Result<Vec<SensitiveJson>> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use std::io::Read;
    const BAD: &str = "AI 账号池密封数据无效";
    if sealed.as_object().is_none_or(|m| m.len() != 2) || sealed["format"] != "age-v1" {
        return Err(BAD);
    }
    let raw = sealed["ciphertext"]
        .as_str()
        .filter(|s| s.len() <= 4 * 1024 * 1024)
        .ok_or(BAD)?;
    let b = STANDARD.decode(raw).map_err(|_| BAD)?;
    let id = age::scrypt::Identity::new(age::secrecy::SecretString::from(pass.to_owned()));
    let reader = age::Decryptor::new(&b[..])
        .map_err(|_| BAD)?
        .decrypt(std::iter::once(&id as &dyn age::Identity))
        .map_err(|_| BAD)?;
    let mut data = Zeroizing::new(Vec::new());
    reader
        .take(2 * 1024 * 1024 + 1)
        .read_to_end(&mut data)
        .map_err(|_| BAD)?;
    if data.len() > 2 * 1024 * 1024 {
        return Err(BAD);
    }
    let mut decoded = SensitiveJson(serde_json::from_slice(&data).map_err(|_| BAD)?);
    if decoded["schema"] != "lumapocket.ai-pool.v1" {
        return Err(BAD);
    }
    if !decoded["entries"].is_array() {
        return Err(BAD);
    }
    let Value::Array(list) = decoded.0["entries"].take() else {
        return Err(BAD);
    };
    let list: Vec<_> = list.into_iter().map(SensitiveJson).collect();
    if list.len() > 64 {
        return Err(BAD);
    }
    Ok(list)
}
#[cfg(test)]
pub(super) fn merge_pool(state: &AppState, entries: Vec<SensitiveJson>) -> Result<usize> {
    let lib = state.library.read().or_recover();
    state
        .sync
        .ai
        .change(state, "quota_updated", |p| plan_pool(&lib, p, entries))
}
pub(super) fn plan_pool(
    lib: &crate::core::model::Library,
    pool: &mut Pool,
    entries: Vec<SensitiveJson>,
) -> Result<usize> {
    let mut checked = vec![];
    for mut raw in entries {
        if raw["mode"] == "browser_profile" {
            let Some(uuid) = raw["syncUuid"].as_str().filter(|s| !s.is_empty()) else {
                continue;
            };
            let Some(profile) = lib
                .find_by_sync_uuid(uuid)
                .filter(|p| p.sync_to_phone && !p.archived && p.trashed == 0)
            else {
                continue;
            };
            raw.0["profileId"] = json!(profile.id);
        }
        let mut a = account_for(lib, &raw)?;
        a.enabled = false;
        checked.push(a);
    }
    let mut count = 0;
    for a in checked {
        if pool.accounts.len() >= 64
            || pool.accounts.iter().any(|old| {
                (!a.web() && a.key == old.key)
                    || (a.web() && old.profile == a.profile)
                    || (!old.key.is_empty()
                        && (a.name.contains(&old.key)
                            || a.model_filter.contains(&old.key)
                            || a.group.contains(&old.key)))
                    || (!a.web()
                        && (old.name.contains(&a.key)
                            || old.model_filter.contains(&a.key)
                            || old.group.contains(&a.key)))
            })
            || (!pool.token.is_empty()
                && (a.key == pool.token
                    || a.name.contains(&pool.token)
                    || a.model_filter.contains(&pool.token)
                    || a.group.contains(&pool.token)))
        {
            continue;
        }
        pool.accounts.push(a);
        count += 1;
    }
    Ok(count)
}
/// Generate only on explicit local requests. Never return a gateway credential through IPC.
pub fn copy_guide(state: &AppState, kind: &str) -> Result<()> {
    if !state
        .sync
        .ai
        .listener
        .lock()
        .or_recover()
        .as_ref()
        .is_some_and(|l| !l.is_finished())
    {
        return Err("请先启用网关");
    }
    let p = state.sync.ai.pool.lock().or_recover();
    let snippet = Zeroizing::new(guide(kind, p.port, &p.token)?);
    crate::browser::win32_layout::set_sensitive_clipboard(&snippet).map_err(|_| "无法复制配置")
}
fn guide(kind: &str, port: u16, token: &str) -> Result<String> {
    if token.is_empty() {
        return Err("请先启用网关");
    }
    let root = format!("http://127.0.0.1:{port}");
    let escaped = Zeroizing::new(token.replace('\'', "''"));
    let token = escaped.as_str();
    Ok(match kind {
        "openai" => {
            format!("$env:OPENAI_BASE_URL = '{root}/v1'\r\n$env:OPENAI_API_KEY = '{token}'")
        }
        "anthropic" => {
            format!("$env:ANTHROPIC_BASE_URL = '{root}'\r\n$env:ANTHROPIC_AUTH_TOKEN = '{token}'")
        }
        "codex" => format!(
            "model_provider = \"luma_local\"\n\n[model_providers.luma_local]\nname = \"LumaBrowse\"\nbase_url = \"{root}/v1\"\nenv_key = \"OPENAI_API_KEY\"\nwire_api = \"responses\""
        ),
        "curl" => format!(
            "curl.exe --fail --silent --show-error '{root}/v1/models' -H 'Authorization: Bearer {token}'"
        ),
        _ => return Err(INVALID),
    })
}

fn clear_cooldown(a: &mut AiAccountEntry) -> Result<()> {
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

#[cfg(test)]
pub(super) fn seed_for_tests(state: &AppState, key: &str, token: &str) -> Result<String> {
    let a = account(
        state,
        &json!({"name":"QA","apiKey":key,"mode":"api_key","provider":"openai","modelFilter":"gpt-"}),
    )?;
    let id = a.id.clone();
    state.sync.ai.change(state, "quota_updated", |p| {
        p.accounts.push(a);
        p.token = token.to_owned();
        Ok(id)
    })
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metrics_batch_threshold_timer_and_shutdown() -> super::super::node::SyncResult<()> {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let state = AppState::init(root.clone(), root.clone())?;
        let id = seed_for_tests(&state, "quota-batch-fixture", "")?;
        let disk = || {
            let radar = Radar::default();
            radar.init(&state);
            radar.pool.lock().or_recover().usage.tokens
        };
        for _ in 1..METRIC_BATCH {
            record_tokens(&state, &id, 1);
        }
        assert_eq!(disk(), 0);
        record_tokens(&state, &id, 1);
        assert_eq!(disk(), u64::from(METRIC_BATCH));
        record_tokens(&state, &id, 2);
        let start = std::time::Instant::now();
        while state.sync.ai.pool.lock().or_recover().pending > 0
            && start.elapsed() < Duration::from_secs(6)
        {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(disk(), u64::from(METRIC_BATCH) + 2);
        record_tokens(&state, &id, 3);
        state.stop_and_flush();
        assert_eq!(disk(), u64::from(METRIC_BATCH) + 5);
        record_tokens(&state, &id, 4);
        assert_eq!(disk(), u64::from(METRIC_BATCH) + 9);
        drop(state);
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }
    fn fixture() -> AiAccountEntry {
        AiAccountEntry {
            model_filter: String::new(),
            usage: Usage::default(),
            retry_until: 0,
            generation: 0,
            recovery: false,
            id: "one".into(),
            name: "First".into(),
            provider: "openai".into(),
            mode: "api_key".into(),
            key: "test-fixture-credential".into(),
            base: "http://127.0.0.1".into(),
            group: "one".into(),
            profile: 0,
            uuid: String::new(),
            priority: 1,
            threshold: 20.,
            enabled: true,
            window: 18000,
            status: "ready".into(),
            remaining: Some(12.),
            balance: String::new(),
            reset: 0,
            cooldown: 0,
            checked: 0,
            error: String::new(),
        }
    }
    #[test]
    fn projected_request_and_sse_preserve_bytes() {
        let mut bytes = br#"{"model":"test","input":""#.to_vec();
        bytes.resize(8 * 1024 * 1024 - 2, b'x');
        bytes.extend_from_slice(b"\"}");
        assert_eq!(request_model(&bytes).unwrap(), "test");
        assert!(request_model(b"[]").is_err());
        assert_eq!(bytes.len(), 8 * 1024 * 1024);
        let frame=b"data: {\"choices\":[{\"delta\":{\"content\":\"sample\"}}],\"usage\":{\"total_tokens\":42}}\n\n";
        let loops = if std::env::var_os("LUMA_PERF_RUST").is_some() {
            30
        } else {
            1
        };
        let mut times = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
        for _ in 0..loops {
            let t = std::time::Instant::now();
            let old: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(old["model"], "test");
            times[0].push(t.elapsed().as_micros());
            drop(old);
            let t = std::time::Instant::now();
            assert_eq!(request_model(&bytes).unwrap(), "test");
            times[1].push(t.elapsed().as_micros());
            let mut before = TokenCounter::default();
            let t = std::time::Instant::now();
            for _ in 0..10000 {
                let parsed = serde_json::from_slice(&frame[5..]).unwrap();
                before.read(&parsed)
            }
            times[2].push(t.elapsed().as_micros());
            let t = std::time::Instant::now();
            let mut after = TokenCounter::default();
            for _ in 0..10000 {
                after.feed(frame);
            }
            times[3].push(t.elapsed().as_micros());
            assert_eq!((before.tokens(), after.tokens()), (42, 42));
        }
        for t in &mut times {
            t.sort_unstable()
        }
        println!(
            "PERF ai_us request_full,request_projection,sse_full,sse_projection p50={:?}",
            times.map(|t| t[(loops - 1) / 2])
        );
    }
    #[test]
    fn out_of_order_outcomes_respect_provider_deadlines() {
        let account = Mutex::new(fixture());
        let barrier = std::sync::Barrier::new(2);
        let now = now_ms();
        std::thread::scope(|s| {
            s.spawn(|| {
                let mut long = fixture();
                long.retry_until = now + 90000;
                long.cool(long.retry_until);
                AccountOutcome {
                    observed: &long,
                    probe: false,
                }
                .merge(&mut account.lock().unwrap());
                barrier.wait();
            });
            let mut short = fixture();
            short.retry_until = now + 10000;
            short.cool(short.retry_until);
            barrier.wait();
            let mut a = account.lock().unwrap();
            AccountOutcome {
                observed: &short,
                probe: false,
            }
            .merge(&mut a);
            AccountOutcome {
                observed: &fixture(),
                probe: true,
            }
            .merge(&mut a);
            assert_eq!(a.retry_until, now + 90000);
            assert_eq!(a.cooldown, now + 90000);
            for (status, expected) in [(402, "exhausted"), (401, "error")] {
                let mut failed = fixture();
                failure(&mut failed, status, &Default::default(), &Value::Null);
                AccountOutcome {
                    observed: &failed,
                    probe: false,
                }
                .merge(&mut a);
                AccountOutcome {
                    observed: &short,
                    probe: false,
                }
                .merge(&mut a);
                assert_eq!(a.status, expected);
                assert_eq!(a.retry_until, now + 90000);
            }
        });
        let r = Radar::default();
        let lease = r.claim("one").unwrap();
        assert!(r.claim("one").is_none());
        assert!(r.claim("two").is_some());
        drop(lease);
        assert!(r.claim("one").is_some());
    }
    #[test]
    fn multiline_sse_utf8_cancellation_and_midnight() -> super::super::node::SyncResult<()> {
        let event = "data: {\"text\":\"你好\",\r\ndata: \"usage\":{\"total_tokens\":42}}\r\n\r\n"
            .as_bytes();
        for boundary in 0..=event.len() {
            let mut meter = TokenCounter::default();
            meter.feed(&event[..boundary]);
            meter.feed(&event[boundary..]);
            assert_eq!(meter.tokens(), 42);
            assert_eq!(meter.feed(event), 0);
        }
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let state = AppState::init(root.clone(), root.clone())?;
        let id = seed_for_tests(&state, "day-boundary-fixture", "")?;
        {
            let mut m = RequestMeter::new(state.clone(), id.clone(), false);
            m.started_day -= 1;
            m.phase = Phase::Streaming;
            m.usage.feed(event);
        }
        {
            let mut m = RequestMeter::new(state.clone(), id, false);
            m.finish(true);
        }
        let pool = state.sync.ai.pool.lock().unwrap();
        let prev = pool.usage.previous.as_ref().unwrap();
        assert_eq!((prev.interrupted, prev.tokens), (1, 42));
        assert_eq!(
            (
                pool.usage.tokens,
                pool.usage.completed,
                pool.usage.unreported
            ),
            (0, 1, 1)
        );
        drop(pool);
        drop(state);
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }
    #[test]
    fn independent_groups_protocol_and_selection() {
        let mut one = fixture();
        let mut second = one.clone();
        second.id = "two".into();
        second.priority = 2;
        second.remaining = Some(86.);
        let mut third = one.clone();
        third.group = "other".into();
        third.priority = 0;
        let mut anthropic = one.clone();
        anthropic.provider = "anthropic".into();
        let mut p = Pool::default();
        p.accounts = vec![second, one.clone(), third, anthropic];
        p.active = one.id.clone();
        let path = "/v1/chat/completions";
        let list = choices(&mut p, path, None);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, "one");
        assert_eq!(choices(&mut p, "/v1/messages", None).len(), 1);
        p.strategy = "highest_quota".into();
        assert_eq!(choices(&mut p, path, None)[0].id, "two");
        p.strategy = "round_robin".into();
        assert_eq!(choices(&mut p, path, None)[0].id, "one");
        assert_eq!(choices(&mut p, path, None)[0].id, "two");
        one.cool(now_ms() - 1);
        assert!(one.revive());
        assert!(one.ready());
        assert_eq!(one.cooldown, 0);
    }
    #[test]
    fn provider_failure_reset_and_mask() {
        let mut a = fixture();
        assert!(!a.masked().contains(&a.key));
        let mut h = reqwest::header::HeaderMap::new();
        h.insert("retry-after", "34".parse().unwrap());
        let before = now_ms();
        assert!(failure(&mut a, 429, &h, &json!({})).is_some());
        assert!(a.cooldown >= before + 34000);
        assert!(!a.ready());
        assert!(!a.revive());
        assert!(failure(&mut a, 402, &h, &Value::Null).is_some());
        assert_eq!(a.status, "exhausted");
        assert!(failure(&mut a, 401, &h, &Value::Null).is_some());
        assert_eq!(a.status, "error");
        for code in ["insufficient_quota", "rate_limit_exceeded"] {
            assert!(failure(&mut a, 400, &h, &json!({"error":{"code":code}})).is_some())
        }
        let expected = chrono::DateTime::parse_from_rfc3339("2035-12-25T00:00:00Z")
            .unwrap()
            .timestamp_millis();
        assert_eq!(until("2035-12-25T00:00:00Z"), Some(expected));
        assert!(until("1m2s30ms").unwrap() >= before + 62030);
        let mut a = fixture();
        a.provider = "anthropic".into();
        h.insert(
            "anthropic-ratelimit-requests-remaining",
            "5".parse().unwrap(),
        );
        h.insert("anthropic-ratelimit-requests-limit", "100".parse().unwrap());
        h.insert(
            "anthropic-ratelimit-requests-reset",
            "2035-12-25T00:00:00Z".parse().unwrap(),
        );
        rate(&mut a, &h);
        assert_eq!(a.status, "low");
        assert_eq!(a.remaining, Some(5.));
        assert_eq!(a.reset, expected);
    }
    #[tokio::test]
    async fn provider_fixtures() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        for (provider, replies, expected) in [
            (
                "openrouter",
                vec![
                    ("/api/v1/key", 404, "{}"),
                    (
                        "/api/v1/auth/key",
                        200,
                        r#"{"data":{"limit_remaining":16.5,"limit":20}}"#,
                    ),
                ],
                "16.50",
            ),
            (
                "openrouter",
                vec![(
                    "/api/v1/key",
                    200,
                    r#"{"data":{"limit_remaining":null,"limit":null,"usage":15}}"#,
                )],
                "15.00",
            ),
            (
                "deepseek",
                vec![(
                    "/user/balance",
                    200,
                    r#"{"balance_infos":[{"currency":"CNY","total_balance":"2.50"}]}"#,
                )],
                "CNY 2.50",
            ),
            (
                "new_api",
                vec![
                    (
                        "/v1/dashboard/billing/subscription",
                        200,
                        r#"{"hard_limit_usd":15}"#,
                    ),
                    (
                        "/v1/dashboard/billing/usage?",
                        200,
                        r#"{"total_usage":275}"#,
                    ),
                ],
                "12.25",
            ),
            (
                "gemini",
                vec![("/v1beta/models", 200, r#"{"models":[]}"#)],
                "未提供额度",
            ),
            (
                "siliconflow",
                vec![("/v1/models", 200, r#"{"data":[]}"#)],
                "未提供额度",
            ),
        ] {
            let server = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
            let mut a = fixture();
            a.provider = provider.into();
            a.base = format!("http://{}", server.local_addr().unwrap());
            let handler = tokio::spawn(async move {
                for (path, code, body) in replies {
                    let (mut c, _) = server.accept().await.unwrap();
                    let mut b = [0u8; 4096];
                    let n = c.read(&mut b).await.unwrap();
                    let req = String::from_utf8_lossy(&b[..n]);
                    assert!(req.starts_with(&format!("GET {path}")));
                    let reply = format!(
                        "HTTP/1.1 {code} OK\r\nContent-Length: {}\r\nConnection: close\r\nContent-Type: application/json\r\n\r\n{body}",
                        body.len()
                    );
                    c.write_all(reply.as_bytes()).await.unwrap();
                }
            });
            probe(&client().unwrap(), &mut a).await.unwrap();
            handler.await.unwrap();
            assert!(a.balance.contains(expected));
            assert!(a.ready());
            if expected == "16.50" {
                assert_eq!(a.remaining, Some(82.5))
            }
            if expected == "15.00" {
                assert_eq!(a.remaining, None)
            }
        }
    }
    #[tokio::test]
    async fn reject_local_urls() {
        for raw in [
            "javascript:alert(0)",
            "http://127.1/",
            "http://[::1]",
            "http://169.254.169.254",
            "https://user:pass@example.com/",
            "file:///tmp/x",
            "http://10.0.0.1/",
            "http://localhost/",
        ] {
            assert!(crate::sync::rpc::public_url(raw).await.is_none());
        }
    }

    #[test]
    fn usage_frames_and_local_day_rollover() {
        let mut m = TokenCounter::default();
        assert_eq!(
            m.feed(b"data: {\"message\":{\"usage\":{\"input_tokens\":7}}}\r\n"),
            7
        );
        assert_eq!(m.feed(b"data: {\"usage\":{\"output_"), 0);
        assert_eq!(m.feed(b"tokens\":5}}\n"), 5);
        assert_eq!(m.feed(b"data: {\"usage\":{\"output_tokens\":5}}\n"), 0);
        assert_eq!(
            m.feed(b"data: {\"response\":{\"usage\":{\"total_tokens\":12}}}\n"),
            0
        );
        assert_eq!(m.tokens(), 12);
        let mut chat = TokenCounter::default();
        chat.read(&json!({"usage":{"prompt_tokens":8,"completion_tokens":12}}));
        assert_eq!(chat.tokens(), 20);
        let mut p = Pool::default();
        p.accounts = vec![fixture()];
        p.rollover();
        p.usage.requests = 7;
        p.usage.failovers = 1;
        p.usage.tokens = 500;
        p.accounts[0].usage.tokens = 500;
        p.accounts[0].usage.requests = 2;
        p.accounts[0].usage.latency_sum = 31;
        assert_eq!(p.accounts[0].usage.average(), 15);
        p.rollover();
        assert_eq!(p.usage.tokens, 500);
        p.usage.day -= 1;
        p.accounts[0].usage.day -= 1;
        p.rollover();
        assert_eq!(
            p.usage.tokens + p.usage.requests + p.usage.failovers + p.accounts[0].usage.tokens,
            0
        );
    }
    #[test]
    fn model_prefix_before_strategy_and_provider_retry() {
        let mut first = fixture();
        first.model_filter = clean_filter("gpt-, o3-,gpt-").unwrap();
        assert_eq!(first.model_filter, "gpt-,o3-");
        let mut next = first.clone();
        next.id = "second".into();
        next.model_filter = "deepseek-".into();
        let mut p = Pool::default();
        p.accounts = vec![first, next];
        for strategy in ["priority", "round_robin", "highest_quota"] {
            p.strategy = strategy.into();
            let list = choices(&mut p, "/v1/chat/completions", Some("deepseek-chat"));
            assert_eq!(list.len(), 1);
            assert_eq!(list[0].id, "second");
            assert!(choices(&mut p, "/v1/chat/completions", Some("other")).is_empty());
        }
        p.accounts[1].retry_until = now_ms() + 5000;
        assert!(choices(&mut p, "/v1/chat/completions", Some("deepseek-chat")).is_empty());
        assert!(clean_filter("sk-hidden-key").is_err());
    }
    #[test]
    fn local_guide_only_escapes_shell_and_keeps_token_out_of_toml() {
        let secret = "fixture'only;$(literal)";
        let conf = guide("codex", 17892, secret).unwrap();
        assert!(
            conf.contains("wire_api = \"responses\"")
                && conf.contains("env_key = \"OPENAI_API_KEY\"")
                && !conf.contains(secret)
        );
        assert!(
            guide("openai", 17892, secret)
                .unwrap()
                .contains("fixture''only;$(literal)")
        );
        assert!(
            guide("curl", 17892, secret)
                .unwrap()
                .contains("http://127.0.0.1:17892/v1/models")
        );
        assert!(!guide("anthropic", 17892, secret).unwrap().contains("/v1"));
    }
    #[tokio::test]
    async fn pool_dpapi_usage_and_clear_cooldown_are_persistent()
    -> super::super::node::SyncResult<()> {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let state = AppState::init(root.clone(), root.clone())?;
        let id = seed_for_tests(&state, "demo-random-key-0001", "")?;
        record_attempt(&state, &id, false, std::time::Instant::now());
        record_tokens(&state, &id, 55);
        state.sync.ai.change(&state, "quota_updated", |p| {
            let a = &mut p.accounts[0];
            a.cool(now_ms() + 60_000);
            clear_cooldown(a)?;
            assert!(a.ready());
            a.retry_until = now_ms() + 90_000;
            a.cool(a.retry_until);
            clear_cooldown(a)?;
            assert_eq!(a.status, "ready");
            assert!(!a.ready());
            Ok(())
        })?;
        let stored = std::fs::read_to_string(root.join(STORE))?;
        assert!(!stored.contains("demo-random-key-0001"));
        let fresh = Radar::default();
        fresh.init(&state);
        let v = fresh.view(&state, false);
        assert_eq!(v["todayRequests"], 1);
        assert_eq!(v["accounts"][0]["todayTokens"], 55);
        assert_eq!(v["accounts"][0]["status"], "ready");
        drop(state);
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }
}
