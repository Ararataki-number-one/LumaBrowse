use super::archive::collect_relative_files;
use super::archive::locate_and_verify_extracted_package;
use super::integrity::sha256_file;
use crate::core::vault::Result;
use serde_json::Value;
use serde_json::json;
use std::fs;
use std::fs::File;
use std::fs::OpenOptions;
use std::path::Path;
use std::path::PathBuf;

/// Probes whether `dir` is writable by the current Windows user (for portable hot-swap vs manual fallback).
pub fn is_dir_writable(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let probe = dir.join(format!(".luma-write-probe-{}.tmp", std::process::id()));
    let ok = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&probe)
        .is_ok();
    let _ = fs::remove_file(&probe);
    ok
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
    if staged_root.join("SHA256SUMS.txt").is_file() {
        locate_and_verify_extracted_package(staged_root)?;
    }

    let mut rel_files = Vec::new();
    collect_relative_files(staged_root, staged_root, &mut rel_files)?;
    rel_files.sort();
    if rel_files.is_empty() {
        return Err("暂存目录为空，拒绝覆盖安装".into());
    }

    let receipt = install_dir.join(".luma-install-transaction.json");
    if receipt.try_exists()? {
        let prior: Value = serde_json::from_slice(&fs::read(&receipt)?)?;
        if !matches!(prior["status"].as_str(), Some("installed" | "rolled_back")) {
            return Err("recovery_required".into());
        }
    }
    let mut rows = Vec::new();
    for rel in &rel_files {
        let dest = install_dir.join(rel);
        if dest == receipt || backup_path_for(&dest).try_exists()? {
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
            let dest = install_dir.join(rel);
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
            let dest = install_dir.join(rel);
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut file = File::create_new(&dest)?;
            rows[i]["state"] = json!("placing");
            std::io::copy(&mut File::open(staged_root.join(rel))?, &mut file)?;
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
                if let Some(old) = row["oldSha256"].as_str() {
                    if backups.contains(&bak) {
                        if sha256_file(&bak)? != old {
                            return Ok(false);
                        }
                        fs::copy(&bak, &dest)?;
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
