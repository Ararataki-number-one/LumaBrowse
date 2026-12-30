use crate::core::model::Profile;
use crate::core::vault::Result;
use crate::core::{paths::read_optional, storage::atomic_write};
use serde_json::{Value, json};
use std::fs;

use std::path::Path;

const MAX_FILE: usize = 32 * 1024 * 1024;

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
    let mut doc: Value = read_optional(&bm_path, MAX_FILE)?
        .map(|raw| serde_json::from_slice(&raw))
        .transpose()?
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

    let mut changed = false;
    {
        let bar = doc
            .pointer_mut("/roots/bookmark_bar")
            .filter(|v| v.is_object())
            .ok_or("无效的书签栏")?;
        let children = bar["children"].as_array_mut().ok_or("无效的书签列表")?;
        let mut existing_urls: std::collections::HashSet<String> = children
            .iter()
            .filter_map(|c| c.get("url").and_then(Value::as_str).map(str::to_owned))
            .collect();

        for item in &items {
            if !existing_urls.insert(item.url.clone()) {
                continue;
            }
            let id_num = next_id;
            next_id = next_id.checked_add(1).ok_or("书签编号不可用")?;
            let guid = uuid::Uuid::new_v4().to_string();
            children.push(json!({
                "date_added": ts,
                "date_last_used": "0",
                "guid": guid,
                "id": id_num.to_string(),
                "name": item.title,
                "type": "url",
                "url": item.url,
            }));
            changed = true;
        }
        bar["date_modified"] = json!(ts);
    }
    // Clear stale MD5 checksum so Chromium accepts merged Bookmarks cleanly on boot
    doc["checksum"] = json!("");

    // Ensure bookmark bar is shown on all tabs in Default/Preferences (preserving existing keys)
    let pref_path = default_dir.join("Preferences");
    let mut prefs: Value = read_optional(&pref_path, MAX_FILE)?
        .map(|raw| serde_json::from_slice(&raw))
        .transpose()?
        .unwrap_or_else(|| json!({}));
    let bar = prefs
        .as_object_mut()
        .ok_or("浏览器设置格式错误")?
        .entry("bookmark_bar")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or("书签栏设置格式错误")?;
    let update = bar.get("show_on_all_tabs") != Some(&Value::Bool(true));
    bar.insert("show_on_all_tabs".into(), json!(true));
    // Validate both sources before the first replacement. Leave unchanged
    // files byte-for-byte intact on subsequent launches.
    let bookmarks = changed
        .then(|| serde_json::to_vec_pretty(&doc))
        .transpose()?;
    let preferences = update.then(|| serde_json::to_vec(&prefs)).transpose()?;
    if bookmarks.as_ref().is_some_and(|b| b.len() > MAX_FILE)
        || preferences.as_ref().is_some_and(|b| b.len() > MAX_FILE)
    {
        return Err("书签或设置文件过大".into());
    }
    if let Some(bytes) = bookmarks {
        atomic_write(&bm_path, &bytes)?;
    }
    if let Some(bytes) = preferences {
        atomic_write(&pref_path, &bytes)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bookmark_merge_never_overwrites_invalid_data_and_repeated_launch_is_a_noop() -> Result<()> {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let dir = root.join("Default");
        fs::create_dir_all(&dir)?;
        let file = dir.join("Bookmarks");
        let prefs = dir.join("Preferences");
        let mut p = Profile::default();
        p.set_bookmarks(vec![crate::core::model::BookmarkItem {
            title: "example".into(),
            url: "https://fixture.invalid/".into(),
        }])?;
        for invalid in [
            "{",
            r#"{"roots":{"bookmark_bar":3}}"#,
            r#"{"roots":{"bookmark_bar":{"id":"18446744073709551615","children":[]}}}"#,
        ] {
            fs::write(&file, invalid)?;
            assert!(sync_chromium_bookmarks(&root, &p).is_err());
            assert_eq!(fs::read_to_string(&file)?, invalid);
        }
        fs::remove_file(&file)?;
        fs::write(&prefs, b"{")?;
        assert!(sync_chromium_bookmarks(&root, &p).is_err());
        assert!(!file.exists());
        assert_eq!(fs::read(&prefs)?, b"{");
        fs::write(&prefs, r#"{"unrelated":123}"#)?;
        sync_chromium_bookmarks(&root, &p)?;
        let original = fs::read(&file)?;
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(&prefs)?)?["unrelated"],
            123
        );
        sync_chromium_bookmarks(&root, &p)?;
        assert_eq!(fs::read(&file)?, original);
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
