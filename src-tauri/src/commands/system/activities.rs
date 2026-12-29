//! Activity history, privacy filtering and JSON or CSV export.

use crate::commands::err;
use crate::core::{
    RecoverLock,
    context::AppState,
    model::{ActivityEntry, now},
};
use serde::Serialize;
use std::{
    fs,
    sync::{Arc, atomic::Ordering},
};
use tauri::State;

#[tauri::command]
pub fn list_activities(state: State<'_, Arc<AppState>>) -> Vec<ActivityEntry> {
    state.activities.lock().or_recover().clone()
}

#[tauri::command]
pub fn clear_activities(state: State<'_, Arc<AppState>>) {
    state.activities.lock().or_recover().clear();
    state.unread_activities.store(0, Ordering::Relaxed);
}

#[tauri::command]
pub fn mark_activities_read(state: State<'_, Arc<AppState>>) {
    state.unread_activities.store(0, Ordering::Relaxed);
}

pub(super) fn redact_log_field(raw: &str) -> String {
    let mut out = raw.to_owned();
    // Redact any accidental DPAPI blob
    while let Some(pos) = out.find("dpapi:v1:") {
        let end = out[pos..]
            .find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == ',')
            .map(|o| pos + o)
            .unwrap_or(out.len());
        out.replace_range(pos..end, "[REDACTED_DPAPI]");
    }
    // Redact all Bearer tokens on the line via advancing cursor
    let mut bearer_from = 0;
    while let Some(rel) = out[bearer_from..].find("Bearer ") {
        let tok_start = bearer_from + rel + 7;
        let end = out[tok_start..]
            .find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == ',')
            .map(|o| tok_start + o)
            .unwrap_or(out.len());
        out.replace_range(tok_start..end, "[REDACTED]");
        bearer_from = tok_start + "[REDACTED]".len();
    }
    // Redact scheme://user:pass@host credential segments
    for scheme in ["http://", "https://", "socks5://", "socks4://"] {
        let mut search_from = 0;
        while let Some(rel) = out[search_from..].find(scheme) {
            let start = search_from + rel + scheme.len();
            let rest = &out[start..];
            let stop = rest
                .find(|c: char| c.is_whitespace() || c == '/' || c == '"' || c == '\'')
                .unwrap_or(rest.len());
            if let Some(at_pos) = rest[..stop].find('@') {
                out.replace_range(start..start + at_pos, "***:***");
                search_from = start + 8;
            } else {
                search_from = start + stop;
            }
        }
    }
    out
}

pub(super) fn csv_escape(field: &str) -> std::borrow::Cow<'_, str> {
    if field.contains([',', '"', '\n', '\r']) {
        std::borrow::Cow::Owned(format!("\"{}\"", field.replace('"', "\"\"")))
    } else {
        std::borrow::Cow::Borrowed(field)
    }
}

pub(super) fn activity_json(
    entries: &[ActivityEntry],
    exported_at: u64,
) -> serde_json::Result<String> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Export<'a> {
        count: usize,
        entries: &'a [ActivityEntry],
        exported_at: u64,
        format: &'static str,
        sanitized: bool,
    }
    serde_json::to_string_pretty(&Export {
        count: entries.len(),
        entries,
        exported_at,
        format: "LumaBrowse/activity-log-v1",
        sanitized: true,
    })
}

#[tauri::command]
pub async fn export_activity_logs(
    state: State<'_, Arc<AppState>>,
    format: String,
    dest_path: Option<String>,
) -> Result<String, String> {
    let state = state.inner().clone();
    tokio::task::spawn_blocking(move || {
        let entries: Vec<ActivityEntry> = state
            .activities
            .lock()
            .or_recover()
            .iter()
            .map(|a| ActivityEntry {
                id: a.id,
                at: a.at,
                level: a.level.clone(),
                message: redact_log_field(&a.message),
                detail: redact_log_field(&a.detail),
            })
            .collect();

        let output = if format.eq_ignore_ascii_case("csv") {
            use std::fmt::Write as _;
            let mut csv = String::from("\u{feff}id,timestamp,level,message,detail\n");
            for e in &entries {
                writeln!(
                    csv,
                    "{},{},{},{},{}",
                    e.id,
                    e.at,
                    csv_escape(&e.level),
                    csv_escape(&e.message),
                    csv_escape(&e.detail)
                )
                .map_err(err)?;
            }
            csv
        } else {
            activity_json(&entries, now()).map_err(err)?
        };

        if let Some(dest) = dest_path.filter(|s| !s.trim().is_empty()) {
            fs::write(&dest, &output).map_err(err)?;
        }
        Ok(output)
    })
    .await
    .map_err(err)?
}
