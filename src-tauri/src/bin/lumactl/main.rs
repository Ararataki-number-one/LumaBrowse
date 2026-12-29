#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
//! Standalone CLI and stdio MCP server for LumaBrowse v2.
//! Reads sanitized `public_snapshot.json` (zero secrets) and forwards authenticated actions to 127.0.0.1 Control API.

mod cli;
mod client;
mod mcp;
mod snapshot;

fn main() {
    cli::run();
}
