use super::backup::Bundle;
use super::library::Library;
use super::profile_config::ProfileConfig;
use super::session::ProjectSummary;
use crate::core::limits::MAX_BATCH;
use crate::core::limits::SETTINGS_FORMAT;
use crate::core::vault::Result;
use crate::network::address::proxy_display;
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::collections::HashSet;

impl Library {
    pub fn export_settings_json(&self) -> Result<String> {
        let profiles: Vec<ProfileConfig> = self
            .profiles
            .iter()
            .filter(|p| !p.archived && p.trashed == 0)
            .take(MAX_BATCH)
            .map(|p| {
                let mut c = p.config.clone();
                c.proxy.clear();
                c.clear_local_bindings();
                c.fingerprint.clear_identifiers();
                c
            })
            .collect();
        let bundle = Bundle {
            format: SETTINGS_FORMAT.into(),
            profiles,
        };
        let raw = serde_json::to_string_pretty(&bundle)?;
        if bundle.profiles.is_empty() || raw.len() > 2 * 1024 * 1024 {
            return Err("没有可导出的窗口，或配置超过 2 MiB 导入上限".into());
        }
        Ok(raw)
    }

    /// Allowlisted public metadata snapshot for `lumactl.exe` (never contains secrets, notes, URLs, or cookies).
    pub(crate) fn public_bytes(&self) -> Result<Vec<u8>> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Summary<'a> {
            version: &'static str,
            api_enabled: bool,
            windows: Vec<Window<'a>>,
            projects: Vec<ProjectSummary>,
            project_layouts: &'a BTreeMap<String, String>,
        }
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Window<'a> {
            id: u32,
            name: &'a str,
            runtime: &'a str,
            extensions_count: usize,
            group: &'a str,
            tags: &'a [String],
            favorite: bool,
            connection: String,
            fingerprint: Fingerprint<'a>,
        }
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Fingerprint<'a> {
            enabled: bool,
            os: &'a str,
            os_version: &'a str,
            browser_version: &'a str,
            timezone: &'a str,
            webrtc: &'a str,
            canvas: &'a str,
        }
        let windows = self
            .profiles
            .iter()
            .filter(|p| !p.archived)
            .map(|p| {
                let c = &p.config;
                let label = proxy_display(&c.proxy);
                let scheme = label.split_whitespace().next().unwrap_or_default();
                let connection = if label.ends_with(" (已认证)") {
                    format!("{scheme} (已认证)")
                } else {
                    scheme.to_owned()
                };
                let fp = &c.fingerprint;
                Window {
                    id: p.id,
                    name: &c.name,
                    runtime: &c.runtime,
                    extensions_count: c.extensions.len() + c.extension_ids.len(),
                    group: &c.group,
                    tags: &c.tags,
                    favorite: p.favorite,
                    connection,
                    fingerprint: Fingerprint {
                        enabled: fp.enabled,
                        os: &fp.os,
                        os_version: &fp.os_version,
                        browser_version: &fp.browser_version,
                        timezone: &fp.timezone,
                        webrtc: &fp.webrtc,
                        canvas: &fp.canvas,
                    },
                }
            })
            .collect();
        Ok(serde_json::to_vec(&Summary {
            version: env!("CARGO_PKG_VERSION"),
            api_enabled: self.prefs.api_enabled,
            windows,
            projects: self.project_summaries(&HashSet::new()),
            project_layouts: &self.prefs.project_layouts,
        })?)
    }
    pub fn public_snapshot(&self) -> Value {
        self.public_bytes()
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or(Value::Null)
    }
}
