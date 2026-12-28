//! Pure-Rust ACID `redb` transactional persistence, atomic public snapshot, and lossless v1.2 migration.
use crate::accounts::PlatformAccount;
use crate::browser::fingerprint::FingerprintConfig;
use crate::core::model::{
    Library, LiveSession, Profile, ProfileConfig, Route, normalize_runtime, now,
};
use crate::core::vault::{self, Result};
use crate::extensions::hub::ExtensionEntry;
use redb::{Database, TableDefinition};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

const STATE_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("luma_state");
const KEY_LIBRARY: &str = "library_v2";
const KEY_LIVE_SESSION: &str = "live_session_v2";

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct RawProfileConfigProxy {
    proxy: String,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct RawProfileProxy {
    config: RawProfileConfigProxy,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct RawRouteAddr {
    address: String,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct RawAccountSecrets {
    password: String,
    totp_secret: String,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct RawPrefsSecrets {
    quick: RawProfileConfigProxy,
    api_token: String,
}

/// Lightweight serde projection for `verify_redb_dpapi_health`: skips deserializing
/// 1,000+ full 46-field `FingerprintConfig` objects while auditing every DPAPI ciphertext.
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct RawSecretsProjection {
    profiles: Vec<RawProfileProxy>,
    routes: Vec<RawRouteAddr>,
    accounts: Vec<RawAccountSecrets>,
    prefs: RawPrefsSecrets,
}

#[derive(Debug)]
pub struct NeedsRecovery;
impl std::fmt::Display for NeedsRecovery {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("database recovery required")
    }
}
impl std::error::Error for NeedsRecovery {}
// Stream encrypted rows one at a time. The ordinary case borrows the full
// profile (including fingerprints, bookmarks and tab history) unchanged.
struct Rows<'a, T>(&'a [T], fn(&T) -> Result<Option<T>>);
impl<T: Serialize> Serialize for Rows<'_, T> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        use serde::ser::{Error, SerializeSeq};
        let mut seq = s.serialize_seq(Some(self.0.len()))?;
        for row in self.0 {
            let protected =
                (self.1)(row).map_err(|_| S::Error::custom("DPAPI protection failed"))?;
            seq.serialize_element(protected.as_ref().unwrap_or(row))?;
        }
        seq.end()
    }
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StoredLibrary<'a> {
    profiles: Rows<'a, Profile>,
    next_id: u32,
    groups: &'a [String],
    templates: Rows<'a, ProfileConfig>,
    routes: Rows<'a, Route>,
    accounts: Rows<'a, PlatformAccount>,
    deleted_accounts: &'a BTreeMap<String, i64>,
    extensions: &'a [ExtensionEntry],
    prefs: crate::core::model::Preferences,
    version: u32,
}
pub(crate) struct PreparedLibrary {
    bytes: Vec<u8>,
    snapshot: Vec<u8>,
}
pub struct Storage {
    dir: PathBuf,
    db: Database,
}

const RESTORE: &str = "cloud_restore";
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RestoreJournal {
    restore_id: String,
    status: String,
    before: Vec<(String, Option<String>)>,
}
pub(crate) struct RestorePlan {
    pub id: String,
    pub files: Vec<(String, Vec<u8>)>,
}
impl Storage {
    fn journal(&self) -> Result<Option<RestoreJournal>> {
        let tx = self.db.begin_read()?;
        let table = tx.open_table(STATE_TABLE)?;
        table
            .get(RESTORE)?
            .map(|v| Ok(serde_json::from_slice(v.value())?))
            .transpose()
    }
    fn checkpoint(&self, j: &RestoreJournal) -> Result<()> {
        let tx = self.db.begin_write()?;
        tx.open_table(STATE_TABLE)?
            .insert(RESTORE, serde_json::to_vec(j)?.as_slice())?;
        tx.commit()?;
        Ok(())
    }
    pub(crate) fn restore_status(&self) -> Result<Option<Value>> {
        Ok(self
            .journal()?
            .map(|j| serde_json::json!({"restoreId":j.restore_id,"status":j.status})))
    }
    pub(crate) fn mark_partial(&self, id: &str) -> Result<()> {
        if let Some(mut j) = self.journal()?
            && j.restore_id == id
            && j.status == "Committed"
        {
            j.status = "Partial".into();
            self.checkpoint(&j)?;
        }
        Ok(())
    }
    fn recover_restore(&self) -> Result<()> {
        use base64::{Engine, engine::general_purpose::STANDARD};
        let Some(mut journal) = self.journal()? else {
            return Ok(());
        };
        if journal.status != "RetryRequired" {
            return Ok(());
        }
        for (name, old) in journal.before.iter().rev() {
            let path = self.dir.join(name);
            if !matches!(
                name.as_str(),
                "public_snapshot.json"
                    | "quota_pool.dpapi"
                    | "workbench_state.json"
                    | "workbench_sync_state.json"
            ) && !name
                .strip_prefix("pending_cookies/")
                .and_then(|s| s.strip_suffix(".dpapi"))
                .is_some_and(|s| s.parse::<u32>().is_ok())
            {
                return Err("invalid restore journal".into());
            }
            match old {
                Some(encoded) => {
                    let bytes = STANDARD.decode(encoded)?;
                    if fs::read(&path).ok().as_ref() != Some(&bytes) {
                        atomic_write(&path, &bytes)?;
                    }
                }
                None => match fs::remove_file(&path) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(e.into()),
                },
            }
        }
        journal.before.clear();
        journal.status = "RolledBack".into();
        self.checkpoint(&journal)
    }
    /// File before-images are durable before the first replacement. Library
    /// and the final status share a single redb commit, including on restart.
    pub(crate) fn commit_restore(
        &self,
        lib: &Library,
        mut plan: RestorePlan,
        fault: Option<(usize, bool)>,
    ) -> Result<&'static str> {
        use base64::{Engine, engine::general_purpose::STANDARD};
        self.recover_restore()?;
        let bytes = Self::library_bytes(lib)?;
        plan.files
            .push(("public_snapshot.json".into(), lib.public_bytes()?));
        let mut journal = RestoreJournal {
            restore_id: plan.id,
            status: "RetryRequired".into(),
            before: vec![],
        };
        for (name, _) in &plan.files {
            let old = match fs::read(self.dir.join(name)) {
                Ok(b) => Some(STANDARD.encode(b)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(e.into()),
            };
            journal.before.push((name.clone(), old));
        }
        self.checkpoint(&journal)?;
        let commit = (|| -> Result<()> {
            for (i, (name, data)) in plan.files.iter().enumerate() {
                atomic_write(&self.dir.join(name), data)?;
                if fault.is_some_and(|(at, _)| at == i) {
                    return Err("restore interrupted".into());
                }
            }
            let tx = self.db.begin_write()?;
            journal.status = "Committed".into();
            journal.before.clear();
            {
                let mut table = tx.open_table(STATE_TABLE)?;
                table.insert(KEY_LIBRARY, bytes.as_slice())?;
                table.insert(RESTORE, serde_json::to_vec(&journal)?.as_slice())?;
            }
            tx.commit()?;
            Ok(())
        })();
        if commit.is_ok() {
            return Ok("Committed");
        }
        #[cfg(test)]
        if matches!(fault, Some((_, true))) {
            return Ok("RetryRequired");
        }
        if self.recover_restore().is_err() {
            return Ok("RetryRequired");
        }
        Ok(
            if self.journal()?.is_some_and(|j| j.status == "Committed") {
                "Committed"
            } else {
                "RolledBack"
            },
        )
    }
}

impl Storage {
    pub fn open(dir: &Path) -> Result<Self> {
        fs::create_dir_all(dir)?;
        let db_path = dir.join("lumabrowse.redb");
        let existing = db_path.try_exists()?;
        let db = if existing {
            if fs::metadata(&db_path)?.len() == 0 {
                return Err(NeedsRecovery.into());
            }
            Database::open(&db_path)?
        } else {
            Database::create(&db_path)?
        };
        if existing {
            let tx = db.begin_read()?;
            let table = tx.open_table(STATE_TABLE).map_err(|_| NeedsRecovery)?;
            if table.get(KEY_LIBRARY)?.is_none() {
                return Err(NeedsRecovery.into());
            }
        } else {
            // Existing tables were verified above. No empty durable commit on open.
            let write_txn = db.begin_write()?;
            {
                let _ = write_txn.open_table(STATE_TABLE)?;
            }
            write_txn.commit()?;
        }
        let storage = Self {
            dir: dir.to_path_buf(),
            db,
        };
        storage.recover_restore()?;
        Ok(storage)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Runs online `redb` B-tree compaction to reclaim free pages after bulk deletions/purges.
    /// Returns `(before_bytes, after_bytes, compacted_any)`.
    pub fn compact_database(&mut self) -> Result<(u64, u64, bool)> {
        let db_path = self.dir.join("lumabrowse.redb");
        let before = fs::metadata(&db_path).map(|m| m.len()).unwrap_or(0);
        let mut compacted_any = false;
        for _ in 0..4 {
            match self.db.compact() {
                Ok(true) => compacted_any = true,
                Ok(false) => break,
                Err(e) => return Err(format!("redb 在线紧缩失败：{e}").into()),
            }
        }
        let after = fs::metadata(&db_path).map(|m| m.len()).unwrap_or(before);
        Ok((before, after, compacted_any))
    }

    /// Reads the raw on-disk `redb` `library_v2` record via lightweight projection and
    /// live-verifies Windows DPAPI decryption health for every encrypted proxy/account/TOTP/API-token
    /// ciphertext without returning or logging any plaintext.
    pub fn verify_redb_dpapi_health(&self) -> (bool, usize, usize, usize) {
        let Ok(read_txn) = self.db.begin_read() else {
            return (false, 0, 0, 0);
        };
        let Ok(table) = read_txn.open_table(STATE_TABLE) else {
            return (false, 0, 0, 0);
        };
        let Ok(Some(guard)) = table.get(KEY_LIBRARY) else {
            return (false, 0, 0, 0);
        };
        let Ok(raw_lib) = serde_json::from_slice::<RawSecretsProjection>(guard.value()) else {
            return (false, 0, 0, 0);
        };

        let mut counts = HashMap::<&str, usize>::new();
        let fields = raw_lib
            .profiles
            .iter()
            .map(|p| p.config.proxy.as_str())
            .chain(raw_lib.routes.iter().map(|r| r.address.as_str()))
            .chain(
                raw_lib
                    .accounts
                    .iter()
                    .flat_map(|a| [a.password.as_str(), a.totp_secret.as_str()]),
            )
            .chain([
                raw_lib.prefs.quick.proxy.as_str(),
                raw_lib.prefs.api_token.as_str(),
            ]);
        for value in fields.filter(|s| vault::is_protected(s)) {
            *counts.entry(value).or_default() += 1;
        }
        let checked = counts.values().sum::<usize>();
        let unique = counts.into_iter().collect::<Vec<_>>();
        let verify = |part: &[(&str, usize)]| {
            part.iter()
                .filter_map(|(s, n)| {
                    vault::unprotect_string(s)
                        .map(zeroize::Zeroizing::new)
                        .ok()
                        .map(|_| *n)
                })
                .sum::<usize>()
        };
        let healthy = if unique.len() < 64 {
            verify(&unique)
        } else {
            std::thread::scope(|scope| {
                let jobs: Vec<_> = unique
                    .chunks(unique.len().div_ceil(4))
                    .map(|part| {
                        (
                            part,
                            std::thread::Builder::new().spawn_scoped(scope, move || verify(part)),
                        )
                    })
                    .collect();
                jobs.into_iter()
                    .map(|(part, job)| {
                        job.ok()
                            .and_then(|j| j.join().ok())
                            .unwrap_or_else(|| verify(part))
                    })
                    .sum()
            })
        };
        (true, checked, healthy, checked - healthy)
    }

    pub fn load_library(&self) -> Result<Library> {
        self.load_library_aligned(None)
    }

    pub fn load_library_aligned(&self, align_major: Option<&str>) -> Result<Library> {
        let read_txn = self.db.begin_read()?;
        let table = read_txn.open_table(STATE_TABLE)?;
        if let Some(guard) = table.get(KEY_LIBRARY)? {
            let mut lib: Library = serde_json::from_slice(guard.value())?;
            lib.map_secrets(vault::unprotect_proxy_if_secret, vault::unprotect_string)?;
            for template in &mut lib.templates {
                template.proxy = vault::unprotect_proxy_if_secret(&template.proxy)?;
            }
            let migrated_sync = lib.ensure_sync_uuids();
            drop(table);
            drop(read_txn);
            if migrated_sync {
                let _ = self.save_library(&lib);
            }
            return Ok(lib);
        }
        drop(table);
        drop(read_txn);
        let seeded = Library::seed_defaults_aligned(align_major);
        self.save_library(&seeded)?;
        Ok(seeded)
    }

    fn library_bytes(lib: &Library) -> Result<Vec<u8>> {
        fn replace(field: &mut String, encoder: fn(&str) -> Result<String>) -> Result<()> {
            let plain = zeroize::Zeroizing::new(std::mem::take(field));
            *field = encoder(&plain)?;
            Ok(())
        }
        let Library {
            profiles,
            next_id,
            groups,
            templates,
            routes,
            accounts,
            deleted_accounts,
            extensions,
            prefs,
            version,
        } = lib;
        let mut prefs = prefs.clone();
        replace(&mut prefs.quick.proxy, vault::protect_proxy_if_secret)?;
        replace(&mut prefs.api_token, vault::protect_string)?;
        let view = StoredLibrary {
            profiles: Rows(profiles, |p| {
                if !p.config.proxy.contains('@') {
                    return Ok(None);
                }
                let mut row = p.clone();
                replace(&mut row.config.proxy, vault::protect_proxy_if_secret)?;
                Ok(Some(row))
            }),
            next_id: *next_id,
            groups,
            templates: Rows(templates, |t| {
                if !t.proxy.contains('@') {
                    return Ok(None);
                }
                let mut row = t.clone();
                replace(&mut row.proxy, vault::protect_proxy_if_secret)?;
                Ok(Some(row))
            }),
            routes: Rows(routes, |r| {
                if !r.address.contains('@') {
                    return Ok(None);
                }
                let mut row = r.clone();
                replace(&mut row.address, vault::protect_proxy_if_secret)?;
                Ok(Some(row))
            }),
            accounts: Rows(accounts, |a| {
                let mut row = a.clone();
                replace(&mut row.password, vault::protect_string)?;
                replace(&mut row.totp_secret, vault::protect_string)?;
                Ok(Some(row))
            }),
            deleted_accounts,
            extensions,
            prefs,
            version: *version,
        };
        let mut bytes =
            Vec::with_capacity(profiles.len().saturating_mul(2300).min(16 * 1024 * 1024));
        serde_json::to_writer(&mut bytes, &view)?;
        Ok(bytes)
    }
    pub(crate) fn prepare(lib: &Library) -> Result<PreparedLibrary> {
        Ok(PreparedLibrary {
            bytes: Self::library_bytes(lib)?,
            snapshot: lib.public_bytes()?,
        })
    }
    pub fn save_library(&self, lib: &Library) -> Result<()> {
        self.commit(Self::prepare(lib)?)
    }
    pub(crate) fn commit(&self, prepared: PreparedLibrary) -> Result<()> {
        let PreparedLibrary { bytes, snapshot } = prepared;
        let write_txn = self.db.begin_write()?;
        write_txn
            .open_table(STATE_TABLE)?
            .insert(KEY_LIBRARY, bytes.as_slice())?;
        write_txn.commit()?;
        atomic_write(&self.dir.join("public_snapshot.json"), &snapshot)
    }

    pub fn save_live_session(&self, session: &LiveSession) -> Result<()> {
        let json_path = self.dir.join("live_session.json");
        let write_txn = self.db.begin_write()?;
        {
            let mut table = write_txn.open_table(STATE_TABLE)?;
            if session.windows.is_empty() {
                let _ = table.remove(KEY_LIVE_SESSION)?;
            } else {
                let bytes = serde_json::to_vec(session)?;
                table.insert(KEY_LIVE_SESSION, bytes.as_slice())?;
            }
        }
        write_txn.commit()?;
        if session.windows.is_empty() {
            let _ = fs::remove_file(&json_path);
        } else {
            let pretty = serde_json::to_vec_pretty(session)?;
            let _ = atomic_write(&json_path, &pretty);
        }
        Ok(())
    }

    pub fn load_live_session(&self) -> Option<LiveSession> {
        self.load_live_session_checked().0
    }

    /// Loads recovery snapshot while auto-quarantining any corrupted/truncated `live_session.json`
    /// so startup never panics and the user receives a clear Chinese warning.
    pub fn load_live_session_checked(&self) -> (Option<LiveSession>, Option<String>) {
        let mut corrupt_notice: Option<String> = None;
        let json_path = self.dir.join("live_session.json");
        let mut from_disk: Option<LiveSession> = None;

        if json_path.is_file() {
            match fs::read(&json_path)
                .ok()
                .and_then(|raw| serde_json::from_slice::<LiveSession>(&raw).ok())
            {
                Some(sess) if !sess.windows.is_empty() => {
                    from_disk = Some(sess);
                }
                Some(_) => {
                    let _ = fs::remove_file(&json_path);
                }
                None => {
                    let corrupt_name = format!("live_session.corrupt.{}.json", now());
                    let quarantine = self.dir.join(&corrupt_name);
                    if fs::rename(&json_path, &quarantine).is_err() {
                        let _ = fs::copy(&json_path, &quarantine);
                        let _ = fs::remove_file(&json_path);
                    }
                    // Also clear stale redb key so corrupt snapshot does not linger
                    if let Ok(write_txn) = self.db.begin_write() {
                        if let Ok(mut table) = write_txn.open_table(STATE_TABLE) {
                            let _ = table.remove(KEY_LIVE_SESSION);
                        }
                        let _ = write_txn.commit();
                    }
                    corrupt_notice = Some(format!(
                        "检测到损坏的会话快照 live_session.json，已自动隔离备份为 {corrupt_name}，主控台已正常启动"
                    ));
                }
            }
        }

        if corrupt_notice.is_some() {
            return (None, corrupt_notice);
        }

        let from_redb = (|| {
            let read_txn = self.db.begin_read().ok()?;
            let table = read_txn.open_table(STATE_TABLE).ok()?;
            let guard = table.get(KEY_LIVE_SESSION).ok()??;
            serde_json::from_slice::<LiveSession>(guard.value()).ok()
        })();
        if let Some(sess) = from_redb.filter(|s| !s.windows.is_empty()) {
            return (Some(sess), None);
        }
        (from_disk, None)
    }

    pub fn clear_live_session(&self) -> Result<()> {
        let write_txn = self.db.begin_write()?;
        {
            let mut table = write_txn.open_table(STATE_TABLE)?;
            let _ = table.remove(KEY_LIVE_SESSION)?;
        }
        write_txn.commit()?;
        let _ = fs::remove_file(self.dir.join("live_session.json"));
        Ok(())
    }
}

pub fn atomic_write(path: &Path, data: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    let mut file = fs::File::create_new(&tmp)?;
    let result = (|| -> Result<()> {
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

pub fn default_v12_profiles_path() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    let p = PathBuf::from(base).join("LumaBrowse").join("profiles.json");
    p.is_file().then_some(p)
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MigrationReport {
    pub source_path: String,
    pub imported_profiles: usize,
    pub imported_routes: usize,
    pub imported_accounts: usize,
    pub imported_extensions: usize,
    pub imported_projects: usize,
    pub migrated_webview2_count: usize,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct V12Route {
    name: String,
    address: String,
    note: String,
    group: String,
    created: u64,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct V12Account {
    id: String,
    profile_id: u32,
    platform: String,
    url: String,
    username: String,
    password: String,
    totp_secret: String,
    note: String,
    updated: u64,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct V12Extension {
    id: String,
    name: String,
    version: String,
    description: String,
    path: String,
    group: String,
    source: String,
    added: u64,
}

/// Losslessly imports a v1.2 `profiles.json` file (including DPAPI-encrypted proxy/account credentials)
/// into the active v2 `Library`, mapping legacy `webview2` -> `chromium` and `camoufox` -> `camoucat`.
pub fn import_v12_into_library(lib: &mut Library, source_path: &Path) -> Result<MigrationReport> {
    if !source_path.is_file() {
        return Err(format!("未找到 v1.2 配置文件：{}", source_path.display()).into());
    }
    if fs::metadata(source_path)?.len() > 32 * 1024 * 1024 {
        return Err("v1.2 配置文件过大".into());
    }
    let raw: Value = serde_json::from_slice(&fs::read(source_path)?)
        .map_err(|_| "无法解析 v1.2 profiles.json")?;

    let mut report = MigrationReport {
        source_path: source_path.display().to_string(),
        imported_profiles: 0,
        imported_routes: 0,
        imported_accounts: 0,
        imported_extensions: 0,
        imported_projects: 0,
        migrated_webview2_count: 0,
    };

    let mut id_map: BTreeMap<u32, u32> = BTreeMap::new();

    if let Some(groups) = raw["groups"].as_array() {
        for g in groups.iter().filter_map(Value::as_str) {
            if !g.is_empty() && !lib.groups.iter().any(|x| x == g) {
                lib.groups.push(g.to_owned());
                report.imported_projects += 1;
            }
        }
    }

    if let Some(profiles) = raw["profiles"].as_array() {
        for item in profiles {
            let old_id = item["id"].as_u64().unwrap_or(0) as u32;
            let raw_runtime = item["runtime"].as_str().unwrap_or("webview2");
            if raw_runtime == "webview2" {
                report.migrated_webview2_count += 1;
            }
            let proxy_plain =
                vault::unprotect_proxy_if_secret(item["proxy"].as_str().unwrap_or_default())
                    .unwrap_or_default();

            let fp = parse_v12_fingerprint(&item["fingerprint"]);
            let mut cfg = ProfileConfig {
                fingerprint: fp,
                runtime: normalize_runtime(raw_runtime),
                runtime_version: item["runtime_version"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
                extension_ids: str_vec(&item["extension_ids"]),
                extensions: str_vec(&item["extensions"]),
                bridge_always: item["bridge_always"].as_bool().unwrap_or(true),
                name: item["name"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("导入窗口")
                    .to_owned(),
                group: item["group"].as_str().unwrap_or_default().to_owned(),
                note: item["note"].as_str().unwrap_or_default().to_owned(),
                tags: str_vec(&item["tags"]),
                home: item["home"].as_str().unwrap_or_default().to_owned(),
                pages: str_vec(&item["pages"]),
                proxy: proxy_plain,
                engine: item["engine"].as_str().unwrap_or("google").to_owned(),
                restore: item["restore"].as_bool().unwrap_or(false),
                mute: item["mute"].as_bool().unwrap_or(false),
                restricted: item["restricted"].as_bool().unwrap_or(false),
                block_images: item["block_images"].as_bool().unwrap_or(false),
                block_media: item["block_media"].as_bool().unwrap_or(false),
                zoom: item["zoom"].as_u64().unwrap_or(100).clamp(50, 200) as u16,
                width: item["width"].as_u64().unwrap_or(1280).clamp(720, 3840) as u32,
                height: item["height"].as_u64().unwrap_or(840).clamp(420, 2160) as u32,
                theme: item["theme"].as_str().unwrap_or("system").to_owned(),
                placement: item["placement"].as_str().unwrap_or("default").to_owned(),
                network_rules: Default::default(),
            };
            if cfg.normalize().is_err() {
                cfg.proxy.clear();
                cfg.home.clear();
                cfg.pages.clear();
                let _ = cfg.normalize();
            }
            let new_id = lib.next_id;
            lib.next_id += 1;
            if old_id > 0 {
                id_map.insert(old_id, new_id);
            }
            let mut bookmark_titles = BTreeMap::new();
            if let Some(obj) = item["bookmark_titles"].as_object() {
                for (k, v) in obj {
                    if let Some(s) = v.as_str() {
                        bookmark_titles.insert(k.clone(), s.to_owned());
                    }
                }
            }
            lib.ensure_group(&cfg.group.clone());
            lib.profiles.push(Profile {
                id: new_id,
                config: cfg,
                archived: item["archived"].as_bool().unwrap_or(false),
                pinned: item["pinned"].as_bool().unwrap_or(false),
                bookmarks: str_vec(&item["bookmarks"]),
                bookmark_titles,
                last_used: item["last_used"].as_u64().unwrap_or(0),
                last_tabs: str_vec(&item["last_tabs"]),
                active_tab: item["active_tab"].as_u64().unwrap_or(0) as usize,
                favorite: item["favorite"].as_bool().unwrap_or(false),
                color: item["color"].as_u64().unwrap_or(0).min(7) as u8,
                created: item["created"].as_u64().unwrap_or_else(now),
                modified: item["modified"].as_u64().unwrap_or_else(now),
                trashed: item["trashed"].as_u64().unwrap_or(0),
                sync_uuid: crate::core::model::new_sync_uuid(),
                sync_revision: 1,
                ..Default::default()
            });
            report.imported_profiles += 1;
        }
    }

    if let Ok(routes) = serde_json::from_value::<Vec<V12Route>>(raw["routes"].clone()) {
        for r in routes {
            let addr = vault::unprotect_proxy_if_secret(&r.address).unwrap_or_default();
            if !addr.is_empty() && !lib.routes.iter().any(|x| x.address == addr) {
                lib.routes.push(Route {
                    id: Route::new_id(),
                    name: r.name,
                    address: addr,
                    note: r.note,
                    group: r.group,
                    created: if r.created > 0 { r.created } else { now() },
                    ..Default::default()
                });
                report.imported_routes += 1;
            }
        }
    }

    if let Ok(accounts) = serde_json::from_value::<Vec<V12Account>>(raw["accounts"].clone()) {
        for a in accounts {
            let pw = vault::unprotect_string(&a.password).unwrap_or_default();
            let totp = vault::unprotect_string(&a.totp_secret).unwrap_or_default();
            let mut acc = PlatformAccount {
                id: String::new(),
                profile_id: id_map.get(&a.profile_id).copied().unwrap_or(0),
                platform: a.platform,
                url: a.url,
                username: a.username,
                password: pw,
                totp_secret: totp,
                note: a.note,
                updated: if a.updated > 0 { a.updated } else { now() },
                updated_ms: 0,
            };
            if acc.normalize().is_ok() {
                lib.accounts.push(acc);
                report.imported_accounts += 1;
            }
        }
    }

    if let Ok(exts) = serde_json::from_value::<Vec<V12Extension>>(raw["extensions"].clone()) {
        for e in exts {
            if !e.id.is_empty() && !lib.extensions.iter().any(|x| x.id == e.id) {
                lib.extensions.push(ExtensionEntry {
                    id: e.id,
                    name: e.name,
                    version: e.version,
                    description: e.description,
                    path: e.path,
                    group: e.group,
                    source: e.source,
                    added: e.added,
                });
                report.imported_extensions += 1;
            }
        }
    }

    Ok(report)
}

fn str_vec(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn parse_v12_fingerprint(v: &Value) -> FingerprintConfig {
    let mut fp = FingerprintConfig::default();
    let Some(obj) = v.as_object() else {
        return fp;
    };
    if let Some(b) = obj.get("enabled").and_then(Value::as_bool) {
        fp.enabled = b;
    }
    if let Some(s) = obj.get("seed").and_then(Value::as_u64) {
        fp.seed = s;
    }
    if let Some(s) = obj.get("os").and_then(Value::as_str) {
        fp.os = s.to_owned();
    }
    if let Some(s) = obj.get("os_version").and_then(Value::as_str) {
        fp.os_version = s.to_owned();
    }
    if let Some(s) = obj.get("browser_version").and_then(Value::as_str) {
        fp.browser_version = s.to_owned();
    }
    if let Some(s) = obj.get("user_agent_mode").and_then(Value::as_str) {
        fp.user_agent_mode = s.to_owned();
    }
    if let Some(s) = obj.get("user_agent").and_then(Value::as_str) {
        fp.user_agent = s.to_owned();
    }
    if let Some(s) = obj.get("platform").and_then(Value::as_str) {
        fp.platform = s.to_owned();
    }
    if let Some(s) = obj.get("language_mode").and_then(Value::as_str) {
        fp.language_mode = s.to_owned();
    }
    if let Some(a) = obj.get("languages") {
        let langs = str_vec(a);
        if !langs.is_empty() {
            fp.languages = langs;
        }
    }
    if let Some(s) = obj.get("timezone_mode").and_then(Value::as_str) {
        fp.timezone_mode = s.to_owned();
    }
    if let Some(s) = obj.get("timezone").and_then(Value::as_str) {
        fp.timezone = s.to_owned();
    }
    if let Some(s) = obj.get("geolocation_mode").and_then(Value::as_str) {
        fp.geolocation_mode = s.to_owned();
    }
    if let Some(n) = obj.get("geo_latitude").and_then(Value::as_f64) {
        fp.geo_latitude = n;
    }
    if let Some(n) = obj.get("geo_longitude").and_then(Value::as_f64) {
        fp.geo_longitude = n;
    }
    if let Some(n) = obj.get("geo_accuracy").and_then(Value::as_u64) {
        fp.geo_accuracy = n as u32;
    }
    if let Some(s) = obj.get("webrtc").and_then(Value::as_str) {
        fp.webrtc = s.to_owned();
    }
    if let Some(s) = obj.get("webrtc_public_ip").and_then(Value::as_str) {
        fp.webrtc_public_ip = s.to_owned();
    }
    if let Some(s) = obj.get("webrtc_local_ip").and_then(Value::as_str) {
        fp.webrtc_local_ip = s.to_owned();
    }
    if let Some(s) = obj.get("screen_mode").and_then(Value::as_str) {
        fp.screen_mode = s.to_owned();
    }
    if let Some(n) = obj.get("screen_width").and_then(Value::as_u64) {
        fp.screen_width = n as u32;
    }
    if let Some(n) = obj.get("screen_height").and_then(Value::as_u64) {
        fp.screen_height = n as u32;
    }
    if let Some(n) = obj.get("color_depth").and_then(Value::as_u64) {
        fp.color_depth = n as u8;
    }
    if let Some(n) = obj.get("device_pixel_ratio").and_then(Value::as_f64) {
        fp.device_pixel_ratio = n;
    }
    if let Some(n) = obj.get("cpu_cores").and_then(Value::as_u64) {
        fp.cpu_cores = n as u16;
    }
    if let Some(n) = obj.get("device_memory").and_then(Value::as_u64) {
        fp.device_memory = n as u16;
    }
    if let Some(s) = obj.get("canvas").and_then(Value::as_str) {
        fp.canvas = s.to_owned();
    }
    if let Some(s) = obj.get("webgl_image").and_then(Value::as_str) {
        fp.webgl_image = s.to_owned();
    }
    if let Some(s) = obj.get("webgl_metadata").and_then(Value::as_str) {
        fp.webgl_metadata = s.to_owned();
    }
    if let Some(s) = obj.get("webgl_vendor").and_then(Value::as_str) {
        fp.webgl_vendor = s.to_owned();
    }
    if let Some(s) = obj.get("webgl_renderer").and_then(Value::as_str) {
        fp.webgl_renderer = s.to_owned();
    }
    if let Some(s) = obj.get("audio").and_then(Value::as_str) {
        fp.audio = s.to_owned();
    }
    if let Some(s) = obj.get("client_rects").and_then(Value::as_str) {
        fp.client_rects = s.to_owned();
    }
    if let Some(s) = obj.get("fonts_mode").and_then(Value::as_str) {
        fp.fonts_mode = s.to_owned();
    }
    if let Some(a) = obj.get("fonts") {
        let fonts = str_vec(a);
        if !fonts.is_empty() {
            fp.fonts = fonts;
        }
    }
    if let Some(s) = obj.get("media_devices").and_then(Value::as_str) {
        fp.media_devices = s.to_owned();
    }
    if let Some(n) = obj.get("media_microphones").and_then(Value::as_u64) {
        fp.media_microphones = n as u8;
    }
    if let Some(n) = obj.get("media_cameras").and_then(Value::as_u64) {
        fp.media_cameras = n as u8;
    }
    if let Some(n) = obj.get("media_speakers").and_then(Value::as_u64) {
        fp.media_speakers = n as u8;
    }
    if let Some(s) = obj.get("speech_voices").and_then(Value::as_str) {
        fp.speech_voices = s.to_owned();
    }
    if let Some(s) = obj.get("do_not_track").and_then(Value::as_str) {
        fp.do_not_track = s.to_owned();
    }
    if let Some(b) = obj.get("port_scan_protection").and_then(Value::as_bool) {
        fp.port_scan_protection = b;
    }
    if let Some(b) = obj.get("hardware_acceleration").and_then(Value::as_bool) {
        fp.hardware_acceleration = b;
    }
    if let Some(s) = obj.get("device_name").and_then(Value::as_str) {
        fp.device_name = s.to_owned();
    }
    if let Some(s) = obj.get("mac_address").and_then(Value::as_str) {
        fp.mac_address = s.to_owned();
    }
    fp
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn restore_failure_and_restart_replay_before_images() -> Result<()> {
        for fail in 0..5 {
            let base = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
            for name in ["live", "restart"] {
                let root = base.join(name);
                let store = Storage::open(&root)?;
                let mut next = store.load_library()?;
                let old = next.profiles[0].config.name.clone();
                next.profiles[0].config.name = "after".into();
                let files = [
                    "pending_cookies/1.dpapi",
                    "workbench_state.json",
                    "workbench_sync_state.json",
                    "quota_pool.dpapi",
                ];
                for path in files {
                    atomic_write(&root.join(path), b"before")?;
                }
                let plan = || RestorePlan {
                    id: "test".into(),
                    files: files
                        .iter()
                        .map(|p| (p.to_string(), b"after".to_vec()))
                        .collect(),
                };
                let status =
                    store.commit_restore(&next, plan(), Some((fail, name == "restart")))?;
                assert_eq!(
                    status,
                    if name == "live" {
                        "RolledBack"
                    } else {
                        "RetryRequired"
                    }
                );
                drop(store);
                let store = Storage::open(&root)?;
                assert_eq!(store.load_library()?.profiles[0].config.name, old);
                assert_eq!(store.restore_status()?.unwrap()["status"], "RolledBack");
                for path in files {
                    assert_eq!(fs::read(root.join(path))?, b"before");
                }
                assert_eq!(store.commit_restore(&next, plan(), None)?, "Committed");
                assert_eq!(store.load_library()?.profiles[0].config.name, "after");
            }
            let _ = fs::remove_dir_all(base);
        }
        Ok(())
    }
    #[test]
    fn redb_dpapi_persistence_and_v12_migration() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("luma-v2-redb-{}", now()));
        let _ = fs::remove_dir_all(&dir);
        {
            let store = Storage::open(&dir)?;
            let mut lib = store.load_library()?;
            assert_eq!(lib.profiles.len(), 1);
            lib.save_profile(
                0,
                ProfileConfig {
                    name: "加密测试窗口".into(),
                    proxy: "socks5://alice:RedbSecret99@127.0.0.1:1080".into(),
                    ..Default::default()
                },
                1,
            )?;
            lib.save_account(
                PlatformAccount {
                    platform: "Amazon US".into(),
                    username: "ops@test.dev".into(),
                    password: "AccSecretPassword!".into(),
                    totp_secret: "JBSWY3DPEHPK3PXP".into(),
                    ..Default::default()
                },
                false,
                false,
            )?;
            lib.prefs.api_token = "ApiSecretTokenHex".into();
            store.save_library(&lib)?;
        }

        // Verify raw redb file on disk contains ZERO plaintext secrets!
        let raw_db = fs::read(dir.join("lumabrowse.redb"))?;
        for secret in [
            "RedbSecret99",
            "AccSecretPassword!",
            "JBSWY3DPEHPK3PXP",
            "ApiSecretTokenHex",
        ] {
            assert!(
                !raw_db.windows(secret.len()).any(|w| w == secret.as_bytes()),
                "secret leaked to redb disk: {secret}"
            );
        }
        // Verify public_snapshot.json also contains ZERO plaintext secrets!
        let snap = fs::read_to_string(dir.join("public_snapshot.json"))?;
        assert!(!snap.contains("RedbSecret99"));
        assert!(!snap.contains("AccSecretPassword!"));

        // Reopen and verify lossless DPAPI unprotect
        let store = Storage::open(&dir)?;
        let mut loaded = store.load_library()?;
        assert_eq!(
            loaded.profiles[1].config.proxy,
            "socks5://alice:RedbSecret99@127.0.0.1:1080"
        );
        assert_eq!(loaded.accounts[0].password, "AccSecretPassword!");
        assert_eq!(loaded.accounts[0].totp_secret, "JBSWY3DPEHPK3PXP");
        assert_eq!(loaded.prefs.api_token, "ApiSecretTokenHex");

        // Test v1.2 profiles.json migration
        let v12_path = dir.join("v12_profiles.json");
        let enc_proxy = vault::protect_proxy_if_secret("http://u:v12Pass@127.0.0.1:8888")?;
        let enc_pw = vault::protect_string("v12AccPass")?;
        let enc_totp = vault::protect_string("GEZDGNBVGY3TQOJQ")?;
        fs::write(
            &v12_path,
            json!({
                "version": 3,
                "groups": ["老项目"],
                "profiles": [
                    {
                        "id": 7,
                        "name": "老版本窗口",
                        "runtime": "webview2",
                        "group": "老项目",
                        "proxy": enc_proxy,
                        "fingerprint": { "os": "macos", "os_version": "15.2", "browser_version": "150", "timezone": "Asia/Tokyo" }
                    },
                    {
                        "id": 8,
                        "name": "老 Camoufox",
                        "runtime": "camoufox"
                    }
                ],
                "accounts": [
                    {
                        "id": "a1",
                        "profile_id": 7,
                        "platform": "TikTok",
                        "username": "tt@test.dev",
                        "password": enc_pw,
                        "totp_secret": enc_totp
                    }
                ]
            })
            .to_string(),
        )?;
        let report = import_v12_into_library(&mut loaded, &v12_path)?;
        assert_eq!(report.imported_profiles, 2);
        assert_eq!(report.migrated_webview2_count, 1);
        assert_eq!(report.imported_accounts, 1);
        assert_eq!(loaded.profiles[2].config.runtime, "chromium");
        assert_eq!(
            loaded.profiles[2].config.proxy,
            "http://u:v12Pass@127.0.0.1:8888"
        );
        assert_eq!(loaded.profiles[3].config.runtime, "camoucat");
        assert_eq!(loaded.accounts[1].profile_id, loaded.profiles[2].id);
        assert_eq!(loaded.accounts[1].password, "v12AccPass");

        // Test atomic live_session.json + redb persistence & cleanup
        let live = LiveSession {
            at: now(),
            windows: vec![crate::core::model::LiveWindow {
                id: 1,
                name: "Recovery Test".into(),
                tabs: vec!["http://127.0.0.1:5555/recover-a".into()],
                active: 0,
            }],
        };
        store.save_live_session(&live)?;
        assert!(dir.join("live_session.json").is_file());
        let loaded_live = store.load_live_session().expect("live session missing");
        assert_eq!(loaded_live.windows.len(), 1);
        assert_eq!(
            loaded_live.windows[0].tabs[0],
            "http://127.0.0.1:5555/recover-a"
        );
        store.clear_live_session()?;
        assert!(!dir.join("live_session.json").exists());
        assert!(store.load_live_session().is_none());

        // Test corrupt live_session.json auto-quarantine & zero-crash self-healing
        fs::write(dir.join("live_session.json"), "{truncated_json_corrupt...")?;
        let (healed, notice) = store.load_live_session_checked();
        assert!(healed.is_none());
        assert!(notice.is_some_and(|m| m.contains("live_session.corrupt.")));
        assert!(!dir.join("live_session.json").exists());
        let quarantined_count = fs::read_dir(&dir)?
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("live_session.corrupt.")
            })
            .count();
        assert_eq!(quarantined_count, 1);

        // Single-transaction 500-profile batch save & reload performance check
        let mut bulk_lib = Library::empty();
        let ids = bulk_lib.save_profile(
            0,
            ProfileConfig {
                name: "压测批量窗".into(),
                group: "批量压测组".into(),
                ..Default::default()
            },
            500,
        )?;
        assert_eq!(ids.len(), 500);
        // Single-transaction 60-account batch save + DPAPI encryption & reload check
        let batch_accs: Vec<PlatformAccount> = (0..60)
            .map(|i| PlatformAccount {
                id: String::new(),
                profile_id: (i % 20) + 1,
                platform: if i % 2 == 0 {
                    "Amazon JP".into()
                } else {
                    "TikTok Shop".into()
                },
                url: "https://seller.example.test/login".into(),
                username: format!("batch-ops-{i}@luma.test"),
                password: format!("BatchSecretPass_{i}"),
                totp_secret: "JBSWY3DPEHPK3PXP".into(),
                note: format!("Batch note {i}"),
                updated: 0,
                updated_ms: 0,
            })
            .collect();
        let saved_accs = bulk_lib.batch_save_accounts(batch_accs)?;
        assert_eq!(saved_accs.len(), 60);
        store.save_library(&bulk_lib)?;
        let reloaded = store.load_library()?;
        assert_eq!(reloaded.profiles.len(), 500);
        assert_eq!(reloaded.accounts.len(), 60);
        assert_eq!(reloaded.accounts[59].password, "BatchSecretPass_59");
        let pub_snap = fs::read_to_string(dir.join("public_snapshot.json"))?;
        assert!(!pub_snap.contains("BatchSecretPass_"));
        let summaries = reloaded.project_summaries(&std::collections::HashSet::new());
        assert!(
            summaries
                .iter()
                .any(|s| s.name == "批量压测组" && s.count == 500)
        );

        drop(store);
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn scale_1000_profiles_300_routes_120_accounts_redb_dpapi_integrity() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("luma-v213-scale1000-{}", now()));
        let _ = fs::remove_dir_all(&dir);
        let store = Storage::open(&dir)?;

        let mut lib = Library::empty();
        let batch1 = lib.save_profile(
            0,
            ProfileConfig {
                name: "千窗矩阵A".into(),
                group: "日本旗舰".into(),
                ..Default::default()
            },
            500,
        )?;
        let batch2 = lib.save_profile(
            0,
            ProfileConfig {
                name: "千窗矩阵B".into(),
                group: "美西投放".into(),
                ..Default::default()
            },
            500,
        )?;
        assert_eq!(batch1.len() + batch2.len(), 1000);

        let route_lines: String = (0..300)
            .map(|i| {
                format!(
                    "socks5://user{i}:ScalePass!{i}@10.20.{}.{}:{}",
                    i / 200,
                    (i % 200) + 1,
                    10000 + i
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        let imported_routes = lib.batch_import_routes(&route_lines, "千窗代理池")?;
        assert_eq!(imported_routes, 300);

        // Bind first 300 profiles to authenticated routes
        for i in 0..300 {
            lib.profiles[i].config.proxy = lib.routes[i].address.clone();
        }

        let accs: Vec<PlatformAccount> = (0..120)
            .map(|i| PlatformAccount {
                id: String::new(),
                profile_id: (i as u32) + 1,
                platform: if i % 2 == 0 {
                    "Amazon JP".into()
                } else {
                    "TikTok Ads".into()
                },
                url: "https://seller.example.test/login".into(),
                username: format!("scale-ops-{i}@luma.test"),
                password: format!("AccScaleSecret#{i}"),
                totp_secret: "JBSWY3DPEHPK3PXP".into(),
                note: format!("千窗测试账号 {i}"),
                updated: 0,
                updated_ms: 0,
            })
            .collect();
        let saved_accs = lib.batch_save_accounts(accs)?;
        assert_eq!(saved_accs.len(), 120);

        if std::env::var_os("LUMA_PERF_RUST").is_some() {
            store.save_library(&lib)?;
            let mut before = Vec::new();
            let mut after = Vec::new();
            for _ in 0..30 {
                let start = std::time::Instant::now();
                let mut copy = lib.clone();
                copy.map_secrets(vault::protect_proxy_if_secret, vault::protect_string)?;
                let bytes = serde_json::to_vec(&copy)?;
                before.push(start.elapsed().as_micros());
                let start = std::time::Instant::now();
                let current = Storage::library_bytes(&lib)?;
                after.push(start.elapsed().as_micros());
                assert_eq!(current, bytes);
            }
            before.sort();
            after.sort();
            println!(
                "PERF projection_us legacy_p50={} current_p50={} legacy_p95={} current_p95={}",
                before[14], after[14], before[28], after[28]
            );
        }
        // First persist encrypts all secrets with Windows DPAPI; second persist hits RAM DPAPI cache
        store.save_library(&lib)?;
        store.save_library(&lib)?;

        let (redb_ok, checked, healthy, corrupted) = store.verify_redb_dpapi_health();
        assert!(redb_ok);
        assert_eq!(corrupted, 0);
        // 300 profile proxies + 300 routes + 120 passwords + 120 TOTP secrets = 840 ciphertexts
        assert_eq!(checked, 840);
        assert_eq!(healthy, 840);

        let reloaded = store.load_library()?;
        assert_eq!(reloaded.profiles.len(), 1000);
        assert_eq!(reloaded.routes.len(), 300);
        assert_eq!(reloaded.accounts.len(), 120);
        assert_eq!(reloaded.accounts[119].password, "AccScaleSecret#119");

        // Verify masked views & public snapshot leak zero plaintext secrets
        let p0_view = reloaded.profiles[0].view();
        assert!(p0_view.has_proxy_auth);
        assert!(!p0_view.proxy_display.contains("ScalePass!"));
        let pub_snap = fs::read_to_string(dir.join("public_snapshot.json"))?;
        assert!(!pub_snap.contains("ScalePass!"));
        assert!(!pub_snap.contains("AccScaleSecret#"));

        drop(store);
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn redb_online_compaction_reclaims_disk_and_preserves_dpapi() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("luma-v214-compact-{}", now()));
        let _ = fs::remove_dir_all(&dir);
        let mut store = Storage::open(&dir)?;

        let mut lib = Library::empty();
        // Write 300 profiles across multiple transactions to grow redb pages
        lib.save_profile(
            0,
            ProfileConfig {
                name: "紧缩测试窗口".into(),
                group: "临时批量组".into(),
                note: "x".repeat(256),
                ..Default::default()
            },
            300,
        )?;
        lib.batch_import_routes("socks5://cu:CompactSecret!99@10.90.0.1:1080", "紧缩组")?;
        store.save_library(&lib)?;
        // Second write with slightly different payload creates freed B-tree pages in redb
        for p in &mut lib.profiles {
            p.config.note.push_str("-v2");
        }
        store.save_library(&lib)?;

        // Permanently delete 295 profiles, leaving 5 + 1 DPAPI route
        let to_del: Vec<u32> = lib.profiles.iter().skip(5).map(|p| p.id).collect();
        lib.delete_profiles(&to_del, true);
        store.save_library(&lib)?;
        // Extra save to commit freed transaction pages before compaction
        store.save_library(&lib)?;

        let (before, after, _compacted) = store.compact_database()?;
        assert!(
            before > 0 && after < before,
            "expected redb compaction to shrink file: before={before} after={after}"
        );

        let (redb_ok, checked, healthy, corrupted) = store.verify_redb_dpapi_health();
        assert!(redb_ok && checked >= 1 && healthy == checked && corrupted == 0);
        let reloaded = store.load_library()?;
        assert_eq!(reloaded.profiles.len(), 5);
        assert_eq!(reloaded.routes.len(), 1);
        assert!(reloaded.routes[0].address.contains("CompactSecret!99"));

        drop(store);
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }
}
