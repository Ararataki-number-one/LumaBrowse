use super::catalog::dir_size_bytes;
use super::install::is_fingerprint_patched_id;
use super::store::{
    STORE, check_id, expected_executables, list_installed, list_installed_with_shared,
    read_manifest, verify_installed, write_manifest,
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
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let Ok(meta) = file.metadata() else {
        return false;
    };
    if !meta.is_file() || meta.len() < 2 {
        return false;
    }
    let mut magic = [0u8; 2];
    file.read_exact(&mut magic).is_ok() && magic == *b"MZ"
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

fn is_orphan_engine_entry(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with(".staging")
        || lower.starts_with(".removed")
        || lower.ends_with(".part")
        || lower.ends_with(".tmp")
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
            if is_orphan_engine_entry(&fname) {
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
        if check_id(&k.id).is_err() {
            issues.push("内核编号不合法".into());
        }
        let dir = base.join(&k.id);
        let exe = Path::new(&k.executable);
        if !dir.is_dir() {
            issues.push("内核安装目录已缺失".into());
        } else if reject_link(&dir).is_err() {
            issues.push("内核目录指向了不受信任的符号链接".into());
        }
        if !exe.is_file() {
            issues.push("主程序可执行文件缺失".into());
        } else {
            let meta_len = fs::metadata(exe).map(|m| m.len()).unwrap_or(0);
            if meta_len == 0 {
                issues.push("主程序文件为空（0 字节，可能下载中断或被杀软清空）".into());
            } else if !is_valid_pe_executable(exe) {
                issues.push("主程序 PE 文件头校验异常（文件已损坏，建议重装维修）".into());
            }
            if let Ok(cands) = expected_executables(&k.family) {
                let name_ok = exe
                    .file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(|n| cands.iter().any(|c| n.eq_ignore_ascii_case(c)));
                if !name_ok {
                    issues.push("主程序文件名与内核家族不匹配".into());
                }
            } else {
                issues.push("未知的内核家族标识".into());
            }
            if let (Ok(exe_c), Ok(dir_c)) = (exe.canonicalize(), dir.canonicalize())
                && !exe_c.starts_with(&dir_c)
            {
                issues.push("主程序路径越出托管目录范围".into());
            }
        }

        let matched = match_catalog_for_kernel(&k, catalog);
        let update_available = matched.is_some_and(|c| version_is_newer(&c.version, &k.version));
        let disk_size = if dir.is_dir() {
            dir_size_bytes(&dir)
        } else {
            k.disk_size_bytes
        };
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

    {
        let _guard = STORE.reserve();
        if base.is_dir() && reject_link(&base).is_ok() {
            if let Ok(rd) = fs::read_dir(&base) {
                for entry in rd.flatten() {
                    let fname = entry.file_name().to_string_lossy().into_owned();
                    if !is_orphan_engine_entry(&fname) {
                        continue;
                    }
                    if skip_staging && fname.to_ascii_lowercase().starts_with(".staging") {
                        continue;
                    }
                    let path = entry.path();
                    if reject_link(&path).is_err() {
                        continue;
                    }
                    let is_dir = entry.metadata().map(|m| m.is_dir()).unwrap_or(false);
                    let sz = if is_dir {
                        dir_size_bytes(&path)
                    } else {
                        entry.metadata().map(|m| m.len()).unwrap_or(0)
                    };
                    let ok = if is_dir {
                        fs::remove_dir_all(&path).is_ok()
                    } else {
                        fs::remove_file(&path).is_ok()
                    };
                    if ok {
                        removed_orphan_entries += 1;
                        reclaimed_bytes = reclaimed_bytes.saturating_add(sz);
                    }
                }
            }

            let manifest = read_manifest(&base).unwrap_or_default();
            let mut kept = Vec::with_capacity(manifest.len());
            for item in manifest {
                let valid = verify_installed(&base, &item).unwrap_or(false)
                    && is_valid_pe_executable(Path::new(&item.executable));
                if valid {
                    kept.push(item);
                } else {
                    pruned_manifest_entries += 1;
                    if check_id(&item.id).is_ok() {
                        let dir = base.join(&item.id);
                        if dir.is_dir()
                            && reject_link(&dir).is_ok()
                            && dir
                                .canonicalize()
                                .ok()
                                .and_then(|p| p.parent().map(Path::to_path_buf))
                                == base.canonicalize().ok()
                        {
                            let sz = dir_size_bytes(&dir);
                            if fs::remove_dir_all(&dir).is_ok() {
                                reclaimed_bytes = reclaimed_bytes.saturating_add(sz);
                            }
                        }
                    }
                }
            }
            if pruned_manifest_entries > 0 {
                write_manifest(&base, &kept)?;
            }
        }
    }

    let healthy_all: Vec<InstalledKernel> = list_installed_with_shared(root)
        .into_iter()
        .filter(|k| is_valid_pe_executable(Path::new(&k.executable)))
        .collect();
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

    let remaining_installed = list_installed(root).len();
    Ok(KernelStorageRepairReport {
        removed_orphan_entries,
        reclaimed_bytes,
        pruned_manifest_entries,
        cleared_active_families,
        remaining_installed,
    })
}
