//! Atomic control endpoint publication for local clients and cleanup on shutdown.

use super::auth::{generate_token, valid_token};
use crate::core::vault::Result;
use std::{fs, path::Path};

pub fn write_runtime_file(root: &Path, port: u16, token: &str) -> Result<()> {
    if port == 0 || !valid_token(token) {
        return Err("无效的本机控制接口配置".into());
    }
    fs::create_dir_all(root)?;
    let temp = root.join(format!(".control_api.{}.tmp", generate_token()?));
    let mut file = fs::File::create_new(&temp)?;
    let result = (|| -> Result<()> {
        #[derive(serde::Serialize)]
        struct RuntimeFile<'a> {
            port: u16,
            token: &'a str,
        }
        serde_json::to_writer(&mut file, &RuntimeFile { port, token })?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, root.join("control_api.json"))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

pub fn remove_runtime_file(root: &Path) {
    let _ = fs::remove_file(root.join("control_api.json"));
}
