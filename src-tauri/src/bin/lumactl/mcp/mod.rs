//! JSON-RPC framing and MCP lifecycle over stdin/stdout.
mod dispatch;
mod schema;
#[cfg(test)]
mod tests;

use dispatch::call_tool;
use schema::list_tools;
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, Write},
    path::Path,
};

fn handle_rpc(dir: &Path, req: Value) -> Option<Value> {
    let id = req.get("id")?.clone();
    let err = |code: i32, msg: &str| {
        Some(json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":msg}}))
    };
    if req["jsonrpc"] != "2.0" {
        return err(-32600, "Invalid request");
    }
    let result = match req["method"].as_str().unwrap_or("") {
        "initialize" => json!({
            "protocolVersion": "2025-06-18",
            "capabilities": { "tools": { "listChanged": false } },
            "serverInfo": { "name": "lumabrowse", "version": env!("CARGO_PKG_VERSION") }
        }),
        "ping" => json!({}),
        "tools/list" => json!({"tools": list_tools(dir)}),
        "tools/call" => match call_tool(dir, &req["params"]) {
            Ok(v) => v,
            Err(m) => return err(-32602, m),
        },
        _ => return err(-32601, "Method not found"),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

pub(super) fn serve_mcp(dir: &Path) -> io::Result<()> {
    let stdin = io::stdin();
    let mut out = io::stdout().lock();
    for line in stdin.lock().lines() {
        let s = line?;
        if s.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&s) {
            Ok(v) => handle_rpc(dir, v),
            Err(_) => Some(
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}),
            ),
        };
        if let Some(msg) = reply {
            writeln!(out, "{msg}")?;
            out.flush()?;
        }
    }
    Ok(())
}
