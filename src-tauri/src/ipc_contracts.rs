//! Exercise the actual serde implementations against the same checked-in
//! public field lists used by the TypeScript/Rust contract gate.
use crate::browser::{
    ai_activity::AiActivityTracker,
    cache_cleaner::{CacheCleanReport, CacheScanReport},
    cdp::FreezeTabsReport,
    env_audit::{GeoAlignReport, audit_profile_config},
    memory::{MemoryTelemetrySnapshot, ProfileMemoryStats},
};
use crate::core::{
    Result,
    model::{Preferences, Profile, ProfileConfig, ProfileView},
};
use crate::sync::ai_quota::RadarView;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const KEYS: &str = include_str!("../../tests/fixtures/ipc-public-keys.json");

fn check<T: Serialize + DeserializeOwned>(
    keys: &mut BTreeMap<String, Vec<String>>,
    name: &str,
    dto: T,
) -> Result<()> {
    let value = serde_json::to_value(dto)?;
    let mut actual: Vec<_> = value
        .as_object()
        .ok_or("expected DTO object")?
        .keys()
        .cloned()
        .collect();
    actual.sort();
    let expected = keys.remove(name).ok_or("missing schema")?;
    assert_eq!(actual, expected, "{name} public field list changed");
    assert!(actual.iter().all(|key| !key.contains('_')));
    let restored: T = serde_json::from_value(value.clone())?;
    assert_eq!(
        serde_json::to_value(restored)?,
        value,
        "{name} JSON round trip"
    );
    Ok(())
}

fn geo_report() -> GeoAlignReport {
    GeoAlignReport {
        profile_id: 1,
        source: "cached_route".into(),
        exit_ip: "203.0.113.8".into(),
        country_code: "JP".into(),
        timezone: "Asia/Tokyo".into(),
        languages: vec!["ja-JP".into()],
        latitude: None,
        longitude: None,
        webrtc_mode: "proxy_only".into(),
        snapshot_id: None,
        changed_fields: vec![],
    }
}

#[test]
fn ten_public_dtos_match_the_checked_in_keys_and_roundtrip() -> Result<()> {
    let mut keys: BTreeMap<String, Vec<String>> = serde_json::from_str(KEYS)?;
    assert_eq!(keys.len(), 10);
    let tracker = AiActivityTracker::default();
    tracker.start_profile(1);
    let ai = tracker.summary(1, 1).ok_or("missing activity")?;
    let audit = audit_profile_config(&ProfileConfig::default(), None, &[], None);
    check(&mut keys, "ProfileView", Profile::default().view())?;
    check(
        &mut keys,
        "MemoryTelemetrySnapshot",
        MemoryTelemetrySnapshot::default(),
    )?;
    check(&mut keys, "AiProfileSummary", ai)?;
    check(&mut keys, "EnvironmentAuditReport", audit)?;
    check(&mut keys, "FreezeTabsReport", FreezeTabsReport::default())?;
    check(&mut keys, "CacheScanReport", CacheScanReport::default())?;
    check(&mut keys, "CacheCleanReport", CacheCleanReport::default())?;
    check(&mut keys, "GeoAlignReport", geo_report())?;
    check(&mut keys, "RadarView", RadarView::default())?;

    // The persisted Preferences schema has a private token. Pin its actual
    // public projection so accidentally exposing it cannot pass a key check.
    let mut prefs = Preferences {
        api_token: "discard-me".into(),
        ..Default::default()
    };
    prefs.quick.proxy = "http://demo:private-value@127.0.0.1:9000".into();
    let public = prefs.masked();
    let text = public.to_string();
    assert!(!text.contains("discard-me") && !text.contains("private-value"));
    assert!(public.get("apiToken").is_none());
    check(&mut keys, "Preferences", public.clone())?;
    let restored: Preferences = serde_json::from_value(public.clone())?;
    assert!(restored.api_token.is_empty());
    assert_eq!(restored.masked(), public);
    assert!(keys.is_empty());
    Ok(())
}

fn omit(input: impl Serialize, fields: &[&str]) -> Result<Value> {
    let mut value = serde_json::to_value(input)?;
    let object = value.as_object_mut().ok_or("expected object")?;
    for key in fields {
        assert!(object.remove(*key).is_some(), "fixture missing {key}");
    }
    Ok(value)
}

#[test]
fn missing_optional_fields_keep_legacy_defaults() -> Result<()> {
    let prefs: Preferences = serde_json::from_value(json!({"perPage": 50}))?;
    assert_eq!(prefs.per_page, 50);
    assert!(!prefs.auto_freeze_idle_tabs && !prefs.auto_hibernate_enabled);
    assert_eq!(prefs.auto_freeze_idle_mins, 10);
    assert_eq!(prefs.browser_performance_mode, "eco");
    let profile: ProfileView =
        serde_json::from_value(omit(Profile::default().view(), &["lastSyncedFromPhoneAt"])?)?;
    assert!(profile.last_synced_from_phone_at.is_none());
    let mut memory = omit(
        MemoryTelemetrySnapshot::default(),
        &[
            "managerPrivateWorkingSetBytes",
            "totalBrowsersPrivateWorkingSetBytes",
        ],
    )?;
    memory["profiles"] = json!([omit(
        ProfileMemoryStats::default(),
        &["privateWorkingSetBytes"]
    )?]);
    let old: MemoryTelemetrySnapshot = serde_json::from_value(memory)?;
    assert_eq!(old.manager_private_working_set_bytes, 0);
    assert_eq!(old.total_browsers_private_working_set_bytes, 0);
    assert_eq!(old.profiles[0].private_working_set_bytes, 0);
    let geo: GeoAlignReport = serde_json::from_value(omit(
        geo_report(),
        &["latitude", "longitude", "snapshotId"],
    )?)?;
    assert_eq!(
        (geo.latitude, geo.longitude, geo.snapshot_id),
        (None, None, None)
    );
    let freeze: FreezeTabsReport =
        serde_json::from_value(omit(FreezeTabsReport::default(), &["keptTargetId"])?)?;
    assert!(freeze.kept_target_id.is_none());
    let radar: RadarView = serde_json::from_value(omit(RadarView::default(), &["updatedAtMs"])?)?;
    assert_eq!(radar.updated_at_ms, 0);
    let required = omit(FreezeTabsReport::default(), &["profileId"])?;
    assert!(serde_json::from_value::<FreezeTabsReport>(required).is_err());
    Ok(())
}

#[test]
fn dashboard_projection_has_only_whitelisted_fields() -> Result<()> {
    let temp = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let state = crate::core::state::AppState::init(temp.clone(), temp.clone())?;
    let fields: BTreeMap<String, BTreeSet<String>> = serde_json::from_str(KEYS)?;
    for local in [true, false] {
        let view = state.sync.ai.view(&state, local);
        let actual = view
            .as_object()
            .ok_or("expected radar view")?
            .keys()
            .cloned()
            .collect::<BTreeSet<_>>();
        assert_eq!(actual, fields["RadarView"]);
        let typed: RadarView = serde_json::from_value(view)?;
        assert_eq!(typed.gateway_port, 17892);
        assert!(typed.accounts.is_empty());
    }
    drop(state);
    std::fs::remove_dir_all(temp)?;
    Ok(())
}
