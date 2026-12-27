use super::preferences::Preferences;
use super::profile::Profile;
use super::profile_config::ProfileConfig;
use super::route::Route;
use crate::accounts::PlatformAccount;
use crate::browser::fingerprint::FingerprintConfig;
use crate::extensions::hub::ExtensionEntry;
use serde::Deserialize;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Library {
    pub profiles: Vec<Profile>,
    pub next_id: u32,
    pub groups: Vec<String>,
    pub templates: Vec<ProfileConfig>,
    pub routes: Vec<Route>,
    pub accounts: Vec<PlatformAccount>,
    #[serde(default)]
    pub deleted_accounts: BTreeMap<String, i64>,
    pub extensions: Vec<ExtensionEntry>,
    pub prefs: Preferences,
    pub version: u32,
}

impl Default for Library {
    fn default() -> Self {
        Self::empty()
    }
}

impl Library {
    pub fn empty() -> Self {
        Self {
            profiles: vec![],
            next_id: 1,
            groups: vec![],
            templates: vec![],
            routes: vec![],
            accounts: vec![],
            deleted_accounts: BTreeMap::new(),
            extensions: vec![],
            prefs: Preferences::default(),
            version: 4,
        }
    }

    pub fn seed_defaults() -> Self {
        Self::seed_defaults_aligned(None)
    }

    pub fn seed_defaults_aligned(align_major: Option<&str>) -> Self {
        let mut db = Self::empty();
        if let Some(major) = align_major.filter(|s| !s.trim().is_empty()) {
            db.prefs.quick.fingerprint.align_to_kernel_major(major);
        }
        let mut c1 = ProfileConfig {
            name: "日常工作区".into(),
            note: "默认隔离浏览器环境".into(),
            ..Default::default()
        };
        c1.fingerprint = FingerprintConfig::generate(
            Some("windows"),
            Some(&c1.fingerprint),
            "all",
            align_major.filter(|s| !s.trim().is_empty()),
        );
        let _ = db.save_profile(0, c1, 1);
        db
    }
}
