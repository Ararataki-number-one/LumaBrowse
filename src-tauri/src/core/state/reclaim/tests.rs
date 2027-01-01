use super::super::tests::browser;
use super::*;

const IDLE: Duration = Duration::from_secs(600);

fn session(id: u32) -> Arc<LiveBrowser> {
    let mut b = browser(id, 100 + id);
    Arc::get_mut(&mut b).unwrap().cdp_port = Some(9000 + id as u16);
    b
}

#[test]
fn no_sessions_no_deadline_or_work() {
    let ai = AiActivityTracker::default();
    ai.start_profile(1);
    let now = Instant::now() + IDLE;
    let closed = session(1);
    closed.alive.store(false, Ordering::Release);
    for input in [vec![], vec![closed], vec![browser(1, 22)]] {
        let (delay, work) = plan(&ai, input.into_iter(), now, IDLE);
        assert_eq!(delay, None);
        assert!(work.is_empty());
    }
}

#[test]
fn cooldown_is_per_window_and_failures_do_not_retry() {
    let ai = AiActivityTracker::default();
    ai.start_profile(1);
    ai.start_profile(2);
    let now = Instant::now();
    assert_eq!(ai.claim_reclaim(1, now, IDLE), None);
    let due = now + IDLE;
    let (revision, round) = ai.claim_reclaim(1, due, IDLE).unwrap();
    assert_eq!(round, 0);
    // No confirmation at all (unsupported target, timeout or process exit).
    let (delay, work) = plan(
        &ai,
        [session(1), session(2)].into_iter(),
        due + Duration::from_secs(2),
        IDLE,
    );
    assert_eq!(work.len(), 1);
    assert_eq!(work[0].profile_id, 2);
    assert_eq!(delay, Some(IDLE - Duration::from_secs(2)));
    assert_eq!(
        ai.claim_reclaim(1, due + IDLE - Duration::from_millis(1), IDLE),
        None
    );
    assert_eq!(ai.claim_reclaim(1, due + IDLE, IDLE), Some((revision, 1)));
    ai.clear_profile(1);
    assert!(ai.claim_reclaim(1, due + IDLE + IDLE, IDLE).is_none());
}

#[test]
fn overlapping_commands_and_relaunch_invalidate_outstanding_probes() {
    let ai = AiActivityTracker::default();
    ai.start_profile(1);
    ai.start_profile(2);
    let old = ai.idle_revision(1, Duration::ZERO);
    let batch = ai.engage_all(&[1, 2]);
    let wait = ai.engage(1);
    let later = Instant::now() + IDLE + IDLE;
    drop(batch);
    assert!(ai.claim_reclaim(2, later, IDLE).is_some());
    assert!(ai.claim_reclaim(1, later, IDLE).is_none());
    assert!(ai.while_unattended(1, |_| panic!()).is_none());
    drop(wait);
    assert_ne!(ai.idle_revision(1, Duration::ZERO), old);
    assert!(ai.claim_reclaim(1, Instant::now(), IDLE).is_none());
    let stale = ai.engage(1);
    ai.start_profile(1);
    let current = ai.engage(1);
    drop(stale);
    assert!(ai.claim_reclaim(1, later, IDLE).is_none());
    drop(current);
    ai.set_takeover(1, true, None, None);
    assert!(ai.claim_reclaim(1, later, IDLE).is_none());
    ai.set_takeover(1, false, None, None);
    ai.attention(1, Some("paused".into()));
    assert!(ai.claim_reclaim(1, later, IDLE).is_none());
}

#[test]
fn respects_balanced_mode_and_configured_bounds() {
    let mut prefs = Preferences::default();
    assert_eq!(cooldown(&prefs), Some(IDLE));
    prefs.auto_freeze_idle_mins = 0;
    assert_eq!(cooldown(&prefs), Some(Duration::from_secs(60)));
    prefs.auto_freeze_idle_mins = 255;
    assert_eq!(cooldown(&prefs), Some(Duration::from_secs(7200)));
    prefs.browser_performance_mode = "balanced".into();
    assert_eq!(cooldown(&prefs), None);
}

#[test]
fn tab_batch_is_bounded_and_rotates_past_internal_pages() {
    let mut tabs: Vec<_> = (0..11)
        .map(|i| CdpTarget {
            id: i.to_string(),
            url: format!("https://example.test/{i}"),
            title: String::new(),
            ws_url: String::new(),
        })
        .collect();
    tabs[2].url = "chrome://settings".into();
    let mut visited = std::collections::HashSet::new();
    for round in 0..3 {
        let pages = batch(&tabs, round);
        assert_eq!(pages.len(), 4);
        visited.extend(pages.into_iter().map(|p| p.id));
    }
    assert_eq!(visited.len(), 10);
    assert!(!visited.contains("2"));
    assert!(batch(&[], 0).is_empty());
}

#[tokio::test]
async fn completion_replans_staggered_windows_without_polling() {
    use futures_util::FutureExt;
    let mut collector = Reclaimer::default();
    assert!(collector.finished().now_or_never().is_none());
    let (done, wait) = tokio::sync::oneshot::channel();
    collector.worker = Some(tokio::spawn(async move {
        let _ = wait.await;
    }));
    collector.next = Some(Instant::now() + IDLE);
    assert!(collector.finished().now_or_never().is_none());
    assert!(collector.worker.is_some());
    done.send(()).unwrap();
    collector.finished().await;
    assert!(collector.worker.is_none() && collector.next.is_none());
}
