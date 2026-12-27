use std::sync::Arc;

/// Transport-agnostic UI event callback so `crate::sync` stays decoupled from `tauri::AppHandle`.
pub type SyncEventEmitter = Arc<dyn Fn(&str, serde_json::Value) + Send + Sync>;
