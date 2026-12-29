use crate::accounts::PlatformAccount;
use crate::core::model::{Library, Profile, ProfileConfig, Route};
use crate::core::vault;
use crate::core::vault::Result;
use crate::extensions::hub::ExtensionEntry;
use redb::{Database, TableDefinition};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

pub(super) const STATE_TABLE: TableDefinition<&str, &[u8]> = TableDefinition::new("luma_state");
pub(super) const KEY_LIBRARY: &str = "library_v2";
pub(super) const KEY_LIVE_SESSION: &str = "live_session_v2";

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct RawProfileConfigProxy<'a> {
    #[serde(borrow)]
    proxy: Cow<'a, str>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct RawProfileProxy<'a> {
    #[serde(borrow)]
    config: RawProfileConfigProxy<'a>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct RawRouteAddr<'a> {
    #[serde(borrow)]
    address: Cow<'a, str>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct RawAccountSecrets<'a> {
    #[serde(borrow)]
    password: Cow<'a, str>,
    #[serde(borrow)]
    totp_secret: Cow<'a, str>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct RawPrefsSecrets<'a> {
    #[serde(borrow)]
    quick: RawProfileConfigProxy<'a>,
    #[serde(borrow)]
    api_token: Cow<'a, str>,
}

/// Lightweight serde projection for `verify_redb_dpapi_health`: skips deserializing
/// 1,000+ full 46-field `FingerprintConfig` objects while auditing every DPAPI ciphertext.
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct RawSecretsProjection<'a> {
    #[serde(borrow)]
    profiles: Vec<RawProfileProxy<'a>>,
    #[serde(borrow)]
    templates: Vec<RawProfileConfigProxy<'a>>,
    #[serde(borrow)]
    routes: Vec<RawRouteAddr<'a>>,
    #[serde(borrow)]
    accounts: Vec<RawAccountSecrets<'a>>,
    #[serde(borrow)]
    prefs: RawPrefsSecrets<'a>,
}

impl<'a> RawSecretsProjection<'a> {
    // Canonical ciphertext is ASCII and borrows from the redb guard. Cow
    // still accepts escaped JSON written by an older exporter.
    fn fields(&self) -> impl Iterator<Item = &Cow<'a, str>> {
        self.profiles
            .iter()
            .map(|p| &p.config.proxy)
            .chain(self.templates.iter().map(|p| &p.proxy))
            .chain(self.routes.iter().map(|r| &r.address))
            .chain(
                self.accounts
                    .iter()
                    .flat_map(|a| [&a.password, &a.totp_secret]),
            )
            .chain([&self.prefs.quick.proxy, &self.prefs.api_token])
    }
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
    pub(super) dir: PathBuf,
    pub(super) db: Database,
}

impl Storage {
    pub fn open(dir: &Path) -> Result<Self> {
        fs::create_dir_all(dir)?;
        let db_path = crate::core::paths::managed(dir, Path::new("lumabrowse.redb"))?;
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
        let Ok(raw_lib) = serde_json::from_slice::<RawSecretsProjection<'_>>(guard.value()) else {
            return (false, 0, 0, 0);
        };

        let mut counts = HashMap::<&str, usize>::new();
        for value in raw_lib.fields().filter(|s| vault::is_protected(s)) {
            *counts.entry(value.as_ref()).or_default() += 1;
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

    pub(super) fn library_bytes(lib: &Library) -> Result<Vec<u8>> {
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
        // redb has copied the row. Release the potentially multi-MiB serialized
        // buffer before durable commit and publication of the separate snapshot.
        drop(bytes);
        write_txn.commit()?;
        atomic_write(&self.dir.join("public_snapshot.json"), &snapshot)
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

#[cfg(test)]
mod projection_tests {
    use super::*;

    #[test]
    fn dpapi_projection_borrows_canonical_fields_and_decodes_escapes() -> Result<()> {
        let json = br#"{
            "profiles":[{"config":{"proxy":"one"}}],
            "templates":[{"proxy":"two"}],
            "routes":[{"address":"three"}],
            "accounts":[{"password":"four","totpSecret":"five"}],
            "prefs":{"quick":{"proxy":"six"},"apiToken":"seven"}
        }"#;
        let projection: RawSecretsProjection<'_> = serde_json::from_slice(json)?;
        assert_eq!(projection.fields().count(), 7);
        assert!(projection.fields().all(|s| matches!(s, Cow::Borrowed(_))));
        let legacy: RawSecretsProjection<'_> =
            serde_json::from_slice(br#"{"prefs":{"apiToken":"dpapi\u003av1\u003aexample"}}"#)?;
        assert!(matches!(legacy.prefs.api_token, Cow::Owned(_)));
        assert_eq!(legacy.prefs.api_token, "dpapi:v1:example");
        Ok(())
    }
}
