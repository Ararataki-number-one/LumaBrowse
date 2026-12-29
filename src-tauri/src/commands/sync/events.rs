//! Forward state changes and sync engine events to the desktop webview.

use serde_json::{Value, json};
use std::sync::Arc;
use tauri::{AppHandle, Emitter};

pub(super) fn emit_sync_changed(app: &AppHandle, reason: &str) {
    let _ = app.emit("sync-state-changed", json!({ "reason": reason }));
}

/// Creates a `SyncEventEmitter` forwarding sync engine events to the Tauri `AppHandle`.
pub fn tauri_sync_emitter(app: AppHandle) -> crate::sync::emitter::SyncEventEmitter {
    Arc::new(move |event: &str, payload: Value| {
        let _ = app.emit(event, payload);
    })
}
