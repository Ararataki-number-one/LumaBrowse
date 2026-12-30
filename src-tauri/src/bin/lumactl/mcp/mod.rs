//! JSON-RPC framing and MCP lifecycle over stdin/stdout.
mod dispatch;
mod schema;
#[cfg(test)]
mod tests;

use dispatch::call_tool;
use schema::list_tools;
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, Read, Write},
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
    serve_frames(dir, io::stdin().lock(), io::stdout().lock())
}

const MAX_FRAME: usize = 1024 * 1024;
fn serve_frames(dir: &Path, mut input: impl BufRead, mut out: impl Write) -> io::Result<()> {
    loop {
        let mut line = zeroize::Zeroizing::new(Vec::new());
        if input
            .by_ref()
            .take(MAX_FRAME as u64 + 2)
            .read_until(b'\n', &mut line)?
            == 0
        {
            return Ok(());
        }
        let terminated = line.last() == Some(&b'\n');
        if terminated {
            line.pop();
            if line.last() == Some(&b'\r') {
                line.pop();
            }
        }
        if line.len() > MAX_FRAME {
            // Drain only this frame. Its suffix must not become a second RPC.
            if !terminated {
                input.skip_until(b'\n')?;
            }
            writeln!(
                out,
                "{}",
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32600,"message":"Request too large"}})
            )?;
            out.flush()?;
            continue;
        }
        if line.trim_ascii().is_empty() {
            continue;
        }
        let reply = match serde_json::from_slice::<Value>(&line) {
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
}
