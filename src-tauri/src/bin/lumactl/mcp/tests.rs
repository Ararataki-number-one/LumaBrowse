//! Offline tool discovery and snapshot access.

use super::handle_rpc;
use serde_json::json;
use std::fs;

#[test]
fn excessive_mcp_frame_is_drained_without_losing_the_next_request() -> std::io::Result<()> {
    const PING: &[u8] = b"{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"ping\"}";
    let mut input = vec![b' '; super::MAX_FRAME + 4];
    input.extend(PING);
    input.extend(b"\r\n\xff\n");
    input.extend(PING);
    let mut output = vec![];
    super::serve_frames(std::path::Path::new("."), input.as_slice(), &mut output)?;
    let rows: Vec<serde_json::Value> = output
        .split(|&b| b == b'\n')
        .filter(|s| !s.is_empty())
        .map(|s| serde_json::from_slice(s).unwrap())
        .collect();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["error"]["code"], -32600);
    assert_eq!(rows[1]["error"]["code"], -32700);
    assert_eq!(rows[2]["id"], 7);
    Ok(())
}

#[test]
fn mcp_initialize_and_offline_tools() {
    let dir = std::env::temp_dir().join(format!("luma-v2-ctl-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("public_snapshot.json"),
        json!({
            "version": "2.0.0",
            "apiEnabled": true,
            "windows": [{"id": 1, "name": "主店", "runtime": "chromium"}],
            "projects": [{"name": "", "label": "默认项目", "count": 1}],
            "projectLayouts": {}
        })
        .to_string(),
    )
    .unwrap();
    let init = handle_rpc(&dir, json!({"jsonrpc":"2.0","id":1,"method":"initialize"})).unwrap();
    assert_eq!(init["result"]["serverInfo"]["name"], "lumabrowse");
    let list = handle_rpc(&dir, json!({"jsonrpc":"2.0","id":2,"method":"tools/list"})).unwrap();
    assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 4);
    let got = handle_rpc(
        &dir,
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"get_profile","arguments":{"id":1}}}),
    )
    .unwrap();
    assert_eq!(got["result"]["isError"], false);
    assert!(
        got["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("主店")
    );
    let _ = fs::remove_dir_all(&dir);
}
