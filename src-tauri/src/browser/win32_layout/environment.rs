//! Per-child environment. Do not mutate the environment of the manager or other apps.
use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::process::Command;

const LAYER: &str = "__COMPAT_LAYER";

// Edge relaunches under a different PID when this transient Windows
// compatibility detector is inherited. Leave explicit compatibility modes
// and all other executables alone.
fn inherited_detector(exe: &Path, value: Option<&OsStr>) -> bool {
    exe.file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("msedge.exe"))
        && value.is_some_and(|v| v.eq_ignore_ascii_case("DetectorsAppHealth"))
}

pub(crate) fn browser_command(exe: &Path) -> Command {
    let mut command = Command::new(exe);
    if inherited_detector(exe, std::env::var_os(LAYER).as_deref()) {
        command.env_remove(LAYER);
    }
    command
}

pub(super) fn child_block(exe: &Path, overrides: &[(String, String)]) -> Option<Vec<u16>> {
    let omit = inherited_detector(exe, std::env::var_os(LAYER).as_deref());
    if !omit && overrides.is_empty() {
        return None;
    }
    let mut entries: Vec<(OsString, OsString)> = std::env::vars_os()
        .filter(|(k, _)| !omit || !k.eq_ignore_ascii_case(LAYER))
        .collect();
    for (key, value) in overrides {
        entries.retain(|(k, _)| !k.eq_ignore_ascii_case(key.as_str()));
        entries.push((key.into(), value.into()));
    }
    entries.sort_by_cached_key(|(key, _)| key.to_ascii_uppercase());
    let mut block = Vec::new();
    for (k, v) in entries {
        block.extend(k.encode_wide());
        block.push(b'=' as u16);
        block.extend(v.encode_wide());
        block.push(0);
    }
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    Some(block)
}

#[cfg(test)]
mod tests {
    use super::*;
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
}
