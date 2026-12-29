use super::{CdpTarget, FreezeState, History, Stamp};
use std::time::{Duration, Instant};

fn stamp(loader: &str, visibility_changes: u64) -> Stamp {
    Stamp {
        loader: loader.into(),
        visibility_changes,
        hidden_at: 0,
    }
}

#[test]
fn continuous_hidden_time_only_and_one_command_until_reactivation() {
    let t = Instant::now();
    let delay = Duration::from_secs(60);
    let mut h = History::default();
    let a = stamp("a", 1);
    let b = stamp("a", 3);
    let c = stamp("b", 3);
    assert!(!h.observe_hidden("tab", &a, t, delay));
    assert!(!h.observe_hidden("tab", &a, t + delay - Duration::from_millis(1), delay));
    // Activation and a same-URL reload both invalidate the observation.
    assert!(!h.observe_hidden("tab", &b, t + delay, delay));
    assert!(!h.observe_hidden("tab", &c, t + delay * 2, delay));
    assert!(h.observe_hidden("tab", &c, t + delay * 3, delay));
    assert!(!h.submit("tab", &b, || panic!("stale document")));
    assert!(!h.submit("tab", &c, || false));
    assert!(h.submit("tab", &c, || true));
    h.resolve("tab", &c, FreezeState::Frozen);
    h.reset();
    assert!(!h.observe_hidden("tab", &c, t + delay * 4, delay));
    assert!(!h.submit("tab", &c, || panic!("duplicate")));
    h.forget("tab");
    assert!(!h.observe_hidden("tab", &c, t + delay * 5, delay));
}

#[test]
fn visible_primary_wins_over_reversed_two_tab_order() {
    let now = Instant::now();
    let delay = Duration::from_secs(60);
    let mut history = History::default();
    let stamp = stamp("doc", 1);
    history.begin("idle", 1);
    assert!(!history.observe_hidden("idle", &stamp, now, delay));
    history.activated("current");
    assert!(!history.begin("idle", 1));
    assert!(!history.observe_hidden("idle", &stamp, now, delay));
    assert!(history.observe_hidden("idle", &stamp, now + delay, delay));
    assert!(!history.observe_hidden("current", &stamp, now + delay, delay));
    history.activated("idle");
    assert!(!history.submit("idle", &stamp, || panic!("activated before send")));
}

#[test]
fn protects_primary_and_only_retries_explicit_rejections() {
    let t = Instant::now();
    let delay = Duration::from_secs(60);
    let mut h = History::default();
    let a = stamp("a", 1);
    h.begin("primary", 0);
    assert!(!h.observe_hidden("primary", &a, t, delay));
    assert!(!h.observe_hidden("primary", &a, t + delay, delay));
    assert!(!h.observe_hidden("other", &a, t, delay));
    assert!(h.observe_hidden("other", &a, t + delay, delay));
    assert!(h.submit("other", &a, || true));
    h.resolve("other", &a, FreezeState::Watching);
    assert!(h.observe_hidden("other", &a, t + delay * 2, delay));
    assert!(h.submit("other", &a, || true));
    h.resolve("other", &a, FreezeState::Unconfirmed);
    assert!(!h.observe_hidden("other", &a, t + delay * 3, delay));
    assert!(!h.submit("other", &a, || panic!(
        "unknown outcome must not be repeated"
    )));
    h.forget("other");
    h.resolve("other", &a, FreezeState::Frozen);
    assert!(!h.may_be_frozen("other"));
}

#[test]
fn takeover_and_changes_cancel_pending_work_and_prune_closed_tabs() {
    let t = Instant::now();
    let delay = Duration::from_secs(60);
    let mut h = History::default();
    assert!(h.begin("main", 1));
    assert!(!h.begin("main", 1));
    let a = stamp("a", 1);
    assert!(!h.observe_hidden("tab", &a, t, delay));
    assert!(!h.begin("main", 2));
    assert!(!h.observe_hidden("tab", &a, t + delay, delay));
    let old = ["tab", "closed", "changed"].map(|id| CdpTarget {
        id: id.into(),
        title: "old".into(),
        url: "https://a.test/".into(),
        ws_url: String::new(),
    });
    for target in &old {
        h.observe_hidden(&target.id, &a, t, delay);
    }
    let current = [
        old[0].clone(),
        CdpTarget {
            title: "new".into(),
            ..old[2].clone()
        },
    ];
    h.on_change(&old.iter().map(|tab| (&tab.id, tab)).collect(), &current);
    assert_eq!(h.records.len(), 1);
    assert!(h.records.contains_key("tab"));
    h.forget("tab");
    assert!(!h.submit("tab", &a, || panic!("closed tab")));
}
