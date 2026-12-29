use super::{
    CdpTarget, FreezeState, Observation, lifecycle_reply, observation, ordinary, verify_address,
};
use serde_json::{Value, json};

#[test]
fn lifecycle_rejection_is_distinct_from_a_missing_confirmation() {
    assert_eq!(
        lifecycle_reply(Some(&json!({"result":{}}))),
        FreezeState::Frozen
    );
    assert_eq!(
        lifecycle_reply(Some(&json!({"error":{"code":-32000}}))),
        FreezeState::Watching
    );
    assert_eq!(lifecycle_reply(None), FreezeState::Unconfirmed);
    assert_eq!(
        lifecycle_reply(Some(&json!({"error":{}}))),
        FreezeState::Unconfirmed
    );
}

#[test]
fn inspect_only_web_pages_on_the_expected_endpoint() {
    let mut target = CdpTarget {
        id: "a".into(),
        title: String::new(),
        url: "https://a.test/".into(),
        ws_url: "ws://127.0.0.1:4321/devtools/page/a".into(),
    };
    assert!(ordinary(&target));
    assert!(verify_address(4321, &target).is_ok());
    assert!(verify_address(4322, &target).is_err());
    target.id = "b".into();
    assert!(verify_address(4321, &target).is_err());
    for url in [
        "about:blank",
        "chrome://settings",
        "devtools://x",
        "chrome-extension://id/",
        "file:///file",
        "http://127.0.0.1:1234/dashboard.html",
    ] {
        target.url = url.into();
        assert!(!ordinary(&target));
    }
}

#[test]
fn missing_or_ambiguous_probes_are_never_eligible() {
    let probe = |value| observation(&json!({"result":{"value":value}}), "doc");
    for value in [
        Value::Null,
        json!("hidden"),
        json!([0, 0]),
        json!([3, -1]),
        json!([3]),
    ] {
        assert_eq!(probe(value), Observation::Busy);
    }
    assert_eq!(probe(json!("visible")), Observation::Visible);
    assert!(matches!(probe(json!([2, 45])), Observation::Hidden(_)));
    assert_eq!(
        observation(
            &json!({"exceptionDetails":{},"result":{"value":[2,45]}}),
            "doc"
        ),
        Observation::Busy
    );
}
