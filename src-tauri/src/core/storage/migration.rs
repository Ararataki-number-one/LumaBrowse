use crate::accounts::PlatformAccount;
use crate::browser::fingerprint::FingerprintConfig;
use crate::core::model::{Library, Profile, ProfileConfig, Route, normalize_runtime, now};
use crate::core::vault;
use crate::core::vault::Result;
use crate::extensions::hub::ExtensionEntry;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub fn default_v12_profiles_path() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    let p = PathBuf::from(base).join("LumaBrowse").join("profiles.json");
    p.is_file().then_some(p)
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MigrationReport {
    pub source_path: String,
    pub imported_profiles: usize,
    pub imported_routes: usize,
    pub imported_accounts: usize,
    pub imported_extensions: usize,
    pub imported_projects: usize,
    pub migrated_webview2_count: usize,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct V12Route {
    name: String,
    address: String,
    note: String,
    group: String,
    created: u64,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct V12Account {
    id: String,
    profile_id: u32,
    platform: String,
    url: String,
    username: String,
    password: String,
    totp_secret: String,
    note: String,
    updated: u64,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct V12Extension {
    id: String,
    name: String,
    version: String,
    description: String,
    path: String,
    group: String,
    source: String,
    added: u64,
}

/// Losslessly imports a v1.2 `profiles.json` file (including DPAPI-encrypted proxy/account credentials)
/// into the active v2 `Library`, mapping legacy `webview2` -> `chromium` and `camoufox` -> `camoucat`.
pub fn import_v12_into_library(lib: &mut Library, source_path: &Path) -> Result<MigrationReport> {
    if !source_path.is_file() {
        return Err(format!("未找到 v1.2 配置文件：{}", source_path.display()).into());
    }
    let bytes = zeroize::Zeroizing::new(
        crate::core::paths::read_optional(source_path, 32 * 1024 * 1024)?
            .ok_or("找不到待迁移的文件")?,
    );
    let raw: Value = serde_json::from_slice(&bytes).map_err(|_| "无法解析 v1.2 profiles.json")?;
    drop(bytes);
    if !raw.is_object()
        || !["groups", "profiles", "routes", "accounts", "extensions"]
            .iter()
            .any(|k| raw[*k].is_array())
    {
        return Err("未找到 v1.2 数据列表".into());
    }
    for key in ["groups", "profiles", "routes", "accounts", "extensions"] {
        if let Some(items) = raw.get(key)
            && !items.is_null()
            && !items.is_array()
        {
            return Err("v1.2 列表格式错误".into());
        }
    }

    let mut report = MigrationReport {
        source_path: source_path.display().to_string(),
        imported_profiles: 0,
        imported_routes: 0,
        imported_accounts: 0,
        imported_extensions: 0,
        imported_projects: 0,
        migrated_webview2_count: 0,
    };

    let mut id_map: BTreeMap<u32, u32> = BTreeMap::new();

    if let Some(groups) = raw["groups"].as_array() {
        for g in groups.iter().filter_map(Value::as_str) {
            if !g.is_empty() && !lib.groups.iter().any(|x| x == g) {
                lib.groups.push(g.to_owned());
                report.imported_projects += 1;
            }
        }
    }

    if let Some(profiles) = raw["profiles"].as_array() {
        let ids = lib.next_profile_ids(profiles.len())?;
        for (new_id, item) in ids.clone().zip(profiles) {
            if !item.is_object() {
                return Err("v1.2 窗口格式无效".into());
            }
            let old_id = match item.get("id") {
                Some(value) => u32::try_from(value.as_u64().ok_or("v1.2 窗口编号无效")?)?,
                None => 0,
            };
            let raw_runtime = item["runtime"].as_str().unwrap_or("webview2");
            if raw_runtime == "webview2" {
                report.migrated_webview2_count += 1;
            }
            let proxy_plain =
                vault::unprotect_proxy_if_secret(item["proxy"].as_str().unwrap_or_default())
                    .map_err(|_| "无法读取旧版代理凭据，未完成迁移")?;

            let fp = parse_v12_fingerprint(&item["fingerprint"])?;
            let mut cfg = ProfileConfig {
                fingerprint: fp,
                runtime: normalize_runtime(raw_runtime),
                runtime_version: item["runtime_version"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
                extension_ids: str_vec(&item["extension_ids"]),
                extensions: str_vec(&item["extensions"]),
                bridge_always: item["bridge_always"].as_bool().unwrap_or(true),
                name: item["name"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("导入窗口")
                    .to_owned(),
                group: item["group"].as_str().unwrap_or_default().to_owned(),
                note: item["note"].as_str().unwrap_or_default().to_owned(),
                tags: str_vec(&item["tags"]),
                home: item["home"].as_str().unwrap_or_default().to_owned(),
                pages: str_vec(&item["pages"]),
                proxy: proxy_plain,
                engine: item["engine"].as_str().unwrap_or("google").to_owned(),
                restore: item["restore"].as_bool().unwrap_or(false),
                mute: item["mute"].as_bool().unwrap_or(false),
                restricted: item["restricted"].as_bool().unwrap_or(false),
                block_images: item["block_images"].as_bool().unwrap_or(false),
                block_media: item["block_media"].as_bool().unwrap_or(false),
                zoom: item["zoom"].as_u64().unwrap_or(100).clamp(50, 200) as u16,
                width: item["width"].as_u64().unwrap_or(1280).clamp(720, 3840) as u32,
                height: item["height"].as_u64().unwrap_or(840).clamp(420, 2160) as u32,
                theme: item["theme"].as_str().unwrap_or("system").to_owned(),
                placement: item["placement"].as_str().unwrap_or("default").to_owned(),
                network_rules: Default::default(),
            };
            cfg.normalize()?;
            if old_id > 0 && id_map.insert(old_id, new_id).is_some() {
                return Err("旧版窗口编号重复，请先检查源文件".into());
            }
            let mut bookmark_titles = BTreeMap::new();
            if let Some(obj) = item["bookmark_titles"].as_object() {
                for (k, v) in obj {
                    if let Some(s) = v.as_str() {
                        bookmark_titles.insert(k.clone(), s.to_owned());
                    }
                }
            }
            lib.ensure_group(&cfg.group.clone());
            lib.profiles.push(Profile {
                id: new_id,
                config: cfg,
                archived: item["archived"].as_bool().unwrap_or(false),
                pinned: item["pinned"].as_bool().unwrap_or(false),
                bookmarks: str_vec(&item["bookmarks"]),
                bookmark_titles,
                last_used: item["last_used"].as_u64().unwrap_or(0),
                last_tabs: str_vec(&item["last_tabs"]),
                active_tab: item["active_tab"].as_u64().unwrap_or(0) as usize,
                favorite: item["favorite"].as_bool().unwrap_or(false),
                color: item["color"].as_u64().unwrap_or(0).min(7) as u8,
                created: item["created"].as_u64().unwrap_or_else(now),
                modified: item["modified"].as_u64().unwrap_or_else(now),
                trashed: item["trashed"].as_u64().unwrap_or(0),
                sync_uuid: crate::core::model::new_sync_uuid(),
                sync_revision: 1,
                ..Default::default()
            });
            report.imported_profiles += 1;
        }
        lib.next_id = ids.end;
    }

    if raw["routes"].is_array() {
        let routes = serde_json::from_value::<Vec<V12Route>>(raw["routes"].clone())
            .map_err(|_| "旧版代理记录格式错误")?;
        for r in routes {
            let addr =
                vault::unprotect_proxy_if_secret(&r.address).map_err(|_| "旧版代理凭据无法读取")?;
            crate::network::address::proxy_arg(&addr)?;
            if !addr.is_empty() && !lib.routes.iter().any(|x| x.address == addr) {
                lib.routes.push(Route {
                    id: Route::new_id(),
                    name: r.name,
                    address: addr,
                    note: r.note,
                    group: r.group,
                    created: if r.created > 0 { r.created } else { now() },
                    ..Default::default()
                });
                report.imported_routes += 1;
            }
        }
    }

    if raw["accounts"].is_array() {
        let accounts = serde_json::from_value::<Vec<V12Account>>(raw["accounts"].clone())
            .map_err(|_| "旧版账号记录格式错误")?;
        for a in accounts {
            let pw = vault::unprotect_string(&a.password).map_err(|_| "旧版账号凭据无法读取")?;
            let totp =
                vault::unprotect_string(&a.totp_secret).map_err(|_| "旧版账号凭据无法读取")?;
            let mut acc = PlatformAccount {
                id: String::new(),
                profile_id: id_map.get(&a.profile_id).copied().unwrap_or(0),
                platform: a.platform,
                url: a.url,
                username: a.username,
                password: pw,
                totp_secret: totp,
                note: a.note,
                updated: if a.updated > 0 { a.updated } else { now() },
                updated_ms: 0,
            };
            acc.normalize()?;
            lib.accounts.push(acc);
            report.imported_accounts += 1;
        }
    }

    if raw["extensions"].is_array() {
        let exts = serde_json::from_value::<Vec<V12Extension>>(raw["extensions"].clone())
            .map_err(|_| "旧版扩展记录格式错误")?;
        for e in exts {
            if !e.id.is_empty() && !lib.extensions.iter().any(|x| x.id == e.id) {
                lib.extensions.push(ExtensionEntry {
                    id: e.id,
                    name: e.name,
                    version: e.version,
                    description: e.description,
                    path: e.path,
                    group: e.group,
                    source: e.source,
                    added: e.added,
                });
                report.imported_extensions += 1;
            }
        }
    }

    Ok(report)
}

fn str_vec(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn parse_v12_fingerprint(v: &Value) -> Result<FingerprintConfig> {
    let mut fp = FingerprintConfig::default();
    let Some(obj) = v.as_object() else {
        return Ok(fp);
    };
    if let Some(b) = obj.get("enabled").and_then(Value::as_bool) {
        fp.enabled = b;
    }
    if let Some(s) = obj.get("seed").and_then(Value::as_u64) {
        fp.seed = s;
    }
    if let Some(s) = obj.get("os").and_then(Value::as_str) {
        fp.os = s.to_owned();
    }
    if let Some(s) = obj.get("os_version").and_then(Value::as_str) {
        fp.os_version = s.to_owned();
    }
    if let Some(s) = obj.get("browser_version").and_then(Value::as_str) {
        fp.browser_version = s.to_owned();
    }
    if let Some(s) = obj.get("user_agent_mode").and_then(Value::as_str) {
        fp.user_agent_mode = s.to_owned();
    }
    if let Some(s) = obj.get("user_agent").and_then(Value::as_str) {
        fp.user_agent = s.to_owned();
    }
    if let Some(s) = obj.get("platform").and_then(Value::as_str) {
        fp.platform = s.to_owned();
    }
    if let Some(s) = obj.get("language_mode").and_then(Value::as_str) {
        fp.language_mode = s.to_owned();
    }
    if let Some(a) = obj.get("languages") {
        let langs = str_vec(a);
        if !langs.is_empty() {
            fp.languages = langs;
        }
    }
    if let Some(s) = obj.get("timezone_mode").and_then(Value::as_str) {
        fp.timezone_mode = s.to_owned();
    }
    if let Some(s) = obj.get("timezone").and_then(Value::as_str) {
        fp.timezone = s.to_owned();
    }
    if let Some(s) = obj.get("geolocation_mode").and_then(Value::as_str) {
        fp.geolocation_mode = s.to_owned();
    }
    if let Some(n) = obj.get("geo_latitude").and_then(Value::as_f64) {
        fp.geo_latitude = n;
    }
    if let Some(n) = obj.get("geo_longitude").and_then(Value::as_f64) {
        fp.geo_longitude = n;
    }
    if let Some(n) = obj.get("geo_accuracy").and_then(Value::as_u64) {
        fp.geo_accuracy = n.try_into()?;
    }
    if let Some(s) = obj.get("webrtc").and_then(Value::as_str) {
        fp.webrtc = s.to_owned();
    }
    if let Some(s) = obj.get("webrtc_public_ip").and_then(Value::as_str) {
        fp.webrtc_public_ip = s.to_owned();
    }
    if let Some(s) = obj.get("webrtc_local_ip").and_then(Value::as_str) {
        fp.webrtc_local_ip = s.to_owned();
    }
    if let Some(s) = obj.get("screen_mode").and_then(Value::as_str) {
        fp.screen_mode = s.to_owned();
    }
    if let Some(n) = obj.get("screen_width").and_then(Value::as_u64) {
        fp.screen_width = n.try_into()?;
    }
    if let Some(n) = obj.get("screen_height").and_then(Value::as_u64) {
        fp.screen_height = n.try_into()?;
    }
    if let Some(n) = obj.get("color_depth").and_then(Value::as_u64) {
        fp.color_depth = n.try_into()?;
    }
    if let Some(n) = obj.get("device_pixel_ratio").and_then(Value::as_f64) {
        fp.device_pixel_ratio = n;
    }
    if let Some(n) = obj.get("cpu_cores").and_then(Value::as_u64) {
        fp.cpu_cores = n.try_into()?;
    }
    if let Some(n) = obj.get("device_memory").and_then(Value::as_f64) {
        fp.device_memory = n;
    }
    if let Some(s) = obj.get("canvas").and_then(Value::as_str) {
        fp.canvas = s.to_owned();
    }
    if let Some(s) = obj.get("webgl_image").and_then(Value::as_str) {
        fp.webgl_image = s.to_owned();
    }
    if let Some(s) = obj.get("webgl_metadata").and_then(Value::as_str) {
        fp.webgl_metadata = s.to_owned();
    }
    if let Some(s) = obj.get("webgl_vendor").and_then(Value::as_str) {
        fp.webgl_vendor = s.to_owned();
    }
    if let Some(s) = obj.get("webgl_renderer").and_then(Value::as_str) {
        fp.webgl_renderer = s.to_owned();
    }
    if let Some(s) = obj.get("audio").and_then(Value::as_str) {
        fp.audio = s.to_owned();
    }
    if let Some(s) = obj.get("client_rects").and_then(Value::as_str) {
        fp.client_rects = s.to_owned();
    }
    if let Some(s) = obj.get("fonts_mode").and_then(Value::as_str) {
        fp.fonts_mode = s.to_owned();
    }
    if let Some(a) = obj.get("fonts") {
        let fonts = str_vec(a);
        if !fonts.is_empty() {
            fp.fonts = fonts;
        }
    }
    if let Some(s) = obj.get("media_devices").and_then(Value::as_str) {
        fp.media_devices = s.to_owned();
    }
    if let Some(n) = obj.get("media_microphones").and_then(Value::as_u64) {
        fp.media_microphones = n.try_into()?;
    }
    if let Some(n) = obj.get("media_cameras").and_then(Value::as_u64) {
        fp.media_cameras = n.try_into()?;
    }
    if let Some(n) = obj.get("media_speakers").and_then(Value::as_u64) {
        fp.media_speakers = n.try_into()?;
    }
    if let Some(s) = obj.get("speech_voices").and_then(Value::as_str) {
        fp.speech_voices = s.to_owned();
    }
    if let Some(s) = obj.get("do_not_track").and_then(Value::as_str) {
        fp.do_not_track = s.to_owned();
    }
    if let Some(b) = obj.get("port_scan_protection").and_then(Value::as_bool) {
        fp.port_scan_protection = b;
    }
    if let Some(b) = obj.get("hardware_acceleration").and_then(Value::as_bool) {
        fp.hardware_acceleration = b;
    }
    if let Some(s) = obj.get("device_name").and_then(Value::as_str) {
        fp.device_name = s.to_owned();
    }
    if let Some(s) = obj.get("mac_address").and_then(Value::as_str) {
        fp.mac_address = s.to_owned();
    }
    Ok(fp)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn legacy_import_rejects_overflow_and_unreadable_credentials() -> Result<()> {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(&root)?;
        let file = root.join("v12.json");
        for source in [
            r#"{"profiles":[{"id":4294967297}]}"#,
            r#"{"profiles":[{"id":1,"fingerprint":{"color_depth":280}}]}"#,
            r#"{"profiles":[{"id":1,"proxy":"dpapi:v1:invalid."}]}"#,
            r#"{"accounts":[{"platform":"example","username":"a","password":"dpapi:v1:invalid."}]}"#,
            r#"{"profiles":{},"groups":[]}"#,
        ] {
            fs::write(&file, source)?;
            let mut lib = Library::empty();
            assert!(import_v12_into_library(&mut lib, &file).is_err());
            assert!(lib.profiles.is_empty() && lib.accounts.is_empty());
        }
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
