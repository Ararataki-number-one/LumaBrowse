use super::*;
use std::fs;

#[test]
fn default_registry_enables_and_pins_video_and_cloud_plugins() {
    let wb = WorkbenchState::default();
    let views = wb.plugin_views();
    assert_eq!(views.len(), 2);
    let video = views
        .iter()
        .find(|p| p.plugin.id == PLUGIN_MEDIA_DOWNLOADER)
        .expect("missing video plugin");
    let cloud = views
        .iter()
        .find(|p| p.plugin.id == PLUGIN_CLOUD_DRIVE_HUB)
        .expect("missing cloud plugin");
    assert_eq!(video.plugin.name, "视频下载");
    assert!(video.enabled && video.pinned && video.builtin);
    assert_eq!(cloud.plugin.name, "网盘下载");
    assert!(cloud.enabled && cloud.pinned && cloud.builtin);
}

#[test]
fn custom_tool_card_crud_and_atomic_persistence_roundtrip() {
    let tmp = std::env::temp_dir().join(format!("luma-wb-crud-{}", now()));
    fs::create_dir_all(&tmp).unwrap();
    let mut wb = WorkbenchState::default();

    // Create
    let card = build_custom_web_plugin(CustomWebPluginInput {
        id: Some("tool.demo-notes".into()),
        name: "AI 提示词库".into(),
        description: "常用提示词速查".into(),
        category: Some("tool".into()),
        icon: Some("sparkles".into()),
        entry_url: "https://example.com/prompts".into(),
        default_profile_id: Some(2),
        pin_to_sidebar: Some(true),
    })
    .unwrap();
    wb.upsert_custom_plugin(card.clone()).unwrap();
    wb.set_pinned(&card.id, true).unwrap();
    save_workbench_state(&tmp, &wb).unwrap();

    // Reload from atomic disk file
    let mut reloaded = load_workbench_state(&tmp);
    assert_eq!(reloaded.plugin_views().len(), 3);
    let found = reloaded
        .plugin_views()
        .into_iter()
        .find(|v| v.plugin.id == "tool.demo-notes")
        .unwrap();
    assert_eq!(found.plugin.name, "AI 提示词库");
    assert!(found.pinned && found.enabled && !found.builtin);

    // Update + Disable + Unpin
    let updated = build_custom_web_plugin(CustomWebPluginInput {
        id: Some("tool.demo-notes".into()),
        name: "AI 知识库 Pro".into(),
        description: "更新后的说明".into(),
        category: Some("tool".into()),
        icon: Some("globe".into()),
        entry_url: "https://example.com/kb".into(),
        default_profile_id: Some(0),
        pin_to_sidebar: Some(false),
    })
    .unwrap();
    reloaded.upsert_custom_plugin(updated).unwrap();
    reloaded.set_pinned("tool.demo-notes", false).unwrap();
    reloaded.set_enabled("tool.demo-notes", false).unwrap();
    let after_edit = reloaded
        .plugin_views()
        .into_iter()
        .find(|v| v.plugin.id == "tool.demo-notes")
        .unwrap();
    assert_eq!(after_edit.plugin.name, "AI 知识库 Pro");
    assert!(!after_edit.pinned && !after_edit.enabled);

    // Builtin cannot be removed; custom can be removed
    assert!(
        reloaded
            .remove_custom_plugin(PLUGIN_MEDIA_DOWNLOADER)
            .is_err()
    );
    reloaded.remove_custom_plugin("tool.demo-notes").unwrap();
    assert_eq!(reloaded.plugin_views().len(), 2);

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn validates_and_imports_luma_plugin_json_and_blocks_traversal_and_spoofing() {
    let tmp = std::env::temp_dir().join(format!("luma-plugin-test-{}", now()));
    fs::create_dir_all(&tmp).unwrap();

    // 1. Valid manifest (both folder import and direct json path import)
    let valid_json = r#"{
        "id": "my.research-panel",
        "name": "DeepSeek 科研助手",
        "version": "1.2.0",
        "description": "在独立隔离窗中一键直达效率工作台",
        "category": "tool",
        "kind": "web_tool",
        "icon": "sparkles",
        "author": "LumaLab",
        "permissions": ["隔离窗直开", "本地配置"],
        "entryUrl": "https://example.com/workbench"
    }"#;
    let manifest_file = tmp.join("luma-plugin.json");
    fs::write(&manifest_file, valid_json).unwrap();
    let loaded = load_local_plugin_manifest(&tmp).unwrap();
    assert_eq!(loaded.id, "my.research-panel");
    assert_eq!(loaded.version, "1.2.0");
    assert_eq!(loaded.category, "tool");
    assert_eq!(loaded.entry_url, "https://example.com/workbench");
    let loaded_from_file = load_local_plugin_manifest(&manifest_file).unwrap();
    assert_eq!(loaded_from_file.id, "my.research-panel");

    // 2. Builtin prefix spoofing rejected
    let spoof_json = r#"{
        "id": "builtin.evil",
        "name": "Spoof",
        "entryUrl": "https://example.com/"
    }"#;
    fs::write(&manifest_file, spoof_json).unwrap();
    assert!(load_local_plugin_manifest(&tmp).is_err());

    // 3. Unsafe URL scheme rejected
    let xss_json = r#"{
        "id": "my.bad-url",
        "name": "BadUrl",
        "entryUrl": "javascript:alert(1)"
    }"#;
    fs::write(&manifest_file, xss_json).unwrap();
    assert!(load_local_plugin_manifest(&tmp).is_err());

    // 4. Path traversal inside manifest entryPath rejected
    let traversal_json = r#"{
        "id": "my.traversal",
        "name": "Traversal",
        "entryPath": "../../Windows/System32/cmd.exe",
        "entryUrl": "https://example.com/"
    }"#;
    fs::write(&manifest_file, traversal_json).unwrap();
    assert!(load_local_plugin_manifest(&tmp).is_err());

    // 5. Path traversal in input folder path rejected
    let traversal_dir = tmp.join("sub").join("..");
    assert!(load_local_plugin_manifest(&traversal_dir).is_err());

    let _ = fs::remove_dir_all(&tmp);
}
