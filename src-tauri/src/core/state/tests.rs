use super::*;
use crate::browser::{cdp::CdpTarget, win32_layout::BrowserProcess};
use std::{
    io::{BufRead, BufReader, Write},
    os::windows::{io::IntoRawHandle, process::CommandExt},
    process::{ChildStdin, Command, Stdio},
    time::Duration,
};

pub(super) fn browser(profile_id: u32, pid: u32) -> Arc<LiveBrowser> {
    Arc::new(LiveBrowser {
        profile_id,
        engine_family: "chromium".into(),
        engine_label: "Test".into(),
        pid,
        cdp_port: None,
        webdriver_port: None,
        webdriver_session: Mutex::new(None),
        bridge: None,
        alive: Arc::new(AtomicBool::new(true)),
        control: Mutex::new(None),
        tabs: Mutex::new(Vec::new()),
        started_at: now(),
        launch_ms: AtomicU64::new(0),
        launch_mode: Mutex::new(LaunchMode::Headless),
    })
}

// Use a private pipe to release a real child on demand. Measure from release,
// excluding process startup, and exercise both kinds of owned process handle.
fn waiting_child(native: bool) -> Result<(BrowserProcess, ChildStdin)> {
    let mut child = Command::new("cmd.exe")
        .args(["/D", "/Q", "/C", "echo ready&set /p gate="])
        .creation_flags(windows::Win32::System::Threading::CREATE_NO_WINDOW.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let gate = child.stdin.take().ok_or("missing stdin")?;
    let mut ready = String::new();
    BufReader::new(child.stdout.take().ok_or("missing stdout")?).read_line(&mut ready)?;
    assert_eq!(ready.trim(), "ready");
    let proc = if native {
        BrowserProcess::Win32 {
            pid: child.id(),
            handle: child.into_raw_handle() as isize,
        }
    } else {
        BrowserProcess::Std(child)
    };
    Ok((proc, gate))
}

#[test]
fn process_watcher_handles_both_exit_signals_under_200ms() -> Result<()> {
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let state = AppState::init(root.clone(), root.clone())?;
    let weak = Arc::downgrade(&state);
    state.ai_activity.on_change(move |_| {
        if let Some(state) = weak.upgrade() {
            assert!(state.sessions.try_lock().is_ok());
        }
    });
    for native in [false, true] {
        let (child, mut gate) = waiting_child(native)?;
        let session = browser(1, child.id());
        state
            .sessions
            .lock()
            .or_recover()
            .insert(1, session.clone());
        state.ai_activity.start_profile(1);
        state.ai_activity.set_takeover(1, true, None, None);
        let watcher = state.spawn_process_watcher(child, session.clone(), None)?;
        thread::sleep(Duration::from_millis(25));
        assert!(session.alive.load(Ordering::Acquire));
        let start = Instant::now();
        writeln!(gate, "exit\r")?;
        drop(gate);
        watcher.join().map_err(|_| "watcher panicked")?;
        let elapsed = start.elapsed();
        eprintln!("native={native}, watcher exit {elapsed:?}");
        assert!(elapsed < Duration::from_millis(200), "{elapsed:?}");
        assert!(!session.alive.load(Ordering::Acquire));
        assert!(state.ai_activity.summary(1, 40).is_none());
        assert!(state.running_ids().is_empty());
    }
    drop(state);
    let _ = std::fs::remove_dir_all(root);
    Ok(())
}

#[test]
fn stale_exit_preserves_relaunched_session_and_explicit_close_joins() -> Result<()> {
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let state = AppState::init(root.clone(), root.clone())?;
    let (old, gate) = waiting_child(true)?;
    let old_session = browser(1, old.id());
    state
        .sessions
        .lock()
        .or_recover()
        .insert(1, old_session.clone());
    let old_watcher = state.spawn_process_watcher(old, old_session, None)?;
    let (new, new_gate) = waiting_child(false)?;
    let current = browser(1, new.id());
    state
        .sessions
        .lock()
        .or_recover()
        .insert(1, current.clone());
    let watcher = state.spawn_process_watcher(new, current.clone(), None)?;
    drop(gate);
    old_watcher.join().map_err(|_| "old watcher panicked")?;
    assert!(state.running_ids().contains(&1));
    assert!(current.alive.load(Ordering::Acquire));
    let release = thread::spawn(move || {
        thread::sleep(Duration::from_millis(80));
        drop(new_gate);
    });
    assert_eq!(state.close_all_profiles(None), 1);
    release.join().map_err(|_| "gate failed")?;
    watcher.join().map_err(|_| "new watcher panicked")?;
    assert!(state.running_ids().is_empty());
    assert!(!current.alive.load(Ordering::Acquire));
    drop(state);
    let _ = std::fs::remove_dir_all(root);
    Ok(())
}

#[test]
fn navigation_burst_coalesces_and_shutdown_flush_survives_reopen() -> Result<()> {
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let state = AppState::init(root.clone(), root.clone())?;
    let id = state.library.read().or_recover().profiles[0].id;
    let session = browser(id, 0);
    state
        .sessions
        .lock()
        .or_recover()
        .insert(id, session.clone());
    let navigate = |n| {
        *session.tabs.lock().or_recover() = vec![CdpTarget {
            id: "tab".into(),
            url: format!("https://example.org/{n}"),
            title: String::new(),
            ws_url: String::new(),
        }];
        state.save_live_recovery_snapshot();
    };
    for n in 1..=80 {
        navigate(n);
    }
    assert_eq!(state.recovery_commits.load(Ordering::Acquire), 0);
    let deadline = Instant::now() + Duration::from_secs(5);
    while state.recovery_commits.load(Ordering::Acquire) == 0 && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(state.recovery_commits.load(Ordering::Acquire), 1);
    let saved = state
        .storage
        .with(|db| db.load_live_session())
        .ok_or("missing recovery")?;
    assert_eq!(saved.windows[0].tabs, ["https://example.org/80"]);
    navigate(81);
    state.flush_live_recovery_snapshot()?;
    assert_eq!(state.recovery_commits.load(Ordering::Acquire), 2);
    navigate(82);
    state.flush_all()?;
    state.flush_all()?;
    assert_eq!(state.recovery_commits.load(Ordering::Acquire), 3);
    drop(state);
    // Read back directly from redb, without relying on the JSON sidecar.
    std::fs::remove_file(root.join("live_session.json"))?;
    let fresh = AppState::init(root.clone(), root.clone())?;
    let saved = fresh
        .recovery
        .lock()
        .or_recover()
        .clone()
        .ok_or("reopen lost recovery")?;
    assert_eq!(saved.windows[0].tabs, ["https://example.org/82"]);
    fresh.replace_live_recovery_snapshot()?;
    assert!(fresh.storage.with(|db| db.load_live_session()).is_none());
    drop(fresh);
    let _ = std::fs::remove_dir_all(root);
    Ok(())
}

#[tokio::test]
async fn preference_burst_commits_once_and_reopens() -> Result<()> {
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let state = AppState::init(root.clone(), root.clone())?;
    let saves = (0..20).map(|i| {
        let state = state.clone();
        async move {
            state
                .library
                .write()
                .or_recover()
                .prefs
                .column_widths
                .insert("name".into(), 100 + i);
            state.persist_preferences().await
        }
    });
    futures_util::future::try_join_all(saves).await?;
    assert_eq!(state.commits.load(Ordering::Relaxed), 1);
    drop(state);
    let fresh = AppState::init(root.clone(), root.clone())?;
    assert_eq!(
        fresh
            .library
            .read()
            .or_recover()
            .prefs
            .column_widths
            .get("name"),
        Some(&119)
    );
    drop(fresh);
    let _ = std::fs::remove_dir_all(root);
    Ok(())
}

#[test]
fn cache_maintenance_excludes_launching_and_live_sessions() -> Result<()> {
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let state = AppState::init(root.clone(), root.clone())?;
    let id = state
        .library
        .read()
        .or_recover()
        .profiles
        .first()
        .ok_or("seed profile")?
        .id;
    let dir = root
        .join("sessions")
        .join(id.to_string())
        .join("Default/Code Cache");
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("test"), b"test")?;
    state.opening_profiles.lock().or_recover().insert(id);
    assert_eq!(state.scan_browser_caches().running_skipped, 1);
    assert_eq!(state.clean_browser_caches(None)?.files_removed, 0);
    state
        .sessions
        .lock()
        .or_recover()
        .insert(id, browser(id, 0));
    state.opening_profiles.lock().or_recover().remove(&id);
    assert_eq!(state.clean_browser_caches(Some(id))?.running_skipped, 1);
    state.sessions.lock().or_recover().remove(&id);
    assert_eq!(state.clean_browser_caches(Some(id))?.reclaimed_bytes, 4);
    drop(state);
    let _ = std::fs::remove_dir_all(root);
    Ok(())
}

#[test]
fn geo_alignment_is_reversible_idempotent_and_bound_to_the_full_route() -> Result<()> {
    use crate::browser::snapshots;
    use crate::network::geo_policy::ProbeResult;
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let state = AppState::init(root.clone(), root.clone())?;
    let align = || state.align_profile_to_proxy_geo(None, 1, false);
    assert!(align().unwrap_err().to_string().contains("未绑定代理"));
    let proxy = "http://one:secret@127.0.0.1:19002";
    let other = "http://two:secret@127.0.0.1:19002";
    let at = now();
    let probe = ProbeResult {
        ok: true,
        at,
        ip: "192.0.2.4".into(),
        country_code: "JP".into(),
        timezone: "Asia/Tokyo".into(),
        latitude: Some(35.68),
        longitude: Some(139.69),
        ..Default::default()
    };
    let route_id = {
        let mut lib = state.library.write().or_recover();
        lib.get_mut(1)?.config.proxy = other.into();
        let id = lib.save_route(None, "test", proxy, "", "")?.id;
        let r = &mut lib.routes[0];
        r.record_probe(&probe);
        assert!(r.fresh_geo(at + 900).is_some());
        assert!(r.fresh_geo(at + 901).is_none());
        assert!(r.fresh_geo(at - 1).is_none());
        id
    };
    assert!(align().is_err());
    let before = {
        let mut lib = state.library.write().or_recover();
        let cfg = &mut lib.get_mut(1)?.config;
        cfg.proxy = proxy.into();
        cfg.fingerprint.timezone = "UTC".into();
        cfg.fingerprint.webrtc = "real".into();
        cfg.fingerprint.geolocation_mode = "prompt".into();
        cfg.clone()
    };
    let manual = snapshots::create_snapshot(&root, 1, "manual", &before, vec![], vec![])?;
    let report = align()?;
    assert_eq!(report.source, "cached_route");
    assert_eq!(report.timezone, "Asia/Tokyo");
    assert_eq!(report.languages[0], "ja-JP");
    assert_eq!(report.webrtc_mode, "proxy_only");
    assert_eq!(report.latitude, probe.latitude);
    let id = report.snapshot_id.as_deref().ok_or("missing snapshot")?;
    assert_ne!(id, manual.id);
    for key in [id, &manual.id] {
        assert_eq!(
            snapshots::load_snapshot_for_restore(&root, 1, key)?.config,
            before
        );
    }
    let again = align()?;
    assert!(again.snapshot_id.is_none() && again.changed_fields.is_empty());
    assert_eq!(snapshots::list_snapshots(&root, 1).len(), 2);
    let saved = state.storage.with(|db| db.load_library())?;
    assert_eq!(saved.get(1)?.config.fingerprint.webrtc, "proxy_only");
    assert_eq!(saved.get(1)?.config.fingerprint.geo_longitude, 139.69);
    {
        let mut lib = state.library.write().or_recover();
        let updated = lib.save_route(Some(&route_id), "test", other, "", "")?;
        assert!(updated.cached_probe.is_none());
        assert!(updated.timezone.is_empty() && updated.last_ip.is_empty());
    }
    assert!(align().is_err());
    drop(state);
    std::fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn geo_alignment_fails_closed_on_snapshot_error() -> Result<()> {
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let state = AppState::init(root.clone(), root.clone())?;
    let before = {
        let mut lib = state.library.write().or_recover();
        let route = lib.save_route(None, "route", "http://127.0.0.1:19871", "", "")?;
        lib.routes[0].record_probe(&crate::network::geo_policy::ProbeResult {
            at: now(),
            ok: true,
            ip: "203.0.113.99".into(),
            timezone: "Asia/Tokyo".into(),
            country_code: "JP".into(),
            ..Default::default()
        });
        let cfg = &mut lib.get_mut(1)?.config;
        cfg.proxy = route.address;
        cfg.fingerprint.webrtc = "real".into();
        cfg.clone()
    };
    let dest = root.join("snapshots");
    std::fs::create_dir_all(&dest)?;
    std::fs::write(dest.join("1"), b"not a directory")?;
    assert!(state.align_profile_to_proxy_geo(None, 1, false).is_err());
    assert_eq!(state.library.read().or_recover().get(1)?.config, before);
    drop(state);
    std::fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn external_takeover_blocks_single_and_multi_profile_mutations_only() -> Result<()> {
    use crate::automation::control_api::ApiAction::*;
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let state = AppState::init(root.clone(), root.clone())?;
    state.sessions.lock().or_recover().insert(1, browser(1, 0));
    state.ai_activity.start_profile(1);
    state.ai_activity.set_takeover(1, true, None, None);
    let action = |a| state.control_action(None, a);
    let click = || PageClick {
        id: 1,
        args: Default::default(),
    };
    for mutation in [
        click(),
        AlignProfileGeo {
            id: 1,
            probe_if_missing: true,
        },
        FreezeInactiveTabs {
            id: 1,
            keep_target_id: None,
        },
        OptimizeMemory {
            profile_id: Some(1),
            include_manager: false,
        },
        OptimizeMemory {
            profile_id: None,
            include_manager: false,
        },
        PageType {
            id: 1,
            args: Default::default(),
        },
        PageEval {
            id: 1,
            args: Default::default(),
        },
        PageOpenUrl {
            id: 1,
            args: Default::default(),
        },
        PageRecover {
            id: 1,
            args: Default::default(),
        },
        OpenProfile {
            id: 1,
            mode: Some(LaunchMode::Visible),
            urls: None,
        },
        SwitchMode {
            id: 1,
            mode: LaunchMode::Visible,
        },
        CloseProfile { id: 1 },
        HibernateProfile {
            id: 1,
            reason: String::new(),
        },
        HibernateAll {
            reason: String::new(),
        },
        HotSwapProxy {
            id: 1,
            proxy: String::new(),
        },
        SyncBroadcast {
            profile_ids: vec![2, 1],
            action: serde_json::Value::Null,
            humanize: false,
        },
        RunRpaMacro {
            profile_ids: vec![2, 1],
            macro_id: String::new(),
            stagger_ms: 0,
        },
    ] {
        assert!(matches!(action(mutation),Err((423,msg)) if msg.contains("交还 AI")));
    }
    assert!(action(ListProfiles).is_ok());
    assert!(
        matches!(action(AiActivity{id:None}),Ok(v) if v[0]["recentEvents"].as_array().is_some_and(|a|a.len()==8))
    );
    assert!(
        matches!(action(AiActivity{id:Some(1)}),Ok(v) if v["humanTakeover"]==true && v["recentEvents"][0]["ok"]==false)
    );
    // No transport in this fixture: an unblocked request reaches backend resolution.
    assert!(matches!(
        action(PageSnapshot {
            id: 1,
            args: Default::default()
        }),
        Err((409, _))
    ));
    state.ai_activity.set_takeover(1, false, None, None);
    assert!(matches!(action(click()), Err((409, _))));
    state.sessions.lock().or_recover().remove(&1);
    drop(state);
    let _ = std::fs::remove_dir_all(root);
    Ok(())
}

#[test]
fn concurrent_tab_listing_and_recovery_use_independent_snapshots() -> Result<()> {
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let state = AppState::init(root.clone(), root.clone())?;
    state.log_activity(
        None,
        "warn",
        "api_key=private",
        "http://a:private@localhost",
    );
    assert!(!serde_json::to_string(&*state.activities.lock().or_recover())?.contains("private"));
    let before = state.session_snapshot();
    assert!(state.sessions.try_lock().is_ok());
    assert!(before.is_empty());
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for _ in 0..10 {
                state.replace_live_recovery_snapshot().unwrap()
            }
        });
        scope.spawn(|| {
            for _ in 0..100 {
                assert!(
                    state
                        .control_action(
                            None,
                            crate::automation::control_api::ApiAction::ListRunningTabs
                        )
                        .is_ok()
                );
                state.library.write().or_recover().prefs.api_enabled = false;
            }
        });
    });
    drop(state);
    std::fs::remove_dir_all(root)?;
    Ok(())
}
