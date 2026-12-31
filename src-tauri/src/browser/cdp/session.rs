//! Persistent attachment and navigation delivery for startup and newly opened pages.
use super::{
    client::Client,
    startup,
    tabs::create_blank_target,
    targets::{CdpTarget, browser_ws_url, list_page_targets},
    transport::TIMEOUT,
};
use crate::browser::fingerprint_script;
use crate::core::{model::Profile, vault::Result};
use serde_json::json;
use std::{
    collections::{HashMap, HashSet},
    io::{self, BufRead},
    time::{Duration, Instant},
};

fn apply_session_overrides(
    client: &mut Client,
    session_id: &str,
    profile: &Profile,
    script: &str,
    is_fingerprint_patched: bool,
    existing_blank: bool,
) -> Result<Option<u32>> {
    let sid = Some(session_id);
    client.send_command(sid, "Page.enable", json!({}))?;
    let fp = &profile.config.fingerprint;
    if !fp.enabled {
        return Ok(None);
    }
    // Track A: True C++ Fingerprint-Chromium handles Canvas/WebGL/Audio/Fonts/ClientRects/Navigator/Timezone/Lang
    // natively in Blink/Skia. NEVER inject privacy.js prototype overwrites or conflicting Emulation overrides!
    if is_fingerprint_patched {
        if fp.emulates_location() && !profile.config.restricted {
            client.send_command(
                sid,
                "Emulation.setGeolocationOverride",
                fingerprint_script::coordinates(fp),
            )?;
        }
        return Ok(None);
    }
    client.send_command(
        sid,
        "Emulation.setUserAgentOverride",
        fingerprint_script::user_agent_override(fp),
    )?;
    if fp.timezone_mode != "system" && !fp.timezone.is_empty() {
        client.send_command(
            sid,
            "Emulation.setTimezoneOverride",
            json!({"timezoneId":fp.timezone}),
        )?;
    }
    if fp.language_mode != "system"
        && let Some(lang) = fp.languages.first()
    {
        client.send_command(sid, "Emulation.setLocaleOverride", json!({"locale":lang}))?;
    }
    if fp.emulates_location() && !profile.config.restricted {
        client.send_command(
            sid,
            "Emulation.setGeolocationOverride",
            fingerprint_script::coordinates(fp),
        )?;
    }
    if fp.screen_mode == "custom" {
        client.send_command(
            sid,
            "Emulation.setDeviceMetricsOverride",
            json!({
                "width":if fp.mobile() { fp.screen_width } else { 0 },
                "height":if fp.mobile() { fp.screen_height } else { 0 },
                "screenWidth":fp.screen_width,"screenHeight":fp.screen_height,
                "deviceScaleFactor":fp.device_pixel_ratio,
                "mobile":fp.mobile()
            }),
        )?;
    }
    if fp.mobile() {
        client.send_command(
            sid,
            "Emulation.setTouchEmulationEnabled",
            json!({"enabled":true,"maxTouchPoints":5}),
        )?;
    }
    if script.is_empty() {
        return Ok(None);
    }
    // Dedicated workers and out-of-process frames are children of the page.
    attach_children(client, session_id)?;
    // Only an already loaded blank tab has missed its document-start event.
    client.send_command(
        sid,
        "Page.addScriptToEvaluateOnNewDocument",
        json!({"source":script, "runImmediately":existing_blank}),
    )?;
    Ok(Some(client.id))
}

struct PendingDocument<'a> {
    session: String,
    destination: Option<&'a String>,
    waiting: bool,
}

fn attach_children(client: &mut Client, session_id: &str) -> Result<()> {
    client.send_command(
        Some(session_id),
        "Target.setAutoAttach",
        json!({"autoAttach":true,"waitForDebuggerOnStart":true,"flatten":true,
            "filter":[{"type":"worker"},{"type":"iframe"}]}),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn run_fingerprint_session(
    port: u16,
    endpoint: Option<String>,
    profile: &Profile,
    script: &str,
    is_fingerprint_patched: bool,
    deferred_urls: &[String],
    verify_http: bool,
    on_startup: impl FnOnce(bool),
    mut alive: impl FnMut() -> bool,
    mut on_tabs: impl FnMut(Vec<CdpTarget>),
) -> Result<()> {
    let mut delivery = startup::Delivery::new(deferred_urls, on_startup);
    let ws = match endpoint {
        Some(ws) => ws,
        None => browser_ws_url(port)?,
    };
    let mut client = Client::open(&ws)?;
    let inject = !script.is_empty() && !is_fingerprint_patched;
    let worker = inject.then(|| fingerprint_script::worker_script(&profile.config.fingerprint));
    // A network URL passed directly to Target.createTarget can dispatch HTTP
    // before auto-attach. Allocate blank tabs before subscribing to events
    // (Client::call consumes messages), and match destinations by target ID.
    let mut startup = deferred_urls.first();
    let mut background = HashMap::new();
    for url in deferred_urls.iter().skip(1) {
        let id = create_blank_target(&mut client, true)?;
        background.insert(id, url);
    }
    let mut filter = vec![json!({"type":"page"})];
    if inject {
        filter.push(json!({"type":"shared_worker"}));
    }
    client.send_command(
        None,
        "Target.setAutoAttach",
        json!({"autoAttach":true,"waitForDebuggerOnStart":inject,"flatten":true,"filter":filter}),
    )?;
    client.send_command(None, "Target.setDiscoverTargets", json!({"discover": true}))?;
    let mut pages = HashSet::<String>::new();
    let mut monitored = HashSet::<String>::new();
    let mut pending = HashMap::<u32, PendingDocument>::new();
    // Auto-attach, discovery and navigation can all describe the same tab.
    // Batch their invalidations without blocking debugger acknowledgements.
    let mut refresh_at = None;
    while alive() {
        delivery.expire();
        if !delivery.active() {
            for sid in monitored.drain() {
                client.send_command(Some(&sid), "Network.disable", json!({}))?;
            }
        }
        if refresh_at.is_some_and(|at| Instant::now() >= at) {
            match list_page_targets(port) {
                Ok(targets) => {
                    on_tabs(targets);
                    refresh_at = None;
                }
                Err(_) => refresh_at = Some(Instant::now() + Duration::from_secs(2)),
            }
        }
        // A browser exit closes the socket. Bound the wait for the separate
        // keep-profiles-on-exit path and for deferred navigation timeouts.
        let wait = if delivery.active() {
            Duration::from_millis(250)
        } else {
            TIMEOUT
        };
        let until = Instant::now() + wait;
        client
            .socket
            .read_until_deadline(refresh_at.map_or(until, |at| at.min(until)));
        match client.socket.fill_buf() {
            Ok([]) => break,
            Ok(_) => {}
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) =>
            {
                continue;
            }
            Err(e) => return Err(e.into()),
        }
        let msg = client.message(Instant::now() + TIMEOUT)?;
        // CDP dispatches navigation and script registration asynchronously. Wait
        // for the matching registration acknowledgement without consuming another
        // tab's attach events. Never dispatch a startup URL on registration failure.
        let reply_id = msg["id"].as_u64().and_then(|n| u32::try_from(n).ok());
        if reply_id.is_some_and(|id| delivery.reply(id, &msg)) {
            continue;
        }
        if let Some(document) = reply_id.and_then(|id| pending.remove(&id)) {
            let sid = Some(document.session.as_str());
            if document.waiting {
                client.send_command(sid, "Runtime.runIfWaitingForDebugger", json!({}))?;
            }
            if let Some(url) = document.destination {
                if !msg["result"]["identifier"].is_string() {
                    delivery.failed();
                } else if url == "about:blank" {
                    delivery.confirmed();
                } else {
                    let check = verify_http && delivery.active();
                    if check {
                        client.send_command(
                            sid,
                            "Network.enable",
                            json!({"maxTotalBufferSize":0, "maxResourceBufferSize":0}),
                        )?;
                        monitored.insert(document.session.clone());
                    }
                    client.send_command(sid, "Page.navigate", json!({"url":url}))?;
                    delivery.sent(client.id, sid.filter(|_| check));
                }
            }
            continue;
        }
        let changed = match msg["method"].as_str() {
            Some("Network.responseReceived") => {
                delivery.response(&msg);
                false
            }
            Some("Target.attachedToTarget") => {
                let Some(sid) = msg["params"]["sessionId"].as_str() else {
                    continue;
                };
                let target = &msg["params"]["targetInfo"];
                let kind = target["type"].as_str().unwrap_or_default();
                let blank = kind == "page" && target["url"] == "about:blank";
                let destination = if blank {
                    let id = target["targetId"].as_str().unwrap_or_default();
                    background.remove(id).or_else(|| startup.take())
                } else {
                    None
                };
                let waiting = msg["params"]["waitingForDebugger"] == true;
                let mut registration = None;
                match kind {
                    "page" | "iframe" => {
                        registration = apply_session_overrides(
                            &mut client,
                            sid,
                            profile,
                            script,
                            is_fingerprint_patched,
                            blank && destination.is_none_or(|url| url == "about:blank"),
                        )?;
                    }
                    "worker" | "shared_worker" => {
                        if let Some(source) = &worker {
                            attach_children(&mut client, sid)?;
                            client.send_command(
                                Some(sid),
                                "Runtime.evaluate",
                                json!({"expression":source}),
                            )?;
                        }
                    }
                    _ => {}
                }
                if let Some(id) = registration {
                    pending.insert(
                        id,
                        PendingDocument {
                            session: sid.to_owned(),
                            destination,
                            waiting,
                        },
                    );
                } else if waiting {
                    client.send_command(Some(sid), "Runtime.runIfWaitingForDebugger", json!({}))?;
                }
                kind == "page" && pages.insert(sid.to_owned())
            }
            Some("Target.detachedFromTarget") => {
                if let Some(sid) = msg["params"]["sessionId"].as_str() {
                    pending.retain(|_, document| document.session != sid);
                    pages.remove(sid)
                } else {
                    false
                }
            }
            Some("Target.targetCreated" | "Target.targetInfoChanged") => {
                msg["params"]["targetInfo"]["type"] == "page"
            }
            Some("Target.targetDestroyed") => true,
            _ => false,
        };
        if changed {
            let at = Instant::now() + Duration::from_millis(40);
            refresh_at = Some(refresh_at.map_or(at, |prior| prior.min(at)));
        }
    }
    Ok(())
}
