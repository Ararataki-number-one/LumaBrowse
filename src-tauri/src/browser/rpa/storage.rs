//! Serialize read-modify-write. Invalid files are never replaced by an empty list.
use super::types::RpaMacro;
use crate::core::{
    Result,
    clock::now,
    paths::{managed, read_optional},
    storage::atomic_write,
    transaction::Gate,
    validation::label,
};
use std::path::Path;

const MACROS_FILE: &str = "rpa_macros.json";
const LIMIT: usize = 4 * 1024 * 1024;
static WRITER: Gate = Gate::new();

fn validate(item: &RpaMacro) -> Result<()> {
    if !(1..=64).contains(&item.steps.len()) {
        return Err("宏脚本需包含 1～64 个步骤".into());
    }
    label(&item.id, 128, true)?;
    label(&item.name, 48, true)?;
    label(&item.description, 160, false)?;
    Ok(())
}

pub fn load_macros(data_dir: &Path) -> Result<Vec<RpaMacro>> {
    let path = managed(data_dir, Path::new(MACROS_FILE))?;
    let Some(raw) = read_optional(&path, LIMIT)? else {
        return Ok(Vec::new());
    };
    let list: Vec<RpaMacro> =
        serde_json::from_slice(&raw).map_err(|_| "宏文件损坏，已保留原文件")?;
    if list.len() > 64 {
        return Err("宏文件超过 64 项".into());
    }
    let mut ids = std::collections::HashSet::new();
    for item in &list {
        validate(item)?;
        if !ids.insert(&item.id) {
            return Err("宏脚本编号重复，已保留原文件".into());
        }
    }
    Ok(list)
}

fn persist(data_dir: &Path, list: &[RpaMacro]) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(list)?;
    if bytes.len() > LIMIT {
        return Err("宏文件不能超过 4 MiB".into());
    }
    atomic_write(&managed(data_dir, Path::new(MACROS_FILE))?, &bytes)
}

pub fn save_macro(data_dir: &Path, mut item: RpaMacro) -> Result<RpaMacro> {
    item.name = label(&item.name, 48, true)?;
    item.description = label(&item.description, 160, false)?;
    if item.id.trim().is_empty() {
        item.id = format!("macro-{}", uuid::Uuid::new_v4());
    }
    validate(&item)?;
    let _writer = WRITER.reserve();
    let mut list = load_macros(data_dir)?;
    item.updated_at = now();
    list.retain(|m| m.id != item.id);
    if list.len() >= 64 {
        return Err("已保存 64 个宏脚本，请先删除不再使用的脚本".into());
    }
    list.insert(0, item.clone());
    persist(data_dir, &list)?;
    Ok(item)
}

pub fn delete_macro(data_dir: &Path, macro_id: &str) -> Result<bool> {
    let _writer = WRITER.reserve();
    let mut list = load_macros(data_dir)?;
    let before = list.len();
    list.retain(|m| m.id != macro_id);
    if list.len() == before {
        return Ok(false);
    }
    persist(data_dir, &list)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::rpa::RpaStep;
    use std::fs;

    #[test]
    fn simultaneous_saves_and_invalid_or_full_storage_never_drop_items() -> Result<()> {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let file = root.join(MACROS_FILE);
        let item = RpaMacro {
            id: String::new(),
            name: "fixture".into(),
            description: String::new(),
            steps: vec![RpaStep::Sleep { ms: 0 }],
            updated_at: 0,
        };
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    save_macro(&root, item.clone()).unwrap();
                });
            }
        });
        let mut list = load_macros(&root)?;
        assert_eq!(list.len(), 8);
        for n in list.len()..64 {
            list.push(RpaMacro {
                id: format!("fixture-{n}"),
                ..item.clone()
            });
        }
        persist(&root, &list)?;
        let intact = fs::read(&file)?;
        assert!(save_macro(&root, item.clone()).is_err());
        assert_eq!(fs::read(&file)?, intact);
        assert!(save_macro(&root, list[1].clone()).is_ok());
        fs::write(&file, b"{")?;
        assert!(save_macro(&root, item.clone()).is_err());
        assert!(delete_macro(&root, "anything").is_err());
        assert_eq!(fs::read(&file)?, b"{");
        fs::File::create(&file)?.set_len(LIMIT as u64 + 1)?;
        assert!(save_macro(&root, item).is_err());
        assert_eq!(fs::metadata(&file)?.len(), LIMIT as u64 + 1);
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
