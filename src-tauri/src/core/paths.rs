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

#[cfg(test)]
mod tests {
    use super::*;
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
