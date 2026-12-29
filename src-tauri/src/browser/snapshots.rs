//! Environment Time-Machine Snapshots:
//! Captures point-in-time profile state (46-item fingerprint, DPAPI-protected proxy binding,
//! network rules, cookies, and open tabs) with SHA-256 tamper protection for 1-click rollback.
use crate::browser::cookies::CookieItem;
use crate::core::{
    model::{ProfileConfig, label, now},
    vault::{self, Result},
};
use crate::extensions::hub::{reject_link, safe_component};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileSnapshotMeta {
    pub id: String,
    pub profile_id: u32,
    pub label: String,
    pub created_at: u64,
    pub runtime: String,
    pub os: String,
    pub seed: u64,
    pub has_proxy: bool,
    pub cookie_count: usize,
    pub tab_count: usize,
    pub sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SnapshotPayload {
    pub config: ProfileConfig,
    pub cookies: Vec<CookieItem>,
    pub urls: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    private: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SnapshotEnvelope {
    pub meta: ProfileSnapshotMeta,
    pub payload: SnapshotPayload,
}

#[derive(Clone, Debug)]
pub struct RestoredSnapshot {
    pub meta: ProfileSnapshotMeta,
    pub config: ProfileConfig,
    pub cookies: Vec<CookieItem>,
    pub urls: Vec<String>,
}

fn snapshots_dir(data_dir: &Path, profile_id: u32) -> Result<PathBuf> {
    crate::core::paths::managed(
        data_dir,
        &Path::new("snapshots").join(profile_id.to_string()),
    )
}

fn read_snapshot(path: &Path) -> Result<SnapshotEnvelope> {
    use std::io::Read;
    const LIMIT: u64 = 64 * 1024 * 1024;
    reject_link(path)?;
    let mut raw = zeroize::Zeroizing::new(Vec::new());
    fs::File::open(path)?
        .take(LIMIT + 1)
        .read_to_end(&mut raw)?;
    if raw.len() as u64 > LIMIT {
        return Err("快照超过容量上限".into());
    }
    Ok(serde_json::from_slice(&raw)?)
}

fn check_snap_id(id: &str) -> Result<()> {
    if id.is_empty()
        || id.len() > 80
        || !safe_component(id)
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Err("快照编号无效".into());
    }
    Ok(())
}

fn payload_sha256(payload: &SnapshotPayload) -> Result<String> {
    let bytes = serde_json::to_vec(payload)?;
    let digest = Sha256::digest(&bytes);
    use std::fmt::Write as _;
    let mut hex = String::with_capacity(64);
    for b in digest {
        let _ = write!(hex, "{b:02x}");
    }
    Ok(hex)
}

pub fn create_snapshot(
    data_dir: &Path,
    profile_id: u32,
    snap_label: &str,
    config: &ProfileConfig,
    cookies: Vec<CookieItem>,
    urls: Vec<String>,
) -> Result<ProfileSnapshotMeta> {
    let clean_label = if snap_label.trim().is_empty() {
        format!("快照 {}", now())
    } else {
        label(snap_label, 48, true)?
    };
    let mut protected_cfg = config.clone();
    let has_proxy = !protected_cfg.proxy.trim().is_empty();
    if has_proxy {
        protected_cfg.proxy = vault::protect_proxy_if_secret(&protected_cfg.proxy)?;
    }

    let cookie_count = cookies.len();
    let tab_count = urls.len();
    let private = if cookies.is_empty() && urls.is_empty() {
        None
    } else {
        let plain = zeroize::Zeroizing::new(serde_json::to_string(&(&cookies, &urls))?);
        Some(vault::protect_string(&plain)?)
    };
    let payload = SnapshotPayload {
        config: protected_cfg,
        cookies: vec![],
        urls: vec![],
        private,
    };
    let sha256 = payload_sha256(&payload)?;
    let ts = now();
    let id = format!("snap-{ts}-{}", uuid::Uuid::new_v4().simple());
    let meta = ProfileSnapshotMeta {
        id: id.clone(),
        profile_id,
        label: clean_label,
        created_at: ts,
        runtime: config.runtime.clone(),
        os: config.fingerprint.os.clone(),
        seed: config.fingerprint.seed,
        has_proxy,
        cookie_count,
        tab_count,
        sha256,
    };

    let dir = snapshots_dir(data_dir, profile_id)?;
    fs::create_dir_all(&dir)?;
    reject_link(&dir)?;
    let dest = dir.join(format!("{id}.json"));
    let bytes = serde_json::to_vec_pretty(&SnapshotEnvelope {
        meta: meta.clone(),
        payload,
    })?;
    if bytes.len() > 64 * 1024 * 1024 {
        return Err("快照超过容量上限".into());
    }
    crate::core::storage::atomic_write(&dest, &bytes)?;
    Ok(meta)
}

pub fn list_snapshots(data_dir: &Path, profile_id: u32) -> Vec<ProfileSnapshotMeta> {
    let Ok(dir) = snapshots_dir(data_dir, profile_id) else {
        return vec![];
    };
    if !dir.is_dir() || reject_link(&dir).is_err() {
        return Vec::new();
    }
    let Ok(rd) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        if p.extension().is_none_or(|e| e != "json") || reject_link(&p).is_err() {
            continue;
        }
        if let Ok(env) = read_snapshot(&p)
            && env.meta.profile_id == profile_id
            && p.file_stem().is_some_and(|id| id == env.meta.id.as_str())
        {
            out.push(env.meta);
        }
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.created_at));
    out
}

pub fn load_snapshot_for_restore(
    data_dir: &Path,
    profile_id: u32,
    snap_id: &str,
) -> Result<RestoredSnapshot> {
    check_snap_id(snap_id)?;
    let path = snapshots_dir(data_dir, profile_id)?.join(format!("{snap_id}.json"));
    if !path.is_file() {
        return Err("找不到指定的快照文件".into());
    }
    let mut env = read_snapshot(&path)?;
    if env.meta.id != snap_id || env.meta.profile_id != profile_id {
        return Err("快照与目标窗口不匹配".into());
    }
    let actual_sha = payload_sha256(&env.payload)?;
    if !actual_sha.eq_ignore_ascii_case(&env.meta.sha256) {
        return Err("快照文件 SHA-256 校验失败，内容可能已损坏或被篡改".into());
    }
    if !env.payload.config.proxy.trim().is_empty() {
        env.payload.config.proxy = vault::unprotect_proxy_if_secret(&env.payload.config.proxy)?;
    }
    if let Some(cipher) = env.payload.private.take() {
        if !vault::is_protected(&cipher) {
            return Err("快照加密数据无效".into());
        }
        let plain = zeroize::Zeroizing::new(vault::unprotect_string(&cipher)?);
        (env.payload.cookies, env.payload.urls) = serde_json::from_str(&plain)?;
    }
    env.payload.config.normalize()?;
    Ok(RestoredSnapshot {
        meta: env.meta,
        config: env.payload.config,
        cookies: env.payload.cookies,
        urls: env.payload.urls,
    })
}

pub fn delete_snapshot(data_dir: &Path, profile_id: u32, snap_id: &str) -> Result<bool> {
    check_snap_id(snap_id)?;
    let path = snapshots_dir(data_dir, profile_id)?.join(format!("{snap_id}.json"));
    if !path.is_file() {
        return Ok(false);
    }
    reject_link(&path)?;
    fs::remove_file(&path)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_preserves_v5_integer_memory_and_fractional_values() -> Result<()> {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let mut cfg = ProfileConfig {
            name: "Memory".into(),
            ..Default::default()
        };
        cfg.fingerprint.seed = 42;
        for memory in [0., 2., 4., 8., 16., 32., 0.25, 0.5, 1.] {
            cfg.fingerprint.device_memory = memory;
            let meta = create_snapshot(&root, 1, "test", &cfg, vec![], vec![])?;
            let path = snapshots_dir(&root, 1)?.join(format!("{}.json", meta.id));
            let payload = read_snapshot(&path)?.payload;
            // A round trip alone could pass with a new, incompatible digest.
            let canonical = serde_json::to_string(&payload)?;
            assert!(canonical.contains(&format!(r#""deviceMemory":{memory},"#)));
            let restored = load_snapshot_for_restore(&root, 1, &meta.id)?;
            assert_eq!(restored.config.fingerprint.device_memory, memory);
            assert_eq!(restored.config.fingerprint.seed, 42);
        }
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn snapshots_are_bound_to_window_and_filename() -> Result<()> {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let meta = create_snapshot(&root, 1, "test", &ProfileConfig::default(), vec![], vec![])?;
        let other = snapshots_dir(&root, 2)?;
        fs::create_dir_all(&other)?;
        let name = format!("{}.json", meta.id);
        fs::copy(snapshots_dir(&root, 1)?.join(&name), other.join(name))?;
        assert!(list_snapshots(&root, 2).is_empty());
        assert!(load_snapshot_for_restore(&root, 2, &meta.id).is_err());
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn snapshot_create_dpapi_proxy_verify_tamper_and_restore() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("luma-v4-snap-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir)?;

        let mut cfg = ProfileConfig {
            name: "VIP 店铺".into(),
            proxy: "socks5://alice:secret999@127.0.0.1:1080".into(),
            ..Default::default()
        };
        cfg.fingerprint.seed = 99887766;
        let meta = create_snapshot(
            &dir,
            3,
            "养号完成基线",
            &cfg,
            vec![CookieItem {
                name: "sid".into(),
                value: "tok".into(),
                domain: "example.com".into(),
                path: "/".into(),
                expires: None,
                http_only: true,
                secure: true,
                same_site: "lax".into(),
            }],
            vec!["https://example.com/dashboard".into()],
        )?;
        assert_eq!(meta.cookie_count, 1);
        assert_eq!(meta.tab_count, 1);
        assert!(meta.has_proxy);

        // Verify plaintext password is NOT stored on disk in snapshot file!
        let snap_path = snapshots_dir(&dir, 3)?.join(format!("{}.json", meta.id));
        let disk_raw = fs::read_to_string(&snap_path)?;
        assert!(!disk_raw.contains("secret999"));
        assert!(!disk_raw.contains("example.com/dashboard") && !disk_raw.contains("\"tok\""));

        let list = list_snapshots(&dir, 3);
        assert_eq!(list.len(), 1);

        let restored = load_snapshot_for_restore(&dir, 3, &meta.id)?;
        assert_eq!(
            restored.config.proxy,
            "socks5://alice:secret999@127.0.0.1:1080"
        );
        assert_eq!(restored.config.fingerprint.seed, 99887766);
        assert_eq!(restored.cookies.len(), 1);
        assert_eq!(restored.urls[0], "https://example.com/dashboard");

        // Tamper detection must reject modified payload
        let tampered = disk_raw.replace("99887766", "11111111");
        fs::write(&snap_path, tampered)?;
        assert!(load_snapshot_for_restore(&dir, 3, &meta.id).is_err());

        assert!(delete_snapshot(&dir, 3, &meta.id)?);
        assert!(list_snapshots(&dir, 3).is_empty());
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }
}
