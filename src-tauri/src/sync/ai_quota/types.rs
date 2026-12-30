use crate::sync::emitter::SyncEventEmitter;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use std::sync::Arc;
use std::sync::Mutex;
use zeroize::Zeroize;

pub(super) type Result<T> = std::result::Result<T, &'static str>;
pub(super) const STORE: &str = "quota_pool.dpapi";
pub(super) const STORE_LIMIT: usize = 32 * 1024 * 1024;
pub(super) const INVALID: &str = "账号配置无效";
pub(super) const IO: &str = "无法安全存取账号池";
pub(super) const NETWORK: &str = "服务暂时不可用";

/// Public quota dashboard. Never serialize Pool or the original account
/// entries here: they own upstream credentials and the local gateway token.
#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RadarView {
    pub today_requests: u64,
    pub today_failovers: u64,
    pub today_tokens: u64,
    pub gateway_running: bool,
    pub gateway_port: u16,
    pub strategy: String,
    pub active_account_id: String,
    #[serde(default)]
    pub updated_at_ms: i64,
    pub accounts: Vec<Value>,
    pub recent_switches: Vec<Value>,
}

#[derive(Default)]
pub struct Radar {
    pub(super) probe_client: std::sync::OnceLock<reqwest::Client>,
    pub(super) recovering: Mutex<std::collections::HashSet<String>>,
    pub(in crate::sync) pool: Arc<crate::core::transaction::Staged<Pool>>,
    pub(super) listener: Mutex<Option<tokio::task::JoinHandle<()>>>,
    pub(super) manage: tokio::sync::Mutex<()>,
    pub(super) probing: tokio::sync::Mutex<()>,
    pub(super) emit: Mutex<Option<SyncEventEmitter>>,
}
#[derive(Serialize, Deserialize, Clone)]
pub(in crate::sync) struct Pool {
    #[serde(skip)]
    pub(super) storage_unavailable: bool,
    #[serde(skip)]
    pub(super) pending: u32,
    #[serde(skip)]
    pub(super) scheduled: bool,
    #[serde(skip)]
    pub(super) exiting: bool,
    #[serde(default)]
    pub(super) usage: Usage,
    pub(super) accounts: Vec<AiAccountEntry>,
    pub(super) active: String,
    pub(super) strategy: String,
    pub(super) token: String,
    pub(super) port: u16,
    pub(super) updated: i64,
    pub(super) recent: Vec<Value>,
    #[serde(skip)]
    pub(super) cursor: usize,
}
impl Default for Pool {
    fn default() -> Self {
        Self {
            storage_unavailable: false,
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
pub(super) struct AiAccountEntry {
    #[serde(default)]
    pub(super) avg_latency_ms: u32,
    #[serde(default)]
    pub(super) consecutive_errors: u32,
    #[serde(skip)]
    pub(super) generation: u64,
    #[serde(default)]
    pub(super) recovery: bool,
    #[serde(default, rename = "modelFilter")]
    pub(super) model_filter: String,
    #[serde(default)]
    pub(super) usage: Usage,
    #[serde(default)]
    pub(super) retry_until: i64,
    pub(super) id: String,
    pub(super) name: String,
    pub(super) provider: String,
    pub(super) mode: String,
    pub(super) key: String,
    pub(super) base: String,
    pub(super) group: String,
    pub(super) profile: u32,
    pub(super) uuid: String,
    pub(super) priority: u32,
    pub(super) threshold: f64,
    pub(super) enabled: bool,
    pub(super) window: u64,
    pub(super) status: String,
    pub(super) remaining: Option<f64>,
    pub(super) balance: String,
    pub(super) reset: i64,
    pub(super) cooldown: i64,
    pub(super) checked: i64,
    pub(super) error: String,
}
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

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Usage {
    pub(super) completed: u64,
    pub(super) interrupted: u64,
    pub(super) unreported: u64,
    pub(super) previous: Option<Box<Usage>>,
    pub(super) day: i32,
    pub(super) requests: u64,
    pub(super) failovers: u64,
    pub(super) tokens: u64,
    pub(super) latency_sum: u64,
}
