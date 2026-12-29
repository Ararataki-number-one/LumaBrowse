use super::AppState;
use crate::core::RecoverLock;
use crate::core::model::{NetworkRulesConfig, now};
use crate::core::vault::Result;
use crate::network::proxy_bridge::{
    BridgeSnapshot, HostRule, HttpMockRule, NetworkLogEntry, RuleSet,
};
use serde_json::json;
use tauri::{AppHandle, Emitter};

impl AppState {
    pub fn rules_from_config(cfg: &NetworkRulesConfig) -> RuleSet {
        RuleSet {
            enabled: cfg.enabled,
            block_trackers: cfg.block_trackers,
            block_domains: cfg.block_domains.clone(),
            hosts: cfg
                .hosts
                .iter()
                .map(|h| HostRule {
                    host: h.host.clone(),
                    target: h.target.clone(),
                    enabled: h.enabled,
                })
                .collect(),
            mocks: cfg
                .mocks
                .iter()
                .map(|m| HttpMockRule {
                    url_pattern: m.url_pattern.clone(),
                    status: m.status,
                    content_type: m.content_type.clone(),
                    body: m.body.clone(),
                    enabled: m.enabled,
                })
                .collect(),
            capture_requests: cfg.capture_requests,
        }
    }

    pub fn update_profile_network_rules(
        &self,
        app: Option<&AppHandle>,
        profile_id: u32,
        mut rules: NetworkRulesConfig,
    ) -> Result<NetworkRulesConfig> {
        rules.normalize()?;
        {
            let mut lib = self.library.write().or_recover();
            let p = lib.get_mut(profile_id)?;
            p.config.network_rules = rules.clone();
            p.modified = now();
            p.bump_sync_revision();
        }
        self.persist()?;
        if let Some(sess) = self.sessions.lock().or_recover().get(&profile_id).cloned()
            && let Some(ref bridge) = sess.bridge
        {
            bridge.set_rules(Self::rules_from_config(&rules));
        }
        self.emit_state_changed(app, "update_network_rules");
        Ok(rules)
    }

    pub fn profile_network_logs(&self, profile_id: u32) -> Vec<NetworkLogEntry> {
        self.sessions
            .lock()
            .or_recover()
            .get(&profile_id)
            .and_then(|s| s.bridge.as_ref().map(|b| b.network_logs()))
            .unwrap_or_default()
    }

    pub fn clear_profile_network_logs(&self, profile_id: u32) -> bool {
        if let Some(sess) = self.sessions.lock().or_recover().get(&profile_id).cloned()
            && let Some(ref bridge) = sess.bridge
        {
            bridge.clear_network_logs();
            return true;
        }
        false
    }

    pub fn hot_swap_proxy(
        &self,
        app: Option<&AppHandle>,
        profile_id: u32,
        proxy_str: &str,
    ) -> Result<BridgeSnapshot> {
        let session = self
            .sessions
            .lock()
            .or_recover()
            .get(&profile_id)
            .cloned()
            .ok_or("窗口当前未运行，无法热切代理")?;
        let bridge = session
            .bridge
            .as_ref()
            .ok_or("该窗口未启用本地代理桥，无法运行中热切")?;
        bridge.set_upstream(proxy_str)?;
        {
            let mut lib = self.library.write().or_recover();
            if let Ok(p) = lib.get_mut(profile_id) {
                p.config.proxy = proxy_str.to_owned();
                p.bump_sync_revision();
            }
        }
        let _ = self.persist();
        let snap = bridge.snapshot();
        if let Some(handle) = app {
            let _ = handle.emit(
                "proxy-traffic",
                json!({ "profileId": profile_id, "snapshot": &snap }),
            );
        }
        self.emit_state_changed(app, "hot_swap_proxy");
        self.log_activity(
            app,
            "success",
            format!("窗口 #{profile_id} 已热切代理"),
            if snap.target.is_empty() {
                "直连模式".into()
            } else {
                snap.target.clone()
            },
        );
        Ok(snap)
    }
}
