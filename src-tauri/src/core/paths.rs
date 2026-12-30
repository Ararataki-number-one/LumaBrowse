//! Validate existing components before descending into managed storage.
//! Missing components are allowed for creation, other metadata errors are fatal.
use crate::core::Result;
use std::{
    fs,
    io::ErrorKind,
    os::windows::fs::MetadataExt,
    path::{Component, Path, PathBuf},
};

pub fn plain_or_absent(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_attributes() & 0x400 != 0 => Err("不支持符号链接或目录联接".into()),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}
pub fn managed(root: &Path, relative: &Path) -> Result<PathBuf> {
    plain_or_absent(root)?;
    let mut path = root.to_owned();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err("无效的相对路径".into());
        };
        if name.to_string_lossy().contains(':') {
            return Err("无效的文件名".into());
        }
        path.push(name);
        plain_or_absent(&path)?;
    }
    Ok(path)
}

/// Read an optional regular file after checking all parents with `managed`.
/// Check the opened handle too and cap the read even if the file grows.
pub(crate) fn read_optional(path: &Path, max: usize) -> Result<Option<Vec<u8>>> {
    use std::{io::Read, os::windows::fs::OpenOptionsExt};
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    let file = match fs::File::options()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
    {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.file_attributes() & 0x400 != 0 {
        return Err("仅支持普通文件".into());
    }
    if metadata.len() > max as u64 {
        return Err("本地数据文件过大".into());
    }
    let mut bytes = Vec::new();
    file.take((max as u64).saturating_add(1))
        .read_to_end(&mut bytes)?;
    if bytes.len() > max {
        return Err("本地数据文件过大".into());
    }
    Ok(Some(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn optional_files_distinguish_absent_invalid_and_exact_limit() -> Result<()> {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir(&root)?;
        let file = managed(&root, Path::new("regular"))?;
        assert_eq!(read_optional(&file, 3)?, None);
        fs::write(&file, b"abc")?;
        assert_eq!(read_optional(&file, 3)?.as_deref(), Some(&b"abc"[..]));
        assert!(read_optional(&file, 2).is_err());
        assert!(read_optional(&root, 3).is_err());
        fs::remove_dir_all(root)?;
        Ok(())
    }
    #[test]
    fn rejects_junction_before_descending() -> Result<()> {
        use std::os::windows::process::CommandExt;
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let target = root.join("target");
        fs::create_dir_all(&target)?;
        let status = std::process::Command::new("cmd.exe")
            .args(["/d", "/c", "mklink", "/J", "snapshots", "target"])
            .current_dir(&root)
            .creation_flags(0x08000000)
            .output()?;
        assert!(status.status.success());
        let check = managed(&root, Path::new("snapshots/1/data.json"));
        fs::remove_dir(root.join("snapshots"))?;
        fs::remove_dir_all(root)?;
        assert!(check.is_err());
        Ok(())
    }
}
