//! Multi-Window Synchronizer & Lightweight RPA Macro Engine:
//! - Broadcasts actions concurrently across N running Chromium CDP / Servo WebDriver windows
//!   with anti-detect humanization jitter (staggered 30..120ms delay + ±2px click offset)
//!   and per-window line-split text dispatch!
//! - Stores & executes reusable multi-step RPA macros cleanly with isolated per-profile error reporting.
use crate::browser::{
    cdp,
    page_automation::{self, ClickArgs, EvalArgs, OpenUrlArgs, PageBackend, TypeArgs, WaitArgs},
    webdriver,
};
use crate::core::{clock::now, vault::Result};
use serde_json::Value;
use std::time::Instant;

mod storage;
mod types;
mod workers;
pub use storage::{delete_macro, load_macros, save_macro};

pub use types::*;

fn deterministic_jitter(seed: u64, idx: usize) -> (u64, f64, f64) {
    let mut x = seed.wrapping_add((idx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    let delay = 30 + (x % 91); // 30..=120ms anti-detect humanization stagger
    let dx = ((x >> 8) % 5) as f64 - 2.0; // -2..=+2 px
    let dy = ((x >> 16) % 5) as f64 - 2.0;
    (delay, dx, dy)
}

fn execute_sync_one(
    backend: &PageBackend,
    action: &SyncBroadcastAction,
    idx: usize,
    dx: f64,
    dy: f64,
) -> Result<String> {
    match action {
        SyncBroadcastAction::OpenUrl { url } => {
            let v = page_automation::open_url(
                backend,
                &OpenUrlArgs {
                    url: url.clone(),
                    target_id: None,
                    wait_ms: None,
                },
            )?;
            Ok(v["url"].as_str().unwrap_or(url).to_owned())
        }
        SyncBroadcastAction::Click {
            selector,
            text,
            x,
            y,
        } => {
            let v = page_automation::click(
                backend,
                &ClickArgs {
                    ref_id: None,
                    selector: selector.clone(),
                    text: text.clone(),
                    x: x.map(|v| (v + dx).max(0.0)),
                    y: y.map(|v| (v + dy).max(0.0)),
                    target_id: None,
                },
            )?;
            if v["matched"] == false || v["clicked"] == false {
                return Err("未找到目标元素".into());
            }
            Ok(v["tag"].as_str().unwrap_or("clicked").to_owned())
        }
        SyncBroadcastAction::Type {
            selector,
            text,
            split_lines,
            clear,
            press_enter,
        } => {
            let chosen = if *split_lines {
                let lines: Vec<&str> = text.lines().filter(|l| !l.is_empty()).collect();
                if lines.is_empty() {
                    text.clone()
                } else {
                    lines[idx % lines.len()].to_owned()
                }
            } else {
                text.clone()
            };
            let v = page_automation::type_text(
                backend,
                &TypeArgs {
                    selector: Some(selector.clone()),
                    ref_id: None,
                    text: chosen,
                    clear: *clear,
                    press_enter: *press_enter,
                    target_id: None,
                },
            )?;
            if v["matched"] == false || v["typed"] == false {
                return Err("未找到输入元素".into());
            }
            Ok(format!("len={}", v["length"].as_u64().unwrap_or(0)))
        }
        SyncBroadcastAction::Scroll { delta_x, delta_y } => {
            let expr = format!(
                "window.scrollBy({}, {}); return {{ x: window.scrollX, y: window.scrollY }};",
                delta_x.clamp(-5000.0, 5000.0),
                delta_y.clamp(-5000.0, 5000.0)
            );
            let _ = page_automation::eval_js(
                backend,
                &EvalArgs {
                    expression: expr,
                    target_id: None,
                },
            )?;
            Ok("scrolled".into())
        }
        SyncBroadcastAction::Reload => match backend {
            PageBackend::Cdp(_) => {
                let _ = page_automation::eval_js(
                    backend,
                    &EvalArgs {
                        expression: "location.reload(); return true;".into(),
                        target_id: None,
                    },
                )?;
                Ok("reloaded".into())
            }
            PageBackend::WebDriver { port, session_id } => {
                webdriver::refresh(*port, session_id)?;
                Ok("reloaded".into())
            }
        },
        SyncBroadcastAction::History { delta } => match backend {
            PageBackend::Cdp(_) => {
                let expr = if *delta < 0 {
                    "history.back(); return true;"
                } else {
                    "history.forward(); return true;"
                };
                let _ = page_automation::eval_js(
                    backend,
                    &EvalArgs {
                        expression: expr.into(),
                        target_id: None,
                    },
                )?;
                Ok("history".into())
            }
            PageBackend::WebDriver { port, session_id } => {
                if *delta < 0 {
                    webdriver::go_back(*port, session_id)?;
                } else {
                    webdriver::go_forward(*port, session_id)?;
                }
                Ok("history".into())
            }
        },
        SyncBroadcastAction::NewTab { url } => match backend {
            PageBackend::Cdp(port) => {
                let t = cdp::create_tab(*port, url)?;
                Ok(t.id)
            }
            PageBackend::WebDriver { port, session_id } => {
                let t = webdriver::new_tab(*port, session_id, url)?;
                Ok(t.id)
            }
        },
    }
}

/// Broadcasts a Synchronizer action across multiple running browser backends in parallel,
/// applying optional anti-detect humanization stagger (30..120ms) & micro coordinate offset.
pub fn run_sync_broadcast(
    targets: Vec<(u32, PageBackend)>,
    action: SyncBroadcastAction,
    humanize: bool,
) -> SyncBroadcastReport {
    run_sync_guarded(targets, action, humanize, &|_| Ok(()))
}

pub fn run_sync_guarded(
    targets: Vec<(u32, PageBackend)>,
    action: SyncBroadcastAction,
    humanize: bool,
    check: &(impl Fn(u32) -> Result<()> + Sync),
) -> SyncBroadcastReport {
    let started = Instant::now();
    let seed = now().wrapping_mul(6364136223846793005);
    let total = targets.len();
    let mut outcomes = workers::run(targets, |idx, (profile_id, backend)| {
        let (delay_ms, dx, dy) = if humanize && idx > 0 {
            let (j, ox, oy) = deterministic_jitter(seed, idx);
            ((idx as u64).saturating_mul(j).min(1500), ox, oy)
        } else {
            (0, 0.0, 0.0)
        };
        match workers::pause(started, delay_ms, profile_id, check)
            .and_then(|_| execute_sync_one(&backend, &action, idx, dx, dy))
        {
            Ok(detail) => SyncProfileOutcome {
                profile_id,
                ok: true,
                delay_ms,
                detail,
                error: String::new(),
            },
            Err(e) => SyncProfileOutcome {
                profile_id,
                ok: false,
                delay_ms,
                detail: String::new(),
                error: e.to_string(),
            },
        }
    });
    outcomes.sort_by_key(|o| o.profile_id);
    let succeeded = outcomes.iter().filter(|o| o.ok).count();
    let failed = total.saturating_sub(succeeded);
    SyncBroadcastReport {
        total,
        succeeded,
        failed,
        elapsed_ms: started.elapsed().as_millis() as u64,
        outcomes,
    }
}

pub fn run_macro_on_targets(
    targets: Vec<(u32, PageBackend)>,
    item: &RpaMacro,
    stagger_ms: u64,
) -> RpaRunReport {
    run_macro_guarded(targets, item, stagger_ms, &|_| Ok(()))
}

pub fn run_macro_guarded(
    targets: Vec<(u32, PageBackend)>,
    item: &RpaMacro,
    stagger_ms: u64,
    check: &(impl Fn(u32) -> Result<()> + Sync),
) -> RpaRunReport {
    let started = Instant::now();
    let total = targets.len();
    let total_steps = item.steps.len();
    let stagger = stagger_ms.min(5000);
    let mut outcomes = workers::run(targets, |idx, (profile_id, backend)| {
        let p_start = Instant::now();
        if let Err(err) = workers::pause(
            started,
            stagger.saturating_mul(idx as u64),
            profile_id,
            check,
        ) {
            return RpaProfileRunOutcome {
                profile_id,
                ok: false,
                completed_steps: 0,
                total_steps,
                elapsed_ms: p_start.elapsed().as_millis() as u64,
                last_result: Value::Null,
                error: err.to_string(),
            };
        }
        let mut completed = 0usize;
        let mut last_val = Value::Null;
        for step in &item.steps {
            let res = check(profile_id).and_then(|_| match step.clone() {
                RpaStep::OpenUrl { url, wait_ms } => page_automation::open_url(
                    &backend,
                    &OpenUrlArgs {
                        url,
                        target_id: None,
                        wait_ms,
                    },
                ),
                RpaStep::Wait {
                    selector,
                    text,
                    timeout_ms,
                } => page_automation::wait_for(
                    &backend,
                    &WaitArgs {
                        selector,
                        text,
                        timeout_ms,
                        target_id: None,
                    },
                ),
                RpaStep::Click {
                    selector,
                    text,
                    x,
                    y,
                } => page_automation::click(
                    &backend,
                    &ClickArgs {
                        ref_id: None,
                        selector,
                        text,
                        x,
                        y,
                        target_id: None,
                    },
                ),
                RpaStep::Type {
                    selector,
                    text,
                    clear,
                    press_enter,
                } => page_automation::type_text(
                    &backend,
                    &TypeArgs {
                        selector: Some(selector),
                        ref_id: None,
                        text,
                        clear,
                        press_enter,
                        target_id: None,
                    },
                ),
                RpaStep::Eval { expression } => page_automation::eval_js(
                    &backend,
                    &EvalArgs {
                        expression,
                        target_id: None,
                    },
                ),
                RpaStep::Sleep { ms } => {
                    workers::pause(Instant::now(), ms.min(15_000), profile_id, check)?;
                    Ok(serde_json::json!({ "sleptMs": ms.min(15_000) }))
                }
            });
            match res {
                Ok(v) => {
                    completed += 1;
                    last_val = v;
                }
                Err(e) => {
                    return RpaProfileRunOutcome {
                        profile_id,
                        ok: false,
                        completed_steps: completed,
                        total_steps,
                        elapsed_ms: p_start.elapsed().as_millis() as u64,
                        last_result: last_val,
                        error: e.to_string(),
                    };
                }
            }
        }
        RpaProfileRunOutcome {
            profile_id,
            ok: true,
            completed_steps: completed,
            total_steps,
            elapsed_ms: p_start.elapsed().as_millis() as u64,
            last_result: last_val,
            error: String::new(),
        }
    });
    outcomes.sort_by_key(|o| o.profile_id);
    let succeeded = outcomes.iter().filter(|o| o.ok).count();
    let failed = total.saturating_sub(succeeded);
    RpaRunReport {
        macro_id: item.id.clone(),
        macro_name: item.name.clone(),
        total,
        succeeded,
        failed,
        elapsed_ms: started.elapsed().as_millis() as u64,
        outcomes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::webdriver::tests::spawn_mock_webdriver;
    use std::fs;
    use std::sync::atomic::Ordering;
    use std::time::Duration;

    #[test]
    fn synchronizer_broadcast_and_rpa_macro_store_and_run() -> Result<()> {
        let dir = std::env::temp_dir().join(format!("luma-v4-rpa-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir)?;

        let (p1, s1, h1) = spawn_mock_webdriver();
        let (p2, s2, h2) = spawn_mock_webdriver();
        let sid1 = webdriver::create_session(p1, Duration::from_secs(2))?;
        let sid2 = webdriver::create_session(p2, Duration::from_secs(2))?;

        let report = run_sync_broadcast(
            vec![
                (
                    1,
                    PageBackend::WebDriver {
                        port: p1,
                        session_id: sid1.clone(),
                    },
                ),
                (
                    2,
                    PageBackend::WebDriver {
                        port: p2,
                        session_id: sid2.clone(),
                    },
                ),
            ],
            SyncBroadcastAction::Type {
                selector: "#q".into(),
                text: "line-one\nline-two".into(),
                split_lines: true,
                clear: Some(true),
                press_enter: Some(false),
            },
            true,
        );
        assert_eq!(report.total, 2);
        assert_eq!(report.succeeded, 2);
        assert!(report.outcomes[1].delay_ms >= 30);

        let saved = save_macro(
            &dir,
            RpaMacro {
                id: String::new(),
                name: "每日巡检宏".into(),
                description: "打开并点击".into(),
                steps: vec![
                    RpaStep::OpenUrl {
                        url: "https://example.org/checkin".into(),
                        wait_ms: None,
                    },
                    RpaStep::Click {
                        selector: Some("#go".into()),
                        text: None,
                        x: None,
                        y: None,
                    },
                ],
                updated_at: 0,
            },
        )?;
        assert_eq!(load_macros(&dir)?.len(), 1);

        let run_rep = run_macro_on_targets(
            vec![
                (
                    1,
                    PageBackend::WebDriver {
                        port: p1,
                        session_id: sid1,
                    },
                ),
                (
                    2,
                    PageBackend::WebDriver {
                        port: p2,
                        session_id: sid2,
                    },
                ),
            ],
            &saved,
            10,
        );
        assert_eq!(run_rep.succeeded, 2);
        assert_eq!(run_rep.outcomes[0].completed_steps, 2);

        assert!(delete_macro(&dir, &saved.id)?);
        assert!(load_macros(&dir)?.is_empty());

        s1.store(true, Ordering::Release);
        s2.store(true, Ordering::Release);
        let _ = h1.join();
        let _ = h2.join();
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }
}
