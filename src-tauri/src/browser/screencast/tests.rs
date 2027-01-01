use super::capture::{requested_target, take_data};
use super::*;
use crate::browser::cdp::CdpTarget;
use serde_json::json;

#[test]
fn explicit_target_cannot_fall_back_to_an_unrelated_tab() {
    let page = CdpTarget {
        id: "live".into(),
        title: String::new(),
        url: "https://example.test/".into(),
        ws_url: String::new(),
    };
    assert!(requested_target(vec![page.clone()], Some("closed")).is_err());
    assert!(requested_target(vec![page], Some("live")).is_ok());
}

#[test]
fn oversized_input_never_enters_the_worker_queue() {
    let manager = ScreencastManager::new();
    let (_worker, rx) = manager.reserve(1);
    assert!(
        manager
            .send_input(
                1,
                ScreencastInput::InsertText {
                    text: "x".repeat(4097)
                }
            )
            .is_err()
    );
    assert!(rx.try_recv().is_err());
}

#[test]
fn fnv_frame_heartbeat_and_activity() {
    assert_eq!(frame_hash("hello"), 0xa430d84680aabd0b);
    let mut c = FrameCadence::new();
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    assert!(c.should_emit("a", start));
    assert!(!c.should_emit("a", at(1999)));
    assert!(c.should_emit("a", at(2000)));
    assert_eq!(c.interval(at(2999)), Duration::from_millis(160));
    assert_eq!(c.interval(at(3000)), Duration::from_millis(900));
    assert!(c.should_emit("b", at(3001)));
    assert_eq!(c.interval(at(3001)), Duration::from_millis(160));
    c.last_activity_at = at(7000);
    assert_eq!(c.interval(at(7000)), Duration::from_millis(160));
}

#[test]
fn saturated_input_does_not_block_stop() {
    let manager = ScreencastManager::new();
    let (worker, _rx) = manager.reserve(1);
    for _ in 0..256 {
        assert!(manager.send_input(1, ScreencastInput::Stop).is_ok())
    }
    assert!(manager.send_input(1, ScreencastInput::Stop).is_err());
    assert!(manager.stop(1));
    assert!(worker.stopped());
}

#[test]
fn restart_retires_only_the_old_worker() {
    let manager = ScreencastManager::new();
    let (old, rx) = manager.reserve(1);
    let (new, next) = manager.reserve(1);
    assert!(old.stopped());
    assert!(matches!(rx.try_recv(), Ok(ScreencastInput::Stop)));
    drop(old);
    assert!(!new.stopped());
    assert!(manager.stop(1));
    assert!(new.stopped());
    assert!(matches!(next.try_recv(), Ok(ScreencastInput::Stop)));
    assert!(!manager.stop(1));
}

#[test]
fn screencast_input_deserializes_safely() {
    let m: ScreencastInput = serde_json::from_value(json!({
        "type": "mouse",
        "eventType": "mousePressed",
        "x": 120.5,
        "y": 240.0,
        "button": "left",
        "clickCount": 1
    }))
    .unwrap();
    assert!(matches!(m, ScreencastInput::Mouse { .. }));

    let k: ScreencastInput = serde_json::from_value(json!({
        "type": "key",
        "eventType": "keyDown",
        "key": "Enter"
    }))
    .unwrap();
    assert!(matches!(k, ScreencastInput::Key { .. }));

    let n: ScreencastInput = serde_json::from_value(json!({
        "type": "navigate",
        "url": "https://example.com"
    }))
    .unwrap();
    assert!(matches!(n, ScreencastInput::Navigate { .. }));
}

#[test]
fn capture_moves_the_payload_and_rejects_empty_frames() {
    let mut message = json!({"data": "pixels"});
    let original = message["data"].as_str().unwrap().as_ptr();
    let data = take_data(&mut message).unwrap();
    assert_eq!(data.as_ptr(), original);
    assert!(take_data(&mut message).is_none());
    assert!(take_data(&mut json!({"data": ""})).is_none());
    assert!(take_data(&mut json!({})).is_none());
}

fn frame(data: &str) -> ScreencastFrameEvent {
    ScreencastFrameEvent {
        profile_id: 1,
        target_id: "live".into(),
        format: "jpeg".into(),
        data_base64: data.into(),
        device_width: 1280,
        device_height: 800,
        timestamp: 0.,
        url: String::new(),
        title: String::new(),
    }
}

#[test]
fn stalled_viewer_retains_only_the_latest_frame() {
    let hub = ScreencastHub::default();
    hub.busy.store(true, Ordering::Release);
    for data in ["first", "middle", "last"] {
        hub.replace(frame(data));
        assert!(hub.take_ready().is_none());
    }
    hub.busy.store(false, Ordering::Release);
    assert_eq!(hub.take_ready().unwrap().data_base64, "last");
    assert!(hub.take_ready().is_none());
}

#[test]
fn stop_and_replace_clear_pending_pixels_even_with_a_live_worker() {
    let manager = ScreencastManager::new();
    let (old, _rx) = manager.reserve(1);
    old.hub.replace(frame("old"));
    let (next, _rx) = manager.reserve(1);
    old.hub.replace(frame("late"));
    assert!(old.hub.pending.lock().or_recover().is_none());
    next.hub.replace(frame("new"));
    manager.stop_all();
    assert!(next.stopped());
    assert!(next.hub.pending.lock().or_recover().is_none());
    assert!(manager.sessions.lock().or_recover().is_empty());
}

#[test]
fn viewer_exempts_from_reservation_through_replacement_and_drop() {
    let ai = AiActivityTracker::default();
    ai.start_profile(7);
    let manager = ScreencastManager::with_activity(ai.clone());
    let interval = Duration::from_secs(60);
    let later = Instant::now() + interval + interval;
    let (old, _rx) = manager.reserve(7);
    assert!(ai.claim_reclaim(7, later, interval).is_none());
    let (current, _rx2) = manager.reserve(7);
    drop(old);
    assert!(ai.while_unattended(7, |_| panic!()).is_none());
    drop(current);
    assert!(ai.while_unattended(7, |_| ()).is_some());
    assert!(ai.claim_reclaim(7, Instant::now(), interval).is_none());
    assert!(ai.claim_reclaim(7, later, interval).is_some());
}
