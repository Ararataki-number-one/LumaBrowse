//! Stopped-session caches only. Scan and removal use the same traversal and
//! count logical file bytes, never directory estimates or failed deletions.
use crate::core::Result;
use serde::Serialize;
use std::{collections::HashSet, fs, path::Path};

const ALLOWED: &[&str] = &[
    "Default/Cache/Cache_Data",
    "Default/Code Cache",
    "Default/Service Worker/CacheStorage",
    "Default/Service Worker/ScriptCache",
    "Default/Media Cache",
    "Crashpad/reports",
    "Crashpad/completed",
    "BrowserMetrics",
    "component_crx_cache",
    "GrShaderCache",
];

#[derive(Debug, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileCacheSummary {
    pub profile_id: u32,
    pub profile_name: String,
    pub running: bool,
    pub reclaimable_bytes: u64,
    pub file_count: usize,
}

#[derive(Debug, Default, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheScanReport {
    pub total_reclaimable_bytes: u64,
    pub total_files: usize,
    pub running_skipped: usize,
    pub profiles: Vec<ProfileCacheSummary>,
}

#[derive(Debug, Default, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheCleanReport {
    pub profiles_scanned: usize,
    pub profiles_cleaned: usize,
    pub running_skipped: usize,
    pub files_removed: usize,
    pub reclaimed_bytes: u64,
}

fn plain(path: &Path) -> Option<fs::Metadata> {
    let meta = fs::symlink_metadata(path).ok()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_REPARSE_POINT includes NTFS junctions and mount points.
        if meta.file_attributes() & 0x400 != 0 {
            return None;
        }
    }
    (!meta.is_symlink()).then_some(meta)
}

fn protected(name: &str) -> bool {
    [
        "Cookies",
        "Network",
        "Local Storage",
        "IndexedDB",
        "Session Storage",
        "Preferences",
        "Login Data",
        "Web Data",
        "Bookmarks",
        "Extensions",
        "Local Extension Settings",
        "luma_meta.json",
        "prefs.json",
        "GPUCache",
        "ShaderCache",
    ]
    .iter()
    .any(|s| name.eq_ignore_ascii_case(s))
}

/// Check every ancestor, including sessions/<id>, before entering an allow-listed root.
/// Remove directories only when empty, so a skipped entry can never be deleted recursively.
pub(crate) fn visit_cache(data_dir: &Path, id: u32, remove: bool) -> (usize, u64) {
    let root = data_dir.join("sessions");
    let session = root.join(id.to_string());
    let mut files = 0;
    let mut bytes = 0u64;
    if ![data_dir, &root, &session]
        .iter()
        .all(|p| plain(p).is_some_and(|m| m.is_dir()))
    {
        return (0, 0);
    }
    for rel in ALLOWED {
        let mut dir = session.clone();
        if !rel.split('/').all(|part| {
            dir.push(part);
            plain(&dir).is_some_and(|m| m.is_dir())
        }) {
            continue;
        }
        let mut pending = vec![(dir, false)];
        while let Some((path, visited)) = pending.pop() {
            let Some(meta) = plain(&path) else { continue };
            if meta.is_file() {
                if !remove || fs::remove_file(&path).is_ok() {
                    files += 1;
                    bytes = bytes.saturating_add(meta.len());
                }
            } else if meta.is_dir() {
                if visited {
                    let _ = fs::remove_dir(path);
                } else if let Ok(entries) = fs::read_dir(&path) {
                    if remove {
                        pending.push((path, true));
                    }
                    for entry in entries.flatten() {
                        if !protected(&entry.file_name().to_string_lossy()) {
                            pending.push((entry.path(), false));
                        }
                    }
                }
            }
        }
    }
    (files, bytes)
}

// Use the minimal library projection so a scan never clones profile credentials.
pub fn scan_profiles_cache(
    data_dir: &Path,
    profiles: &[(u32, String)],
    running_ids: &HashSet<u32>,
) -> CacheScanReport {
    let mut out = CacheScanReport::default();
    for (id, name) in profiles {
        let running = running_ids.contains(id);
        let (file_count, reclaimable_bytes) = if running {
            out.running_skipped += 1;
            (0, 0)
        } else {
            visit_cache(data_dir, *id, false)
        };
        out.total_files += file_count;
        out.total_reclaimable_bytes = out
            .total_reclaimable_bytes
            .saturating_add(reclaimable_bytes);
        out.profiles.push(ProfileCacheSummary {
            profile_id: *id,
            profile_name: name.clone(),
            running,
            reclaimable_bytes,
            file_count,
        });
    }
    out
}

pub fn clean_profiles_cache(
    data_dir: &Path,
    profiles: &[(u32, String)],
    running_ids: &HashSet<u32>,
    target_profile_id: Option<u32>,
) -> Result<CacheCleanReport> {
    let mut out = CacheCleanReport::default();
    for (id, _) in profiles {
        if target_profile_id.is_some_and(|target| target != *id) {
            continue;
        }
        if running_ids.contains(id) {
            out.running_skipped += 1;
            continue;
        }
        out.profiles_scanned += 1;
        let (files, bytes) = visit_cache(data_dir, *id, true);
        out.profiles_cleaned += usize::from(files > 0);
        out.files_removed += files;
        out.reclaimed_bytes = out.reclaimed_bytes.saturating_add(bytes);
    }
    if target_profile_id.is_some() && out.profiles_scanned + out.running_skipped == 0 {
        return Err("找不到指定窗口".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seed(path: &Path) -> Result<()> {
        fs::create_dir_all(path.parent().ok_or("parent")?)?;
        fs::write(path, b"keep")?;
        Ok(())
    }

    #[test]
    fn cache_cleaner_uses_only_stopped_allowlisted_paths() -> Result<()> {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let one = root.join("sessions/1");
        let profiles = [(1, "one".into()), (2, "two".into()), (3, "three".into())];
        let running = HashSet::from([2]);
        let safe = [
            "Default/Cookies",
            "Default/Network/Cookies",
            "Default/Local Storage/db",
            "Default/IndexedDB/data",
            "Default/Session Storage/data",
            "Default/Preferences",
            "Default/Login Data",
            "Default/Web Data",
            "Default/Bookmarks",
            "Default/Extensions/id",
            "Default/Local Extension Settings/id",
            "luma_meta.json",
            "prefs.json",
            "Default/GPUCache/a",
            "GPUCache/a",
            "ShaderCache/a",
            "Default/ShaderCache/a",
            "Default/Cache/other",
            "Crashpad/settings.dat",
            "Default/Code Cache/Network/token",
        ];
        for path in safe {
            seed(&one.join(path))?;
        }
        for dir in ALLOWED {
            seed(&one.join(dir).join("nested/file"))?;
        }
        let live = root.join("sessions/2/Default/Code Cache/live");
        let other = root.join("sessions/3/BrowserMetrics/data");
        seed(&live)?;
        seed(&other)?;
        let scan = scan_profiles_cache(&root, &profiles, &running);
        assert_eq!(
            (
                scan.total_files,
                scan.total_reclaimable_bytes,
                scan.running_skipped
            ),
            (11, 44, 1)
        );
        assert!(scan.profiles[1].running);
        assert_eq!(scan.profiles[1].file_count, 0);
        assert!(clean_profiles_cache(&root, &profiles, &running, Some(99)).is_err());
        let skipped = clean_profiles_cache(&root, &profiles, &running, Some(2))?;
        assert_eq!((skipped.running_skipped, skipped.files_removed), (1, 0));
        let report = clean_profiles_cache(&root, &profiles, &running, Some(1))?;
        assert_eq!(
            (
                report.profiles_scanned,
                report.profiles_cleaned,
                report.files_removed,
                report.reclaimed_bytes
            ),
            (1, 1, 10, 40)
        );
        assert!(other.is_file());
        let rest = clean_profiles_cache(&root, &profiles, &running, None)?;
        assert_eq!((rest.files_removed, rest.running_skipped), (1, 1));
        for path in safe {
            assert_eq!(fs::read(one.join(path))?, b"keep");
        }
        assert_eq!(fs::read(live)?, b"keep");
        assert_eq!(
            scan_profiles_cache(&root, &profiles, &running).total_files,
            0
        );
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
