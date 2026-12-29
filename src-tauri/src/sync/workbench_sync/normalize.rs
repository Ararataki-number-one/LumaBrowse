use super::types::{CONFLICT_SUFFIX, SyncedMemo, SyncedMemoCheckItem};
use crate::core::model::label;
use crate::network::address::valid;
use serde_json::{Value, json};

/// Renders a `SyncedMemo` into the desktop `sticky-note` widget's `noteContent` string
/// while preserving checklist items visually.
pub fn render_memo_to_note_content(memo: &SyncedMemo) -> String {
    let body = memo.content.trim_end();
    if memo.items.is_empty() {
        return body.to_owned();
    }
    let mut lines = Vec::with_capacity(memo.items.len() + 1);
    if !body.is_empty() {
        lines.push(body.to_owned());
    }
    for item in &memo.items {
        let mark = if item.done { "☑" } else { "☐" };
        lines.push(format!("{mark} {}", item.text.trim()));
    }
    lines.join("\n")
}

pub(super) fn tone_to_accent_hex(tone: &str) -> String {
    match tone.trim().to_ascii_lowercase().as_str() {
        "cobalt" => "#2563EB",
        "emerald" => "#059669",
        "amber" => "#D97706",
        "violet" => "#7C3AED",
        "rose" => "#E11D48",
        _ => "#6366F1",
    }
    .to_owned()
}

pub(super) fn accent_hex_to_tone(hex: &str) -> &'static str {
    let clean = hex.trim().trim_start_matches('#').to_ascii_lowercase();
    if clean.len() == 6
        && let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&clean[0..2], 16),
            u8::from_str_radix(&clean[2..4], 16),
            u8::from_str_radix(&clean[4..6], 16),
        )
    {
        if g > r && g >= b {
            return "emerald";
        }
        if r > 200 && g > 120 && b < 90 {
            return "amber";
        }
        if r > 180 && b > 60 && g < 100 {
            return "rose";
        }
        if b > 180 && r > 90 && g < 120 {
            return "violet";
        }
        if b > r && b > g {
            return "cobalt";
        }
    }
    "violet"
}

pub(super) fn normalize_tool_icon(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "video" | "download" | "cloud" | "sparkles" | "globe" | "wrench" | "terminal"
        | "blocks" => raw.trim().to_ascii_lowercase(),
        _ => "sparkles".into(),
    }
}

pub(super) fn make_conflict_memo_title(base: &str) -> String {
    let clean = base.trim();
    let fallback = if clean.is_empty() { "便签" } else { clean };
    if fallback.ends_with(CONFLICT_SUFFIX) {
        return fallback.chars().take(60).collect();
    }
    let suffix_chars = CONFLICT_SUFFIX.chars().count();
    let max_prefix = 60usize.saturating_sub(suffix_chars);
    let prefix: String = fallback.chars().take(max_prefix).collect();
    format!("{prefix}{CONFLICT_SUFFIX}")
}

pub(super) fn sanitize_id(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() || s.len() > 128 || s.chars().any(char::is_control) {
        return None;
    }
    Some(s.to_owned())
}

pub(super) fn sanitize_memo_items(items: Vec<SyncedMemoCheckItem>) -> Vec<SyncedMemoCheckItem> {
    items
        .into_iter()
        .take(200)
        .filter_map(|mut it| {
            let text = label(&it.text, 240, false).ok()?;
            if text.is_empty() {
                return None;
            }
            if it.id.trim().is_empty() {
                it.id = uuid::Uuid::new_v4().to_string();
            } else {
                it.id = it.id.trim().chars().take(64).collect();
            }
            it.text = text;
            Some(it)
        })
        .collect()
}

pub(super) fn memo_has_body(m: &SyncedMemo) -> bool {
    !m.content.trim().is_empty() || !m.items.is_empty()
}

pub(super) fn memo_body_differs(a: &SyncedMemo, b: &SyncedMemo) -> bool {
    a.content.trim() != b.content.trim() || a.items != b.items
}

pub(super) fn is_valid_bookmark_url(url: &str) -> bool {
    let u = url.trim();
    !u.is_empty() && (valid(u) || u.starts_with("magnet:?") || u.starts_with("ed2k://"))
}

pub(super) fn ensure_canvas_layout_object(layout: &mut Value) {
    let valid_boards = layout
        .as_object()
        .and_then(|o| o.get("boards"))
        .and_then(Value::as_array)
        .is_some_and(|arr| !arr.is_empty());
    if !valid_boards {
        *layout = json!({
            "version": 1,
            "activeBoardId": "board-main",
            "boards": [
                {
                    "id": "board-main",
                    "name": "主桌面",
                    "wallpaper": "dots",
                    "widgets": []
                }
            ]
        });
    }
}
