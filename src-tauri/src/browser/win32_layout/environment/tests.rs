use super::{LAYER, child_block, inherited_detector};
use std::{ffi::OsStr, path::Path};

#[test]
fn only_edge_drops_the_single_inherited_detector() {
    let edge = Path::new("MsEdge.exe");
    let marker = Some(OsStr::new("DetectorsAppHealth"));
    assert!(inherited_detector(edge, marker));
    assert!(!inherited_detector(Path::new("chrome.exe"), marker));
    assert!(!inherited_detector(
        edge,
        Some(OsStr::new("WIN8RTM DetectorsAppHealth"))
    ));
    assert!(!inherited_detector(edge, None));
    let before = std::env::var_os(LAYER);
    let block = child_block(edge, &[("LUMA_TEST_KEY".into(), "测试".into())]).unwrap();
    assert!(block.ends_with(&[0, 0]));
    assert!(String::from_utf16_lossy(&block).contains("LUMA_TEST_KEY=测试\0"));
    assert_eq!(before, std::env::var_os(LAYER));
}
