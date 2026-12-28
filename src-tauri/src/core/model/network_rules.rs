use crate::core::vault::Result;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct HostMappingRule {
    pub host: String,
    pub target: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct MockRule {
    pub url_pattern: String,
    #[serde(default = "default_mock_status")]
    pub status: u16,
    #[serde(default = "default_mock_content_type")]
    pub content_type: String,
    pub body: String,
    pub enabled: bool,
}

fn default_mock_status() -> u16 {
    200
}

fn default_mock_content_type() -> String {
    "application/json; charset=utf-8".into()
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct NetworkRulesConfig {
    pub enabled: bool,
    pub block_trackers: bool,
    pub block_domains: Vec<String>,
    pub hosts: Vec<HostMappingRule>,
    pub mocks: Vec<MockRule>,
    pub capture_requests: bool,
}

impl NetworkRulesConfig {
    pub fn normalize(&mut self) -> Result<()> {
        let mut clean_blocks = Vec::new();
        for raw in &self.block_domains {
            let trimmed = raw.trim().to_ascii_lowercase();
            if trimmed.is_empty() {
                continue;
            }
            if trimmed.len() > 253
                || trimmed.contains(['/', '\\', ' ', '\r', '\n', ':'])
                || clean_blocks.len() >= 128
            {
                continue;
            }
            if !clean_blocks.contains(&trimmed) {
                clean_blocks.push(trimmed);
            }
        }
        self.block_domains = clean_blocks;

        let mut clean_hosts = Vec::new();
        for h in &self.hosts {
            let host = h.host.trim().to_ascii_lowercase();
            let target = h.target.trim().to_owned();
            if host.is_empty()
                || target.is_empty()
                || host.len() > 253
                || target.len() > 253
                || host.contains(['/', '\\', ' ', '\r', '\n', ':'])
                || target.contains(['/', '\\', ' ', '\r', '\n'])
                || clean_hosts.len() >= 64
            {
                continue;
            }
            clean_hosts.push(HostMappingRule {
                host,
                target,
                enabled: h.enabled,
            });
        }
        self.hosts = clean_hosts;

        let mut clean_mocks = Vec::new();
        for m in &self.mocks {
            let pat = m.url_pattern.trim().to_owned();
            if pat.is_empty() || pat.len() > 512 || clean_mocks.len() >= 32 {
                continue;
            }
            let status = if (100..=599).contains(&m.status) {
                m.status
            } else {
                200
            };
            let ct = m.content_type.trim().replace(['\r', '\n'], "");
            let content_type = if ct.is_empty() {
                default_mock_content_type()
            } else {
                ct
            };
            let body = if m.body.len() > 65_536 {
                m.body.chars().take(65_536).collect()
            } else {
                m.body.clone()
            };
            clean_mocks.push(MockRule {
                url_pattern: pat,
                status,
                content_type,
                body,
                enabled: m.enabled,
            });
        }
        self.mocks = clean_mocks;
        Ok(())
    }

    pub fn has_active_rules(&self) -> bool {
        self.enabled
            && (self.block_trackers
                || !self.block_domains.is_empty()
                || self.hosts.iter().any(|h| h.enabled)
                || self.mocks.iter().any(|m| m.enabled)
                || self.capture_requests)
    }
}
