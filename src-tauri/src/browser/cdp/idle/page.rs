//! Bounded, per-target probes for the opt-in idle policy. Never evaluate a
//! page-supplied expression or navigate a target while collecting activity.
use super::types::{FreezeState, Observation, Stamp};
use crate::browser::cdp::{
    client::Client, maintenance::LIFECYCLE_METHOD, targets::CdpTarget, transport::endpoint,
};
use crate::core::Result;
use serde_json::{Value, json};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_millis(180);

// Use a named isolated world so a site's own getters cannot lie about its
// visibility. The only return values are lifecycle flags and monotonic timing.
// No listeners, timers, input text, media metadata or DOM references escape.
const ACTIVITY: &str = r#"(() => {
  if (document.visibilityState === 'visible') return 'visible';
  if (document.visibilityState !== 'hidden' || !document.hidden || document.hasFocus() ||
      document.readyState !== 'complete' || document.prerendering || document.pictureInPictureElement ||
      document.fullscreenElement || window.frames.length || document.designMode === 'on' ||
      navigator.userActivation?.isActive || navigator.mediaSession?.playbackState === 'playing' ||
      !['http:', 'https:'].includes(location.protocol)) return null;
  const focus = document.activeElement;
  if (focus?.isContentEditable || focus?.matches('input,textarea,select,[role=textbox]') ||
      document.querySelector('embed,object,[contenteditable]:not([contenteditable=false]),:user-valid,:user-invalid')) return null;
  for (const media of document.querySelectorAll('video,audio')) {
    if ((!media.paused && !media.ended) || media.srcObject?.active) return null;
  }
  if (!PerformanceObserver.supportedEntryTypes.includes('visibility-state')) return null;
  const events = performance.getEntriesByType('visibility-state');
  const last = events.at(-1);
  if (last?.name !== 'hidden') return null;
  return [events.length, Math.round(last.startTime * 1000)];
})()"#;

pub(crate) fn ordinary(target: &CdpTarget) -> bool {
    crate::network::address::valid(&target.url)
        && !crate::browser::dashboard_url::is_dashboard_url(&target.url)
}

fn verify_address(port: u16, target: &CdpTarget) -> Result<()> {
    let (actual, path) = endpoint(&target.ws_url)?;
    if actual != port
        || target.id.is_empty()
        || path.strip_prefix("devtools/page/") != Some(target.id.as_str())
    {
        return Err("CDP 页面地址不匹配".into());
    }
    Ok(())
}

fn observation(reply: &Value, loader: &str) -> Observation {
    let value = &reply["result"]["value"];
    if reply.get("exceptionDetails").is_some() {
        return Observation::Busy;
    }
    if value == "visible" {
        return Observation::Visible;
    }
    let Some(visibility_changes) = value[0].as_u64().filter(|&n| n > 0) else {
        return Observation::Busy;
    };
    let Some(hidden_at) = value[1].as_u64() else {
        return Observation::Busy;
    };
    Observation::Hidden(Stamp {
        loader: loader.to_owned(),
        visibility_changes,
        hidden_at,
    })
}

fn collection_ready(result: &Value, hidden_only: bool, interval: Duration) -> bool {
    result.get("exceptionDetails").is_none()
        && result["result"]["value"]
            .as_f64()
            .is_some_and(|ms| ms >= 0.0 && (!hidden_only || ms >= interval.as_secs_f64() * 1000.0))
}

pub(crate) struct Page {
    client: Client,
    context: u64,
    loader: String,
}

impl Page {
    pub(crate) fn open(port: u16, target: &CdpTarget) -> Result<Self> {
        verify_address(port, target)?;
        let mut client = Client::open_with_timeout(&target.ws_url, TIMEOUT)?;
        client.call_with_timeout("Page.enable", json!({}), TIMEOUT)?;
        let tree = client.call_with_timeout("Page.getFrameTree", json!({}), TIMEOUT)?;
        let frame = &tree["frameTree"]["frame"];
        let frame_id = frame["id"].as_str().ok_or("CDP 缺少主帧")?;
        let loader = frame["loaderId"]
            .as_str()
            .filter(|id| !id.is_empty())
            .ok_or("CDP 缺少文档")?;
        let frame_url = frame["url"].as_str().ok_or("CDP 缺少网址")?;
        if !ordinary(target) || frame_url.split('#').next() != target.url.split('#').next() {
            return Err("CDP 标签页已跳转".into());
        }
        let world = client.call_with_timeout(
            "Page.createIsolatedWorld",
            json!({"frameId":frame_id, "worldName":"LumaBrowse idle observation"}),
            TIMEOUT,
        )?;
        let context = world["executionContextId"]
            .as_u64()
            .ok_or("CDP 缺少隔离上下文")?;
        Ok(Self {
            client,
            context,
            loader: loader.to_owned(),
        })
    }

    pub(crate) fn inspect(&mut self) -> Result<Observation> {
        let reply = self.client.call_with_timeout(
            "Runtime.evaluate",
            json!({"contextId": self.context, "expression": ACTIVITY, "returnByValue": true,
                   "silent": true, "disableBreaks": true, "timeout": 120}),
            TIMEOUT,
        )?;
        Ok(observation(&reply, &self.loader))
    }

    /// The second observation uses the original execution context. A navigation
    /// invalidates it, and a foreground transition changes the visibility stamp.
    pub(crate) fn prepare(&mut self, expected: &Stamp) -> bool {
        matches!(self.inspect(), Ok(Observation::Hidden(actual)) if actual == *expected)
            && self.client.socket.get_ref().set_nonblocking(true).is_ok()
    }

    // A visible-mode window must have stayed hidden for the entire interval.
    // An unattended headless renderer can legitimately report visible and
    // focused. Neither mode should interrupt playback or an active response.
    pub(crate) fn prepare_collection(&mut self, hidden_only: bool, interval: Duration) -> bool {
        let expression = r#"(() => {
            if (document.readyState !== 'complete' || document.prerendering ||
                navigator.userActivation?.isActive || document.pictureInPictureElement ||
                document.fullscreenElement || navigator.mediaSession?.playbackState === 'playing' ||
                document.querySelector('[aria-busy="true"]')) return -1;
            for (const media of document.querySelectorAll('video,audio')) {
                if ((!media.paused && !media.ended) || media.srcObject?.active) return -1;
            }
            if (!document.hidden || document.hasFocus()) return 0;
            const last = performance.getEntriesByType('visibility-state').at(-1);
            return last?.name === 'hidden' ? performance.now() - last.startTime : 0;
        })()"#;
        let Ok(result) = self.client.call_with_timeout(
            "Runtime.evaluate",
            json!({"contextId":self.context,"expression":expression,"returnByValue":true,
                "silent":true,"disableBreaks":true,"timeout":120}),
            TIMEOUT,
        ) else {
            return false;
        };
        collection_ready(&result, hidden_only, interval)
            && self.client.socket.get_ref().set_nonblocking(true).is_ok()
    }

    pub(crate) fn submit_collection(&mut self) -> bool {
        // One context-preserving GC request. Never tear down JavaScript
        // contexts, reload the page, or force a working-set trim.
        self.client
            .send_command(None, "HeapProfiler.collectGarbage", json!({}))
            .is_ok()
    }

    pub(crate) fn finish_collection(mut self) {
        // Unsupported targets, timeouts and disconnects all consume the
        // cooldown. Don't retry an unconfirmed command.
        if self.client.socket.get_ref().set_nonblocking(false).is_ok() {
            let _ = self.client.receive_reply(TIMEOUT);
        }
    }

    pub(crate) fn submit(&mut self) -> bool {
        self.client
            .send_command(None, LIFECYCLE_METHOD, json!({"state":"frozen"}))
            .is_ok()
    }

    pub(crate) fn confirm(mut self) -> FreezeState {
        if self.client.socket.get_ref().set_nonblocking(false).is_err() {
            return FreezeState::Unconfirmed;
        }
        lifecycle_reply(self.client.receive_reply(TIMEOUT).ok().as_ref())
    }
}

// Only a matching protocol rejection proves the command didn't take effect.
// A timeout, disconnect or malformed reply cannot safely trigger a retry.
fn lifecycle_reply(reply: Option<&Value>) -> FreezeState {
    match reply {
        Some(value) if value.get("result").is_none() && value["error"]["code"].is_i64() => {
            FreezeState::Watching
        }
        Some(value) if value.get("error").is_none() && value["result"].is_object() => {
            FreezeState::Frozen
        }
        _ => FreezeState::Unconfirmed,
    }
}

pub(crate) fn resume(port: u16, target: &CdpTarget) -> Result<()> {
    verify_address(port, target)?;
    let mut client = Client::open_with_timeout(&target.ws_url, TIMEOUT)?;
    client.call_with_timeout(LIFECYCLE_METHOD, json!({"state":"active"}), TIMEOUT)?;
    Ok(())
}

#[cfg(test)]
mod tests;
