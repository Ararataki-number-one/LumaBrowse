use crate::core::clock::now;
use serde::Serialize;
use std::{collections::HashSet, fs, path::Path};
pub(crate) fn dir_size_bytes(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if crate::core::paths::plain_or_absent(path).is_err() {
        return 0;
    }
    if meta.is_file() {
        return meta.len();
    }
    if !meta.is_dir() {
        return 0;
    }
    let mut total = 0u64;
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() || crate::core::paths::plain_or_absent(&entry.path()).is_err() {
                continue;
            }
            if ft.is_dir() {
                stack.push(entry.path());
            } else if let Ok(m) = entry.metadata() {
                total = total.saturating_add(m.len());
            }
        }
    }
    total
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegrityIssue {
    pub id: String,
    pub category: String,
    pub severity: String,
    pub title: String,
    pub detail: String,
    pub repairable: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegrityHealthReport {
    pub checked_at: u64,
    pub healthy: bool,
    pub redb_ok: bool,
    pub profiles_count: usize,
    pub routes_count: usize,
    pub accounts_count: usize,
    pub extensions_count: usize,
    pub dpapi_checked: usize,
    pub dpapi_healthy: usize,
    pub dpapi_corrupted: usize,
    pub missing_extensions_count: usize,
    pub dangling_refs_count: usize,
    pub orphan_session_dirs_count: usize,
    pub orphan_session_bytes: u64,
    pub issues: Vec<IntegrityIssue>,
}

pub(crate) fn inspect_library_integrity(
    lib: &crate::core::model::Library,
    data_dir: &Path,
    redb_ok: bool,
    dpapi_checked: usize,
    dpapi_healthy: usize,
    dpapi_corrupted: usize,
) -> IntegrityHealthReport {
    let mut issues = Vec::new();
    if !redb_ok {
        issues.push(IntegrityIssue {
            id: "redb-unreadable".into(),
            category: "database".into(),
            severity: "error".into(),
            title: "核心 redb 数据库校验异常".into(),
            detail: "无法读取核心库表 library_v2，请检查磁盘权限或使用备份恢复".into(),
            repairable: false,
        });
    }
    if dpapi_corrupted > 0 {
        issues.push(IntegrityIssue {
            id: "dpapi-corrupted".into(),
            category: "dpapi".into(),
            severity: "error".into(),
            title: format!("检测到 {dpapi_corrupted} 条 DPAPI 密文无法在当前 Windows 账户下解密"),
            detail: "通常由跨主机直接拷贝 redb 文件导致；请在对应代理或账号中重新填写凭据".into(),
            repairable: false,
        });
    }

    // Check physical extension folders
    let mut missing_ext_ids = HashSet::new();
    for ext in &lib.extensions {
        if ext.path.trim().is_empty() || !Path::new(&ext.path).is_dir() {
            missing_ext_ids.insert(ext.id.clone());
            issues.push(IntegrityIssue {
                id: format!("missing-ext-{}", ext.id),
                category: "extension".into(),
                severity: "warn".into(),
                title: format!("扩展「{}」物理目录缺失", ext.name),
                detail: format!("登记路径不存在：{}", ext.path),
                repairable: true,
            });
        }
    }

    let valid_ext_ids: HashSet<&str> = lib
        .extensions
        .iter()
        .filter(|e| !missing_ext_ids.contains(&e.id))
        .map(|e| e.id.as_str())
        .collect();
    let valid_profile_ids: HashSet<u32> = lib.profiles.iter().map(|p| p.id).collect();
    let valid_groups: HashSet<&str> = lib.groups.iter().map(String::as_str).collect();

    // Check dangling references in profiles & accounts
    let mut dangling_refs_count = 0usize;
    for p in &lib.profiles {
        let bad_exts: Vec<&String> = p
            .config
            .extension_ids
            .iter()
            .filter(|eid| !valid_ext_ids.contains(eid.as_str()))
            .collect();
        if !bad_exts.is_empty() {
            dangling_refs_count += bad_exts.len();
            issues.push(IntegrityIssue {
                id: format!("dangling-ext-profile-{}", p.id),
                category: "reference".into(),
                severity: "warn".into(),
                title: format!(
                    "窗口 #{}「{}」挂载了 {} 个已失效扩展引用",
                    p.id,
                    p.config.name,
                    bad_exts.len()
                ),
                detail: "对应扩展已删除或磁盘目录缺失，可一键安全清理悬挂引用".into(),
                repairable: true,
            });
        }
        if !p.config.group.is_empty() && !valid_groups.contains(p.config.group.as_str()) {
            dangling_refs_count += 1;
            issues.push(IntegrityIssue {
                id: format!("dangling-group-profile-{}", p.id),
                category: "reference".into(),
                severity: "warn".into(),
                title: format!(
                    "窗口 #{}「{}」引用了未登记的项目「{}」",
                    p.id, p.config.name, p.config.group
                ),
                detail: "可一键自动补全项目登记确保筛选与统计一致".into(),
                repairable: true,
            });
        }
        if !p.config.proxy.is_empty()
            && crate::network::address::proxy_arg(&p.config.proxy).is_err()
        {
            dangling_refs_count += 1;
            issues.push(IntegrityIssue {
                id: format!("invalid-proxy-profile-{}", p.id),
                category: "reference".into(),
                severity: "warn".into(),
                title: format!("窗口 #{}「{}」存在格式损坏的代理配置", p.id, p.config.name),
                detail: "可一键重置为直连模式避免启动失败".into(),
                repairable: true,
            });
        }
    }
    for acc in &lib.accounts {
        if acc.profile_id > 0 && !valid_profile_ids.contains(&acc.profile_id) {
            dangling_refs_count += 1;
            issues.push(IntegrityIssue {
                id: format!("dangling-acc-{}", acc.id),
                category: "reference".into(),
                severity: "warn".into(),
                title: format!(
                    "账号「{} · {}」关联了已删除窗口 #{}",
                    acc.platform, acc.username, acc.profile_id
                ),
                detail: "可一键解除失效窗口关联（保留账号与加密密码不变）".into(),
                repairable: true,
            });
        }
    }

    // Check orphan session dirs on disk with no matching profile in redb
    let mut orphan_dirs = 0usize;
    let mut orphan_bytes = 0u64;
    let sessions_root = data_dir.join("sessions");
    if let Ok(entries) = fs::read_dir(&sessions_root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(pid) = entry
                .file_name()
                .to_str()
                .and_then(|s| s.parse::<u32>().ok())
            else {
                continue;
            };
            if !valid_profile_ids.contains(&pid) {
                let sz = dir_size_bytes(&path);
                orphan_dirs += 1;
                orphan_bytes = orphan_bytes.saturating_add(sz);
                issues.push(IntegrityIssue {
                    id: format!("orphan-session-{pid}"),
                    category: "orphan".into(),
                    severity: "warn".into(),
                    title: format!("检测到孤立会话目录 sessions/{pid}"),
                    detail: format!(
                        "数据库中已无窗口 #{pid} 记录（占用 {:.2} MB），可安全回收磁盘空间",
                        (sz as f64) / (1024.0 * 1024.0)
                    ),
                    repairable: true,
                });
            }
        }
    }

    let healthy = issues.is_empty();
    IntegrityHealthReport {
        checked_at: now(),
        healthy,
        redb_ok,
        profiles_count: lib.profiles.len(),
        routes_count: lib.routes.len(),
        accounts_count: lib.accounts.len(),
        extensions_count: lib.extensions.len(),
        dpapi_checked,
        dpapi_healthy,
        dpapi_corrupted,
        missing_extensions_count: missing_ext_ids.len(),
        dangling_refs_count,
        orphan_session_dirs_count: orphan_dirs,
        orphan_session_bytes: orphan_bytes,
        issues,
    }
}
