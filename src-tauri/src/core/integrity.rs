use crate::core::{RecoverLock, clock::now, model::Library, transaction::Staged};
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

struct ExtensionPath {
    id: String,
    name: String,
    path: String,
}

struct ProfileRefs {
    id: u32,
    name: String,
    extensions: Vec<String>,
    missing_group: Option<String>,
    invalid_proxy: bool,
}

// Snapshot only the references needed for the disk phase. A normal profile
// with no extensions contributes one integer, regardless of its notes, tabs,
// bookmarks or fingerprint. Never copy credentials into a health report.
struct IntegrityInput {
    profiles_count: usize,
    routes_count: usize,
    accounts_count: usize,
    valid_profile_ids: HashSet<u32>,
    extensions: Vec<ExtensionPath>,
    references: Vec<ProfileRefs>,
    dangling_accounts: Vec<IntegrityIssue>,
}

impl IntegrityInput {
    fn capture(lib: &Library) -> Self {
        let valid_profile_ids: HashSet<u32> = lib.profiles.iter().map(|p| p.id).collect();
        let groups: HashSet<&str> = lib.groups.iter().map(String::as_str).collect();
        let mut references = Vec::new();
        for profile in &lib.profiles {
            let cfg = &profile.config;
            let missing_group = !cfg.group.is_empty() && !groups.contains(cfg.group.as_str());
            let invalid_proxy =
                !cfg.proxy.is_empty() && crate::network::address::proxy_parts(&cfg.proxy).is_err();
            if !cfg.extension_ids.is_empty() || missing_group || invalid_proxy {
                references.push(ProfileRefs {
                    id: profile.id,
                    name: cfg.name.clone(),
                    extensions: cfg.extension_ids.clone(),
                    missing_group: missing_group.then(|| cfg.group.clone()),
                    invalid_proxy,
                });
            }
        }
        let mut dangling_accounts = Vec::new();
        for acc in &lib.accounts {
            if acc.profile_id > 0 && !valid_profile_ids.contains(&acc.profile_id) {
                dangling_accounts.push(IntegrityIssue {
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
        Self {
            profiles_count: lib.profiles.len(),
            routes_count: lib.routes.len(),
            accounts_count: lib.accounts.len(),
            valid_profile_ids,
            extensions: lib
                .extensions
                .iter()
                .map(|e| ExtensionPath {
                    id: e.id.clone(),
                    name: e.name.clone(),
                    path: e.path.clone(),
                })
                .collect(),
            references,
            dangling_accounts,
        }
    }
}

pub(crate) fn inspect_library_integrity(
    library: &Staged<Library>,
    data_dir: &Path,
    redb_ok: bool,
    dpapi_checked: usize,
    dpapi_healthy: usize,
    dpapi_corrupted: usize,
) -> IntegrityHealthReport {
    // Release the reader before any metadata call or recursive directory scan.
    let input = IntegrityInput::capture(&library.read().or_recover());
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
    for ext in &input.extensions {
        if ext.path.trim().is_empty() || !Path::new(&ext.path).is_dir() {
            missing_ext_ids.insert(ext.id.as_str());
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

    let valid_ext_ids: HashSet<&str> = input
        .extensions
        .iter()
        .filter(|e| !missing_ext_ids.contains(e.id.as_str()))
        .map(|e| e.id.as_str())
        .collect();
    // Check dangling references in profiles & accounts
    let mut dangling_refs_count = input.dangling_accounts.len();
    for p in &input.references {
        let bad_exts = p
            .extensions
            .iter()
            .filter(|eid| !valid_ext_ids.contains(eid.as_str()))
            .count();
        if bad_exts > 0 {
            dangling_refs_count += bad_exts;
            issues.push(IntegrityIssue {
                id: format!("dangling-ext-profile-{}", p.id),
                category: "reference".into(),
                severity: "warn".into(),
                title: format!(
                    "窗口 #{}「{}」挂载了 {} 个已失效扩展引用",
                    p.id, p.name, bad_exts
                ),
                detail: "对应扩展已删除或磁盘目录缺失，可一键安全清理悬挂引用".into(),
                repairable: true,
            });
        }
        if let Some(group) = &p.missing_group {
            dangling_refs_count += 1;
            issues.push(IntegrityIssue {
                id: format!("dangling-group-profile-{}", p.id),
                category: "reference".into(),
                severity: "warn".into(),
                title: format!(
                    "窗口 #{}「{}」引用了未登记的项目「{}」",
                    p.id, p.name, group
                ),
                detail: "可一键自动补全项目登记确保筛选与统计一致".into(),
                repairable: true,
            });
        }
        if p.invalid_proxy {
            dangling_refs_count += 1;
            issues.push(IntegrityIssue {
                id: format!("invalid-proxy-profile-{}", p.id),
                category: "reference".into(),
                severity: "warn".into(),
                title: format!("窗口 #{}「{}」存在格式损坏的代理配置", p.id, p.name),
                detail: "可一键重置为直连模式避免启动失败".into(),
                repairable: true,
            });
        }
    }
    issues.extend(input.dangling_accounts);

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
            if !input.valid_profile_ids.contains(&pid) {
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
        profiles_count: input.profiles_count,
        routes_count: input.routes_count,
        accounts_count: input.accounts_count,
        extensions_count: input.extensions.len(),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::model::Profile;

    #[test]
    fn thousand_healthy_profiles_only_retain_ids_for_disk_scan() {
        let mut lib = Library::empty();
        for id in 1..=1000 {
            let mut profile = Profile {
                id,
                ..Default::default()
            };
            profile.config.note = "x".repeat(1024);
            profile.bookmarks.push("https://example.org".into());
            lib.profiles.push(profile);
        }
        let input = IntegrityInput::capture(&lib);
        assert_eq!(input.profiles_count, 1000);
        assert_eq!(input.valid_profile_ids.len(), 1000);
        assert_eq!(input.references.capacity(), 0);
        assert_eq!(input.dangling_accounts.capacity(), 0);

        lib.profiles[2].config.group = "missing".into();
        lib.profiles[3].config.proxy = "invalid-proxy".into();
        lib.profiles[4].config.extension_ids = vec!["missing".into(); 2];
        let input = IntegrityInput::capture(&lib);
        assert_eq!(input.references.len(), 3);
        assert_eq!(
            input.references[0].missing_group.as_deref(),
            Some("missing")
        );
        assert!(input.references[1].invalid_proxy);
        assert_eq!(input.references[2].extensions.len(), 2);
    }
}
