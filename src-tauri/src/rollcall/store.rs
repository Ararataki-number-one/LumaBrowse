//! DPAPI-encrypted persistence for roll-call config, runtime state, run history,
//! and optional local import from an existing `fzu-auto-checkin/server/data` folder.

use super::crypto::open_fzu_sealed;
use super::model::{
    RollCallConfig, RollCallLocationItem, RollCallRuntimeState, RollCallVacationRange, RunRecord,
    normalize_actual_location,
};
use crate::core::vault;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

const CONFIG_FILE: &str = "rollcall_config.json";
const STATE_FILE: &str = "rollcall_state.json";
const RUNS_FILE: &str = "rollcall_runs.json";
const MAX_RUN_HISTORY: usize = 100;

pub struct RollCallStore {
    dir: PathBuf,
}

impl RollCallStore {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            dir: data_dir.to_path_buf(),
        }
    }

    pub fn load_config(&self) -> RollCallConfig {
        let path = self.dir.join(CONFIG_FILE);
        let Ok(raw) = fs::read_to_string(&path) else {
            return RollCallConfig::default();
        };
        let Ok(mut cfg) = serde_json::from_str::<RollCallConfig>(&raw) else {
            return RollCallConfig::default();
        };
        cfg.password = unprotect_lossy(&cfg.password);
        cfg.token = unprotect_lossy(&cfg.token);
        cfg.cookie = unprotect_lossy(&cfg.cookie);
        cfg.notify.serverchan_key = unprotect_lossy(&cfg.notify.serverchan_key);
        cfg.notify.pushplus_token = unprotect_lossy(&cfg.notify.pushplus_token);
        cfg.notify.bark_url = unprotect_lossy(&cfg.notify.bark_url);
        cfg.notify.wecom_webhook = unprotect_lossy(&cfg.notify.wecom_webhook);
        cfg
    }

    pub fn save_config(&self, cfg: &RollCallConfig) -> Result<(), String> {
        let mut protected = cfg.clone();
        protected.password = protect_field(&protected.password)?;
        protected.token = protect_field(&protected.token)?;
        protected.cookie = protect_field(&protected.cookie)?;
        protected.notify.serverchan_key = protect_field(&protected.notify.serverchan_key)?;
        protected.notify.pushplus_token = protect_field(&protected.notify.pushplus_token)?;
        protected.notify.bark_url = protect_field(&protected.notify.bark_url)?;
        protected.notify.wecom_webhook = protect_field(&protected.notify.wecom_webhook)?;
        let json = serde_json::to_string_pretty(&protected)
            .map_err(|e| format!("序列化晚点名配置失败: {e}"))?;
        atomic_write(&self.dir.join(CONFIG_FILE), json.as_bytes())
    }

    pub fn load_state(&self) -> RollCallRuntimeState {
        let path = self.dir.join(STATE_FILE);
        let Ok(raw) = fs::read_to_string(&path) else {
            return RollCallRuntimeState::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save_state(&self, st: &RollCallRuntimeState) -> Result<(), String> {
        let json =
            serde_json::to_string_pretty(st).map_err(|e| format!("序列化晚点名状态失败: {e}"))?;
        atomic_write(&self.dir.join(STATE_FILE), json.as_bytes())
    }

    pub fn load_runs(&self) -> Vec<RunRecord> {
        let path = self.dir.join(RUNS_FILE);
        let Ok(raw) = fs::read_to_string(&path) else {
            return Vec::new();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn append_run(&self, record: RunRecord) -> Result<Vec<RunRecord>, String> {
        let mut runs = self.load_runs();
        runs.insert(0, record);
        if runs.len() > MAX_RUN_HISTORY {
            runs.truncate(MAX_RUN_HISTORY);
        }
        let json =
            serde_json::to_string_pretty(&runs).map_err(|e| format!("序列化签到记录失败: {e}"))?;
        atomic_write(&self.dir.join(RUNS_FILE), json.as_bytes())?;
        Ok(runs)
    }

    /// Import config from an existing `fzu-auto-checkin` `server/data` directory chosen by the user.
    pub fn import_fzu_data_dir(&self, source_dir: &Path) -> Result<RollCallConfig, String> {
        let config_path = if source_dir.join("config.json").is_file() {
            source_dir.join("config.json")
        } else if source_dir
            .join("server")
            .join("data")
            .join("config.json")
            .is_file()
        {
            source_dir.join("server").join("data").join("config.json")
        } else {
            return Err(
                "所选目录中未找到 config.json（请选择 fzu-auto-checkin 或其 server/data 目录）"
                    .into(),
            );
        };
        let base_dir = config_path
            .parent()
            .ok_or_else(|| "无法解析目录路径".to_owned())?;
        let secret_key = fs::read(base_dir.join("secret.key")).unwrap_or_default();
        let raw =
            fs::read_to_string(&config_path).map_err(|e| format!("读取 config.json 失败: {e}"))?;
        let v: Value =
            serde_json::from_str(&raw).map_err(|e| format!("解析 config.json 失败: {e}"))?;

        let open_field = |ptr: &str| -> Result<String, String> {
            let s = v.pointer(ptr).and_then(Value::as_str).unwrap_or("").trim();
            if s.is_empty() {
                return Ok(String::new());
            }
            if s.starts_with("enc:v1:") {
                if secret_key.is_empty() {
                    return Err("发现加密字段但同目录缺少 secret.key".into());
                }
                open_fzu_sealed(s, &secret_key)
            } else {
                Ok(s.to_owned())
            }
        };

        let mut cfg = self.load_config();
        cfg.username = v
            .pointer("/user/username")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        cfg.password = open_field("/user/password")?;
        cfg.token = open_field("/user/token")?;
        cfg.cookie = open_field("/user/cookie")?;

        cfg.longitude = v
            .pointer("/checkin/longitude")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        cfg.latitude = v
            .pointer("/checkin/latitude")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        cfg.actual_location = normalize_actual_location(
            v.pointer("/checkin/actual_location")
                .and_then(Value::as_str)
                .unwrap_or(""),
        );
        if let Some(arr) = v.pointer("/checkin/locations").and_then(Value::as_array) {
            cfg.locations = arr
                .iter()
                .filter_map(|item| {
                    let obj = item.as_object()?;
                    Some(RollCallLocationItem {
                        longitude: obj
                            .get("longitude")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim()
                            .to_owned(),
                        latitude: obj
                            .get("latitude")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim()
                            .to_owned(),
                        actual_location: normalize_actual_location(
                            obj.get("actual_location")
                                .and_then(Value::as_str)
                                .unwrap_or(""),
                        ),
                        weight: obj.get("weight").and_then(Value::as_f64).unwrap_or(1.0),
                    })
                })
                .collect();
        }
        if let Some(j) = v
            .pointer("/checkin/location_jitter_m")
            .or_else(|| v.pointer("/checkin/jitter_radius_m"))
            .and_then(Value::as_f64)
        {
            cfg.location_jitter_m = j.max(0.0);
        }
        if let Some(ws) = v
            .pointer("/checkin/schedule/window_start")
            .and_then(Value::as_str)
            && !ws.trim().is_empty()
        {
            cfg.schedule.window_start = ws.trim().to_owned();
        }
        if let Some(we) = v
            .pointer("/checkin/schedule/window_end")
            .and_then(Value::as_str)
            && !we.trim().is_empty()
        {
            cfg.schedule.window_end = we.trim().to_owned();
        }
        if let Some(times) = v
            .pointer("/checkin/schedule/times")
            .and_then(Value::as_array)
        {
            let parsed: Vec<String> = times
                .iter()
                .filter_map(|t| {
                    t.as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                })
                .collect();
            if !parsed.is_empty() {
                cfg.schedule.times = parsed;
            }
        }
        if let Some(tj) = v
            .pointer("/checkin/schedule/time_jitter_minutes")
            .and_then(Value::as_f64)
        {
            cfg.schedule.time_jitter_minutes = tj.max(0.0);
        }
        if let Some(skips) = v.pointer("/vacation/skip_ranges").and_then(Value::as_array) {
            cfg.skip_ranges = skips
                .iter()
                .filter_map(|it| {
                    let obj = it.as_object()?;
                    Some(RollCallVacationRange {
                        name: obj
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim()
                            .to_owned(),
                        start: obj
                            .get("start")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim()
                            .to_owned(),
                        end: obj
                            .get("end")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .trim()
                            .to_owned(),
                    })
                })
                .collect();
        }
        if let Some(nt) = v.pointer("/notify/type").and_then(Value::as_str)
            && !nt.trim().is_empty()
        {
            cfg.notify.notify_type = nt.trim().to_owned();
        }
        cfg.notify.serverchan_key = open_field("/notify/serverchan_key")?;
        cfg.notify.pushplus_token = open_field("/notify/pushplus_token")?;
        cfg.notify.bark_url = open_field("/notify/bark_url")?;
        cfg.notify.wecom_webhook = open_field("/notify/wecom_webhook")?;
        Ok(cfg)
    }
}

fn protect_field(plain: &str) -> Result<String, String> {
    if plain.is_empty() {
        return Ok(String::new());
    }
    vault::protect_string(plain).map_err(|e| format!("DPAPI 加密凭据失败: {e}"))
}

fn unprotect_lossy(stored: &str) -> String {
    if stored.is_empty() {
        return String::new();
    }
    vault::unprotect_string(stored).unwrap_or_default()
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {e}"))?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, bytes).map_err(|e| format!("写入临时文件失败: {e}"))?;
    if fs::rename(&tmp, path).is_err() {
        fs::write(path, bytes).map_err(|e| format!("写入文件失败: {e}"))?;
        let _ = fs::remove_file(&tmp);
    }
    Ok(())
}
