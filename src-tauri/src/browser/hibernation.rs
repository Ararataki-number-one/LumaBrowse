//! Smart Memory Hibernation store:
//! Persists open tab lists & launch mode of hibernated browser windows into `<data_dir>/hibernated.json`
//! so their OS processes can be cleanly terminated (freeing 100% RAM) and restored in 1 click.
use crate::browser::engines::LaunchMode;
use crate::core::vault::Result;
use crate::core::{storage::atomic_write, transaction::Gate};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};
static WRITER: Gate = Gate::new();

const FILE_NAME: &str = "hibernated.json";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HibernatedProfile {
    pub profile_id: u32,
    pub profile_name: String,
    pub hibernated_at: u64,
    pub urls: Vec<String>,
    #[serde(default)]
    pub launch_mode: LaunchMode,
    #[serde(default)]
    pub freed_memory_bytes: u64,
    #[serde(default)]
    pub reason: String,
}

pub fn load_hibernated(data_dir: &Path) -> Vec<HibernatedProfile> {
    let path = data_dir.join(FILE_NAME);
    let Ok(raw) = fs::read(&path) else {
        return Vec::new();
    };
    serde_json::from_slice(&raw).unwrap_or_default()
}

pub fn save_hibernated(data_dir: &Path, items: &[HibernatedProfile]) -> Result<()> {
    let _turn = WRITER.reserve();
    store(data_dir, items)
}
fn store(data_dir: &Path, items: &[HibernatedProfile]) -> Result<()> {
    atomic_write(
        &data_dir.join(FILE_NAME),
        &serde_json::to_vec_pretty(items)?,
    )
}

pub fn upsert_hibernated(
    data_dir: &Path,
    entry: HibernatedProfile,
) -> Result<Vec<HibernatedProfile>> {
    let _turn = WRITER.reserve();
    let mut list = load_hibernated(data_dir);
    list.retain(|x| x.profile_id != entry.profile_id);
    list.insert(0, entry);
    store(data_dir, &list)?;
    Ok(list)
}

pub fn take_hibernated(data_dir: &Path, profile_id: u32) -> Result<Option<HibernatedProfile>> {
    let _turn = WRITER.reserve();
    let mut list = load_hibernated(data_dir);
    let pos = list.iter().position(|x| x.profile_id == profile_id);
    let Some(idx) = pos else {
        return Ok(None);
    };
    let removed = list.remove(idx);
    store(data_dir, &list)?;
    Ok(Some(removed))
}

/// A slow navigation must not consume a newer hibernation of the same profile.
pub(crate) fn complete_wake(data_dir: &Path, entry: &HibernatedProfile) -> Result<bool> {
    remove_matching(data_dir, |item| item == entry)
}

pub fn remove_hibernated(data_dir: &Path, profile_id: u32) -> Result<bool> {
    remove_matching(data_dir, |item| item.profile_id == profile_id)
}

fn remove_matching(data_dir: &Path, matches: impl Fn(&HibernatedProfile) -> bool) -> Result<bool> {
    let _turn = WRITER.reserve();
    let mut list = load_hibernated(data_dir);
    let before = list.len();
    list.retain(|x| !matches(x));
    if list.len() != before {
        store(data_dir, &list)?;
        return Ok(true);
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_hibernation_keeps_all_profiles() -> Result<()> {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        std::thread::scope(|s| {
            for id in 1..=8 {
                let root = &dir;
                s.spawn(move || {
                    upsert_hibernated(
                        root,
                        HibernatedProfile {
                            profile_id: id,
                            profile_name: id.to_string(),
                            urls: vec![],
                            hibernated_at: 1,
                            launch_mode: LaunchMode::Headless,
                            freed_memory_bytes: 0,
                            reason: String::new(),
                        },
                    )
                    .unwrap()
                });
            }
        });
        assert_eq!(load_hibernated(&dir).len(), 8);
        fs::remove_dir_all(dir)?;
        Ok(())
    }
    #[test]
    fn hibernated_store_roundtrip_and_take() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("luma-v4-hib-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir)?;

        let entry = HibernatedProfile {
            profile_id: 7,
            profile_name: "Shop 07".into(),
            hibernated_at: 1_700_000_000,
            urls: vec![
                "https://example.com/a".into(),
                "https://example.org/b".into(),
            ],
            launch_mode: LaunchMode::Headless,
            freed_memory_bytes: 256 * 1024 * 1024,
            reason: "manual".into(),
        };
        let mut stale = entry.clone();
        stale.hibernated_at -= 1;
        let list = upsert_hibernated(&dir, entry)?;
        assert!(!complete_wake(&dir, &stale)?);
        assert_eq!(list.len(), 1);
        assert_eq!(load_hibernated(&dir)[0].urls.len(), 2);

        let taken = take_hibernated(&dir, 7)?;
        assert!(taken.is_some());
        assert_eq!(taken.unwrap().launch_mode, LaunchMode::Headless);
        assert!(load_hibernated(&dir).is_empty());

        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }
}
