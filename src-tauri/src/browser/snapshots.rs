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
    fs::{self, File},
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

fn snapshots_dir(data_dir: &Path, profile_id: u32) -> PathBuf {
    data_dir.join("snapshots").join(profile_id.to_string())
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

    let payload = SnapshotPayload {
        config: protected_cfg,
        cookies,
        urls,
    };
    let sha256 = payload_sha256(&payload)?;
    let ts = now();
    let id = format!("snap-{ts}-{:06x}", (ts ^ u64::from(profile_id)) & 0xff_ffff);
    let meta = ProfileSnapshotMeta {
        id: id.clone(),
        profile_id,
        label: clean_label,
        created_at: ts,
        runtime: config.runtime.clone(),
        os: config.fingerprint.os.clone(),
        seed: config.fingerprint.seed,
        has_proxy,
        cookie_count: payload.cookies.len(),
        tab_count: payload.urls.len(),
        sha256,
    };

    let dir = snapshots_dir(data_dir, profile_id);
    fs::create_dir_all(&dir)?;
    reject_link(&dir)?;
    let dest = dir.join(format!("{id}.json"));
    let tmp = dir.join(format!(".{id}.tmp"));
    let mut file = File::create(&tmp)?;
    serde_json::to_writer_pretty(
        &mut file,
        &SnapshotEnvelope {
            meta: meta.clone(),
            payload,
        },
    )?;
    file.sync_all()?;
    drop(file);
    fs::rename(&tmp, &dest)?;
    Ok(meta)
}

pub fn list_snapshots(data_dir: &Path, profile_id: u32) -> Vec<ProfileSnapshotMeta> {
    let dir = snapshots_dir(data_dir, profile_id);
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
        if let Ok(raw) = fs::read(&p)
            && let Ok(env) = serde_json::from_slice::<SnapshotEnvelope>(&raw)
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
    let path = snapshots_dir(data_dir, profile_id).join(format!("{snap_id}.json"));
    if !path.is_file() {
        return Err("找不到指定的快照文件".into());
    }
    reject_link(&path)?;
    let raw = fs::read(&path)?;
    let mut env: SnapshotEnvelope = serde_json::from_slice(&raw)?;
    let actual_sha = payload_sha256(&env.payload)?;
    if !actual_sha.eq_ignore_ascii_case(&env.meta.sha256) {
        return Err("快照文件 SHA-256 校验失败，内容可能已损坏或被篡改".into());
    }
    if !env.payload.config.proxy.trim().is_empty() {
        env.payload.config.proxy = vault::unprotect_proxy_if_secret(&env.payload.config.proxy)?;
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
    let path = snapshots_dir(data_dir, profile_id).join(format!("{snap_id}.json"));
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
        let snap_path = snapshots_dir(&dir, 3).join(format!("{}.json", meta.id));
        let disk_raw = fs::read_to_string(&snap_path)?;
        assert!(!disk_raw.contains("secret999"));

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
