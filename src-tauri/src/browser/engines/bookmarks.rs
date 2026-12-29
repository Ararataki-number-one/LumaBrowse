use crate::core::model::Profile;
use crate::core::vault::Result;
use serde_json::{Value, json};
use std::fs;

use std::path::Path;

fn chromium_filetime_us() -> String {
    let unix_secs = crate::core::model::now();
    let chrome_secs = unix_secs.saturating_add(11_644_473_600);
    format!("{}", chrome_secs.saturating_mul(1_000_000))
}

fn max_bookmark_node_id(node: &Value) -> u64 {
    let mut best = node
        .get("id")
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    if let Some(children) = node.get("children").and_then(Value::as_array) {
        for ch in children {
            best = best.max(max_bookmark_node_id(ch));
        }
    }
    best
}

/// Losslessly merges a profile's managed bookmarks into `<profile_dir>/Default/Bookmarks`
/// (preserving all user-created bookmarks inside Chromium) and enables `bookmark_bar.show_on_all_tabs`
/// in `<profile_dir>/Default/Preferences`.
pub fn sync_chromium_bookmarks(profile_dir: &Path, profile: &Profile) -> Result<()> {
    let items = profile.bookmarks_list();
    if items.is_empty() {
        return Ok(());
    }
    for name in ["Default/Bookmarks", "Default/Preferences"] {
        crate::core::paths::managed(profile_dir, Path::new(name))?;
    }
    let default_dir = profile_dir.join("Default");
    fs::create_dir_all(&default_dir)?;

    let bm_path = default_dir.join("Bookmarks");
    let ts = chromium_filetime_us();
    let mut doc: Value = fs::read(&bm_path)
        .ok()
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .filter(|v: &Value| v.get("roots").and_then(Value::as_object).is_some())
        .unwrap_or_else(|| {
            json!({
                "checksum": "",
                "roots": {
                    "bookmark_bar": {
                        "children": [],
                        "date_added": ts,
                        "date_last_used": "0",
                        "date_modified": ts,
                        "guid": "0bc5d13f-2cba-5d74-951f-3f233fe6c908",
                        "id": "1",
                        "name": "Bookmarks bar",
                        "type": "folder"
                    },
                    "other": {
                        "children": [],
                        "date_added": ts,
                        "date_last_used": "0",
                        "date_modified": "0",
                        "guid": "82b081ec-3dd3-529c-8475-ab6c344590dd",
                        "id": "2",
                        "name": "Other bookmarks",
                        "type": "folder"
                    },
                    "synced": {
                        "children": [],
                        "date_added": ts,
                        "date_last_used": "0",
                        "date_modified": "0",
                        "guid": "4cf2e351-0e85-532b-bb37-df045d8f8d0f",
                        "id": "3",
                        "name": "Mobile bookmarks",
                        "type": "folder"
                    }
                },
                "version": 1
            })
        });

    let mut next_id = 10u64;
    if let Some(roots) = doc.get("roots").and_then(Value::as_object) {
        for v in roots.values() {
            next_id = next_id.max(max_bookmark_node_id(v).saturating_add(1));
        }
    }

    if let Some(bar) = doc.pointer_mut("/roots/bookmark_bar") {
        if bar.get("children").and_then(Value::as_array).is_none() {
            bar["children"] = json!([]);
        }
        let children = bar["children"].as_array_mut().ok_or("无效的书签列表")?;
        let existing_urls: std::collections::HashSet<String> = children
            .iter()
            .filter_map(|c| c.get("url").and_then(Value::as_str).map(str::to_owned))
            .collect();

        for item in &items {
            if existing_urls.contains(&item.url) {
                continue;
            }
            let id_num = next_id;
            next_id += 1;
            let guid = format!("a1b2c3d4-0000-4000-8000-{id_num:012x}");
            children.push(json!({
                "date_added": ts,
                "date_last_used": "0",
                "guid": guid,
                "id": id_num.to_string(),
                "name": item.title,
                "type": "url",
                "url": item.url,
            }));
        }
        bar["date_modified"] = json!(ts);
    }
    // Clear stale MD5 checksum so Chromium accepts merged Bookmarks cleanly on boot
    doc["checksum"] = json!("");
    fs::write(&bm_path, serde_json::to_vec_pretty(&doc)?)?;

    // Ensure bookmark bar is shown on all tabs in Default/Preferences (preserving existing keys)
    let pref_path = default_dir.join("Preferences");
    let mut prefs: Value = fs::read(&pref_path)
        .ok()
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .filter(|v: &Value| v.is_object())
        .unwrap_or_else(|| json!({}));
    if let Some(obj) = prefs.as_object_mut() {
        let bar_entry = obj.entry("bookmark_bar").or_insert_with(|| json!({}));
        if !bar_entry.is_object() {
            *bar_entry = json!({});
        }
        if let Some(bar_obj) = bar_entry.as_object_mut() {
            bar_obj.insert("show_on_all_tabs".into(), json!(true));
        }
    }
    fs::write(&pref_path, serde_json::to_vec(&prefs)?)?;
    Ok(())
}
