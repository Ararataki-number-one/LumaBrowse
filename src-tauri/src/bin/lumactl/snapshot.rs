//! Offline reads of the sanitized public snapshot, subject to API opt-in.
use serde_json::{Value, json};
use std::{fs, io::Read, path::Path};

pub(crate) fn query_snapshot(dir: &Path, action: &str) -> Result<Value, String> {
    let path = dir.join("public_snapshot.json");
    const MAX_SNAPSHOT: usize = 32 * 1024 * 1024;
    let mut raw = Vec::new();
    fs::File::open(path)
        .map_err(|_| "请先运行 LumaBrowse v2")?
        .take(MAX_SNAPSHOT as u64 + 1)
        .read_to_end(&mut raw)
        .map_err(|_| "无法读取本机配置快照")?;
    if raw.len() > MAX_SNAPSHOT {
        return Err("本机配置快照过大".into());
    }
    let snap: Value = serde_json::from_slice(&raw).map_err(|_| "无法读取本机配置快照")?;
    if snap["apiEnabled"] != true {
        return Err("请在「API & AI MCP」中启用本地控制与自动化接口".into());
    }
    match action {
        "profiles" | "windows" => Ok(json!({ "profiles": snap["windows"] })),
        "projects" => Ok(json!({
            "projects": snap["projects"],
            "projectLayouts": snap["projectLayouts"],
        })),
        "status" | "summary" => Ok(json!({
            "version": snap["version"],
            "windows": snap["windows"].as_array().map(|a| a.len()).unwrap_or(0),
            "projects": snap["projects"].as_array().map(|a| a.len()).unwrap_or(0),
            "projectLayouts": snap["projectLayouts"],
        })),
        _ => Err("未知查询命令".into()),
    }
}
