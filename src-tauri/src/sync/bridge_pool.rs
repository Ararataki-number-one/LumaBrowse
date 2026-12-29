use super::framing::SyncResult;
use crate::network::proxy_bridge::ProxyBridge;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use zeroize::Zeroizing;
/// Manages pooled standby `ProxyBridge` instances for stopped synced profiles.
type StandbyBridge = (Zeroizing<String>, Arc<ProxyBridge>);
#[derive(Default)]
pub struct ProxyBridgePool {
    writer: crate::core::transaction::Gate,
    bridges: Mutex<HashMap<u32, StandbyBridge>>,
}

impl ProxyBridgePool {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns a loopback bridge port for `profile_id` matching `proxy_str`:
    /// reuses `running_bridge_port` if already running, otherwise uses a cached standby bridge.
    pub fn resolve_bridge_port(
        &self,
        running_bridge_port: Option<u16>,
        profile_id: u32,
        proxy_str: &str,
    ) -> SyncResult<u16> {
        if let Some(port) = running_bridge_port {
            return Ok(port);
        }

        let _turn = self.writer.reserve();
        let pool = self
            .bridges
            .lock()
            .map_err(|_| "proxy bridge pool lock poisoned")?;
        if let Some((cached_proxy, cached_bridge)) = pool.get(&profile_id)
            && cached_proxy.as_str() == proxy_str
        {
            return Ok(cached_bridge.port());
        }

        drop(pool);
        let bridge = Arc::new(ProxyBridge::start(proxy_str)?);
        let port = bridge.port();
        let old = self
            .bridges
            .lock()
            .map_err(|_| "bridge unavailable")?
            .insert(profile_id, (Zeroizing::new(proxy_str.to_owned()), bridge));
        drop(old);
        Ok(port)
    }

    /// Shuts down all pooled standby bridges cleanly.
    pub fn shutdown_all(&self) {
        let _turn = self.writer.reserve();
        let old = self
            .bridges
            .lock()
            .map(|mut pool| std::mem::take(&mut *pool));
        drop(old);
    }
}
