use super::catalog::dir_size_bytes;
use super::install::is_fingerprint_patched_id;
use super::store::{
    STORE, installed_paths, list_installed_with_shared, read_manifest, verify_installed,
    write_manifest,
};
use super::types::{
    CatalogKernel, InstalledKernel, KernelHealthItem, KernelMaintenanceReport,
    KernelStorageRepairReport,
};
use crate::core::model::{normalize_runtime, now};
use crate::core::vault::Result;
use crate::extensions::hub::reject_link;
use std::collections::BTreeMap;
use std::fs;
use std::fs::File;
use std::io::Read;

use std::path::Path;

pub fn is_valid_pe_executable(path: &Path) -> bool {
    pe_header(path).unwrap_or(false)
}

// A sharing violation or access error is not evidence of a corrupt executable.
fn pe_header(path: &Path) -> std::io::Result<bool> {
    let mut file = File::open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() < 2 {
        return Ok(false);
    }
    let mut magic = [0u8; 2];
    file.read_exact(&mut magic)?;
    Ok(magic == *b"MZ")
}

fn parse_version_core(v: &str) -> (Vec<u64>, bool, String) {
    let trimmed = v.trim().trim_start_matches(['v', 'V']);
    let (main_part, pre_part) = match trimmed.split_once('-') {
        Some((m, p)) => (m, p.to_ascii_lowercase()),
        None => (trimmed, String::new()),
    };
    let nums: Vec<u64> = main_part
        .split('.')
        .map(|seg| {
            let digits: String = seg.chars().take_while(|c| c.is_ascii_digit()).collect();
            digits.parse::<u64>().unwrap_or(0)
        })
        .collect();
    let is_prerelease = !pre_part.is_empty()
        && (pre_part.contains("alpha")
            || pre_part.contains("beta")
            || pre_part.contains("rc")
            || pre_part.contains("pre")
            || pre_part.contains("nightly"));
    (nums, is_prerelease, pre_part)
}

pub fn version_is_newer(latest: &str, current: &str) -> bool {
    let a = latest.trim();
    let b = current.trim();
    if a.is_empty() || b.is_empty() || a.eq_ignore_ascii_case(b) {
        return false;
    }
    let (a_nums, a_pre, a_tail) = parse_version_core(a);
    let (b_nums, b_pre, b_tail) = parse_version_core(b);
    let len = a_nums.len().max(b_nums.len());
    for i in 0..len {
        let av = a_nums.get(i).copied().unwrap_or(0);
        let bv = b_nums.get(i).copied().unwrap_or(0);
        if av != bv {
            return av > bv;
        }
    }
    if a_pre != b_pre {
        return !a_pre && b_pre;
    }
    a_tail > b_tail
}

fn match_catalog_for_kernel<'a>(
    item: &InstalledKernel,
    catalog: &'a [CatalogKernel],
) -> Option<&'a CatalogKernel> {
    let fam = normalize_runtime(&item.family);
    if fam == "chromium" {
        let fp = item.is_fingerprint_patched;
        catalog
            .iter()
            .find(|c| {
                normalize_runtime(&c.family) == fam
                    && is_fingerprint_patched_id(&c.id, &c.name, &c.family) == fp
            })
            .or_else(|| catalog.iter().find(|c| normalize_runtime(&c.family) == fam))
    } else {
        catalog.iter().find(|c| normalize_runtime(&c.family) == fam)
    }
}

fn is_orphan_engine_entry(name: &str, is_dir: bool) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower.starts_with(".removed") {
        return false;
    }
    if is_dir {
        lower.starts_with(".staging-")
    } else {
        lower.ends_with(".part") || lower.ends_with(".tmp")
    }
}

pub fn inspect_kernels_health(
    root: &Path,
    active_kernels: &BTreeMap<String, String>,
    catalog: &[CatalogKernel],
) -> KernelMaintenanceReport {
    let base = root.join("engines");
    let mut orphan_temp_count = 0usize;
    let mut orphan_temp_bytes = 0u64;
    if base.is_dir()
        && reject_link(&base).is_ok()
        && let Ok(rd) = fs::read_dir(&base)
    {
        for entry in rd.flatten() {
            let fname = entry.file_name().to_string_lossy().into_owned();
            if is_orphan_engine_entry(&fname, entry.file_type().is_ok_and(|kind| kind.is_dir())) {
                orphan_temp_count += 1;
                let p = entry.path();
                let sz = entry
                    .metadata()
                    .map(|m| {
                        if m.is_dir() {
                            dir_size_bytes(&p)
                        } else {
                            m.len()
                        }
                    })
                    .unwrap_or(0);
                orphan_temp_bytes = orphan_temp_bytes.saturating_add(sz);
            }
        }
    }

    let raw_manifest = if reject_link(&base).is_ok() {
        read_manifest(&base).unwrap_or_default()
    } else {
        Vec::new()
    };

    let mut items = Vec::with_capacity(raw_manifest.len());
    let mut healthy_ids = std::collections::HashSet::new();
    for k in raw_manifest {
        let mut issues = Vec::new();
        let disk_size = match installed_paths(&base, &k) {
            Err(_) => {
                issues.push("内核编号、主程序名称或托管目录无效".into());
                k.disk_size_bytes
            }
            Ok((dir, exe)) => {
                if !dir.is_dir() {
                    issues.push("内核安装目录已缺失".into());
                } else if !exe.is_file() {
                    issues.push("主程序可执行文件缺失".into());
                } else if fs::metadata(&exe).is_ok_and(|m| m.len() == 0) {
                    issues.push("主程序文件为空（0 字节，可能下载中断或被杀软清空）".into());
                } else if !is_valid_pe_executable(&exe) {
                    issues.push("主程序 PE 文件头校验异常（文件已损坏，建议重装维修）".into());
                }
                if dir.is_dir() {
                    dir_size_bytes(&dir)
                } else {
                    k.disk_size_bytes
                }
            }
        };
        let matched = match_catalog_for_kernel(&k, catalog);
        let update_available = matched.is_some_and(|c| version_is_newer(&c.version, &k.version));
        let fam = normalize_runtime(&k.family);
        let active = active_kernels.get(&fam).is_some_and(|id| id == &k.id);
        let healthy = issues.is_empty();
        if healthy {
            healthy_ids.insert(k.id.clone());
        }
        items.push(KernelHealthItem {
            id: k.id,
            family: fam,
            name: k.name,
            version: k.version,
            executable: k.executable,
            disk_size_bytes: disk_size,
            active,
            healthy,
            issues,
            repairable: matched.is_some(),
            update_available,
            latest_version: matched.map(|c| c.version.clone()),
            latest_catalog_id: matched.map(|c| c.id.clone()),
        });
    }

    // Also include healthy shared kernels when validating active_kernels pointers
    for shared in list_installed_with_shared(root) {
        if is_valid_pe_executable(Path::new(&shared.executable)) {
            healthy_ids.insert(shared.id);
        }
    }
    let mut broken_active_families = Vec::new();
    for (fam, active_id) in active_kernels {
        if active_id != "__system__" && !active_id.is_empty() && !healthy_ids.contains(active_id) {
            broken_active_families.push(fam.clone());
        }
    }

    let healthy_count = items.iter().filter(|i| i.healthy).count();
    let broken_count = items.len().saturating_sub(healthy_count);
    let updates_available = items.iter().filter(|i| i.update_available).count();

    KernelMaintenanceReport {
        checked_at: now(),
        total_installed: items.len(),
        healthy_count,
        broken_count,
        updates_available,
        orphan_temp_count,
        orphan_temp_bytes,
        broken_active_families,
        items,
    }
}

pub fn repair_kernel_storage(
    root: &Path,
    active_kernels: &mut BTreeMap<String, String>,
    skip_staging: bool,
) -> Result<KernelStorageRepairReport> {
    let base = root.join("engines");
    let mut removed_orphan_entries = 0usize;
    let mut reclaimed_bytes = 0u64;
    let mut pruned_manifest_entries = 0usize;

    let mut kept = Vec::new();
    {
        let _guard = STORE.reserve();
        if base.try_exists()? {
            reject_link(&base)?;
            // Validate the entire manifest before touching staging, active
            // references or the only copy of an installed kernel.
            let manifest = read_manifest(&base)?;
            let mut ids = std::collections::HashSet::with_capacity(manifest.len());
            let mut broken = Vec::new();
            for item in manifest {
                if !ids.insert(item.id.to_ascii_lowercase()) {
                    return Err("内核清单含重复编号，已保留原目录".into());
                }
                let (dir, exe) = installed_paths(&base, &item)?;
                if verify_installed(&base, &item)? && pe_header(&exe)? {
                    kept.push(item);
                } else {
                    pruned_manifest_entries += 1;
                    if dir.try_exists()? {
                        broken.push(dir);
                    }
                }
            }
            if pruned_manifest_entries > 0 {
                write_manifest(&base, &kept)?;
            }
            for dir in broken {
                // Preserve the prior installation for manual recovery, even if
                // antivirus temporarily removed an executable from this folder.
                if reject_link(&dir).is_ok() && dir.is_dir() {
                    let backup = base.join(crate::extensions::hub::unique_id(".removed-repair"));
                    let _ = fs::rename(dir, backup);
                }
            }
            if !skip_staging {
                for entry in fs::read_dir(&base)?.flatten() {
                    let fname = entry.file_name().to_string_lossy().into_owned();
                    let Ok(kind) = entry.file_type() else {
                        continue;
                    };
                    if !is_orphan_engine_entry(&fname, kind.is_dir())
                        || ids.contains(&fname.to_ascii_lowercase())
                    {
                        continue;
                    }
                    let path = entry.path();
                    if reject_link(&path).is_err() {
                        continue;
                    }
                    let sz = if kind.is_dir() {
                        dir_size_bytes(&path)
                    } else {
                        entry.metadata().map(|m| m.len()).unwrap_or(0)
                    };
                    let removed = if kind.is_dir() {
                        fs::remove_dir_all(path)
                    } else {
                        fs::remove_file(path)
                    };
                    if removed.is_ok() {
                        removed_orphan_entries += 1;
                        reclaimed_bytes = reclaimed_bytes.saturating_add(sz);
                    }
                }
            }
        }
    }
    let remaining_installed = kept.len();
    let mut healthy_all = kept;
    for kernel in list_installed_with_shared(root) {
        if !healthy_all
            .iter()
            .any(|k| k.id.eq_ignore_ascii_case(&kernel.id))
            && is_valid_pe_executable(Path::new(&kernel.executable))
        {
            healthy_all.push(kernel);
        }
    }
    let mut cleared_active_families = Vec::new();
    let fams: Vec<(String, String)> = active_kernels
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    for (fam, active_id) in fams {
        if active_id == "__system__" || active_id.is_empty() {
            continue;
        }
        if !healthy_all.iter().any(|k| k.id == active_id) {
            cleared_active_families.push(fam.clone());
            if let Some(replacement) = healthy_all
                .iter()
                .find(|k| normalize_runtime(&k.family) == normalize_runtime(&fam))
            {
                active_kernels.insert(fam, replacement.id.clone());
            } else {
                active_kernels.remove(&fam);
            }
        }
    }

    Ok(KernelStorageRepairReport {
        removed_orphan_entries,
        reclaimed_bytes,
        pruned_manifest_entries,
        cleared_active_families,
        remaining_installed,
    })
}
