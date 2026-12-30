use super::archive::collect_relative_files;
use super::archive::locate_and_verify_extracted_package;
use super::integrity::sha256_file;
use crate::core::paths::{managed, plain_or_absent};
use crate::core::vault::Result;
use crate::extensions::hub::reject_link;
use serde_json::Value;
use serde_json::json;
use std::fs;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::path::PathBuf;

/// Probes whether `dir` is writable by the current Windows user (for portable hot-swap vs manual fallback).
pub fn is_dir_writable(dir: &Path) -> bool {
    if reject_link(dir).is_err() || !dir.is_dir() {
        return false;
    }
    let probe = dir.join(format!(".luma-write-probe-{}.tmp", uuid::Uuid::new_v4()));
    let Ok(file) = File::create_new(&probe) else {
        return false;
    };
    drop(file);
    fs::remove_file(probe).is_ok()
}

pub(super) fn backup_path_for(target: &Path) -> PathBuf {
    let mut os = target.as_os_str().to_os_string();
    os.push(".old");
    PathBuf::from(os)
}

/// Pure-Rust atomic file swap with `.old` backups and full rollback on any mid-swap error.
/// Returns the list of `.old` backup paths created on success.
pub fn apply_staged_files_atomic(install_dir: &Path, staged_root: &Path) -> Result<Vec<PathBuf>> {
    apply_staged_files_atomic_with_hook(install_dir, staged_root, |_| Ok(()))
}

pub(super) fn apply_staged_files_atomic_with_hook<F>(
    install_dir: &Path,
    staged_root: &Path,
    mut before_install_file: F,
) -> Result<Vec<PathBuf>>
where
    F: FnMut(&Path) -> Result<()>,
{
    if !install_dir.is_dir() || !staged_root.is_dir() {
        return Err("安装目录或暂存目录不存在".into());
    }
    reject_link(install_dir)?;
    if locate_and_verify_extracted_package(staged_root)? != staged_root {
        return Err("暂存目录必须指向已验证的安装包根目录".into());
    }
    let install = install_dir.canonicalize()?;
    let stage = staged_root.canonicalize()?;
    if install.starts_with(&stage) || stage.starts_with(&install) {
        return Err("安装目录和暂存目录不能重叠".into());
    }

    let mut rel_files = Vec::new();
    collect_relative_files(staged_root, staged_root, &mut rel_files)?;
    rel_files.sort();
    if rel_files.is_empty() {
        return Err("暂存目录为空，拒绝覆盖安装".into());
    }

    let receipt = managed(install_dir, Path::new(".luma-install-transaction.json"))?;
    if receipt.try_exists()? {
        let mut bytes = Vec::new();
        File::open(&receipt)?
            .take(8 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() > 8 * 1024 * 1024 {
            return Err("recovery_required".into());
        }
        let prior: Value = serde_json::from_slice(&bytes)?;
        if !matches!(prior["status"].as_str(), Some("installed" | "rolled_back")) {
            return Err("recovery_required".into());
        }
    }
    let mut rows = Vec::new();
    for rel in &rel_files {
        let dest = managed(install_dir, rel)?;
        let backup = backup_path_for(&dest);
        plain_or_absent(&backup)?;
        if dest.as_os_str().eq_ignore_ascii_case(receipt.as_os_str())
            || rel
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("old"))
            || backup.try_exists()?
        {
            return Err("存在同名旧备份，已取消更新".into());
        }
        let old = if dest.try_exists()? {
            Some(sha256_file(&dest)?)
        } else {
            None
        };
        rows.push(json!({"path":rel,"oldSha256":old,"newSha256":sha256_file(&staged_root.join(rel))?,"state":"prepared"}));
    }
    let checkpoint = |status: &str, files: &[Value]| -> Result<()> {
        crate::core::storage::atomic_write(
            &receipt,
            &serde_json::to_vec(&json!({"status":status,"files":files}))?,
        )
    };
    checkpoint("prepared", &rows)?;
    let mut backups = Vec::new();
    let apply = (|| -> Result<()> {
        for (i, rel) in rel_files.iter().enumerate() {
            let dest = managed(install_dir, rel)?;
            if rows[i]["oldSha256"].is_string() {
                let bak = backup_path_for(&dest);
                fs::rename(&dest, &bak)?;
                backups.push(bak);
                rows[i]["state"] = json!("backed_up");
                checkpoint("applying", &rows)?;
            }
        }
        for (i, rel) in rel_files.iter().enumerate() {
            before_install_file(rel)?;
            let dest = managed(install_dir, rel)?;
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut file = File::create_new(&dest)?;
            rows[i]["state"] = json!("placing");
            std::io::copy(&mut File::open(managed(staged_root, rel)?)?, &mut file)?;
            file.sync_all()?;
            drop(file);
            if rows[i]["newSha256"] != sha256_file(&dest)? {
                return Err("新文件校验失败".into());
            }
            rows[i]["state"] = json!("placed");
            checkpoint("applying", &rows)?;
        }
        checkpoint("installed", &rows)
    })();
    if let Err(error) = apply {
        let mut restored = true;
        for (rel, row) in rel_files.iter().zip(&mut rows) {
            let dest = install_dir.join(rel);
            let bak = backup_path_for(&dest);
            let valid = (|| -> Result<bool> {
                managed(install_dir, rel)?;
                plain_or_absent(&bak)?;
                if let Some(old) = row["oldSha256"].as_str() {
                    if backups.contains(&bak) {
                        if sha256_file(&bak)? != old {
                            return Ok(false);
                        }
                        // A newly appeared file or link is not ours to overwrite.
                        if matches!(row["state"].as_str(), Some("placing" | "placed"))
                            && dest.try_exists()?
                        {
                            fs::remove_file(&dest)?;
                        }
                        let mut original = File::create_new(&dest)?;
                        std::io::copy(&mut File::open(&bak)?, &mut original)?;
                        original.sync_all()?;
                    }
                    Ok(sha256_file(&dest)? == old)
                } else {
                    if matches!(row["state"].as_str(), Some("placed" | "placing")) {
                        fs::remove_file(&dest)?;
                    }
                    Ok(!dest.try_exists()?)
                }
            })()
            .unwrap_or(false);
            restored &= valid;
            row["state"] = json!(if valid {
                "restored"
            } else {
                "recovery_required"
            });
        }
        checkpoint(
            if restored {
                "rolled_back"
            } else {
                "recovery_required"
            },
            &rows,
        )?;
        if !restored {
            return Err("recovery_required".into());
        }
        for backup in backups {
            let _ = fs::remove_file(backup);
        }
        return Err(error);
    }
    Ok(backups)
}
