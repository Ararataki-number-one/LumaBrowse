use super::{config::MEMORY, generate::decode_presets, *};
use crate::core::vault::Result;

#[test]
fn all_presets_and_batches_validate_and_reserve_desktop_space() -> Result<()> {
    let presets = PRESETS.as_ref().ok_or("missing presets")?;
    for (os, reserve) in [
        ("windows", 40),
        ("macos", 25),
        ("linux", 28),
        ("android", 0),
        ("ios", 0),
    ] {
        let mut fp = FingerprintConfig::generate(Some(os), None, "all", Some("159"));
        for gpu in &presets.gpus[os] {
            fp.webgl_vendor.clone_from(&gpu.vendor);
            fp.webgl_renderer.clone_from(&gpu.renderer);
            assert_eq!(
                validate_fingerprint_coherence(&fp),
                [],
                "{os}: {}",
                gpu.renderer
            );
        }
        for i in 0..32 {
            let mut batch = fp.randomize_for_batch(i);
            batch.normalize()?;
            assert_eq!(
                validate_fingerprint_coherence(&batch),
                [],
                "{os}: {batch:?}"
            );
            assert_eq!(batch.screen_height - batch.avail_height(), reserve);
            assert_eq!(batch.user_agent.contains("Mobile"), batch.mobile());
        }
        fp.screen_height = 12;
        assert!((1..=12).contains(&fp.avail_height()));
    }
    Ok(())
}

#[test]
fn cross_dimension_conflicts_are_repairable_without_changing_valid_options() -> Result<()> {
    use CoherenceIssue::*;
    let mut fp = FingerprintConfig {
        os: "macos".into(),
        cpu_cores: 0,
        device_memory: 3.,
        screen_width: 412,
        fonts: vec!["Microsoft YaHei".into()],
        ..Default::default()
    };
    let issues = validate_fingerprint_coherence(&fp);
    assert_eq!(
        issues,
        [Platform, UserAgent, Gpu, Fonts, Cores, Memory, Screen]
    );
    for issue in issues {
        fp.repair(issue);
    }
    assert!(validate_fingerprint_coherence(&fp).is_empty());
    for memory in MEMORY {
        fp.device_memory = memory;
        fp.normalize()?;
        assert!(validate_fingerprint_coherence(&fp).is_empty());
    }
    fp.device_memory = 16.;
    fp.webgl_vendor = "Google Inc. (NVIDIA)".into();
    assert_eq!(validate_fingerprint_coherence(&fp), [Gpu, Memory]);
    fp.webgl_metadata = "real".into();
    fp.fonts_mode = "real".into();
    fp.fonts.clear();
    assert_eq!(validate_fingerprint_coherence(&fp), [Memory]);
    Ok(())
}

#[test]
fn generates_os_coherent_and_kernel_aligned_fingerprint() {
    let mut fp = FingerprintConfig::generate(Some("macos"), None, "all", Some("150.0.7871.186"));
    fp.normalize().unwrap();
    assert_eq!(fp.os, "macos");
    assert_eq!(fp.platform, "MacIntel");
    assert_eq!(fp.browser_version, "150");
    assert!(fp.user_agent.contains("Chrome/150.0.0.0"));
    assert!(valid_timezone(&fp.timezone));
    assert!(valid_language(&fp.languages[0]));

    fp.align_to_kernel_major("159.0.8154.108");
    assert_eq!(fp.browser_version, "159");
    assert!(fp.user_agent.contains("Chrome/159.0.0.0"));
}

#[test]
fn missing_fields_fail_closed() {
    assert!(valid_presets());
    assert!(decode_presets("{}").is_none());
}

#[test]
fn chromium_158_alignment_preserves_custom_agents_until_explicit_repair() -> Result<()> {
    let presets = PRESETS.as_ref().ok_or("missing presets")?;
    assert!(presets.browser_versions.iter().any(|v| v == "158"));
    assert!(
        ui_presets()["browserVersions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "158")
    );
    let mut fp = FingerprintConfig {
        user_agent_mode: "custom".into(),
        ..Default::default()
    };
    let original = fp.user_agent.clone();
    fp.align_to_kernel_major("158.0.0.0");
    assert_eq!(fp.user_agent, original);
    assert_eq!(
        validate_fingerprint_coherence(&fp),
        [CoherenceIssue::UserAgent]
    );
    fp.repair(CoherenceIssue::UserAgent);
    assert!(fp.user_agent.contains("Chrome/158."));
    assert!(validate_fingerprint_coherence(&fp).is_empty());
    Ok(())
}

#[test]
fn snapshot_device_memory_keeps_integer_and_fractional_spelling() -> Result<()> {
    for (memory, expected) in [(8., "8"), (0.5, "0.5"), (0.25, "0.25")] {
        let fp = FingerprintConfig {
            device_memory: memory,
            ..Default::default()
        };
        let json = serde_json::to_string(&fp)?;
        assert_eq!(serde_json::to_value(&fp)?.as_object().unwrap().len(), 46);
        assert!(json.contains(&format!(r#""deviceMemory":{expected},"canvas":"#)));
        assert_eq!(serde_json::from_str::<FingerprintConfig>(&json)?, fp);
    }
    Ok(())
}
