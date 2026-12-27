use super::types::INVALID;
use super::types::Result;
use crate::core::RecoverLock;
use crate::core::context::AppState;
use zeroize::Zeroizing;

/// Generate only on explicit local requests. Never return a gateway credential through IPC.
pub fn copy_guide(state: &AppState, kind: &str) -> Result<()> {
    if !state
        .sync
        .ai
        .listener
        .lock()
        .or_recover()
        .as_ref()
        .is_some_and(|l| !l.is_finished())
    {
        return Err("请先启用网关");
    }
    let p = state.sync.ai.pool.lock().or_recover();
    let snippet = Zeroizing::new(guide(kind, p.port, &p.token)?);
    crate::browser::win32_layout::set_sensitive_clipboard(&snippet).map_err(|_| "无法复制配置")
}
pub(super) fn guide(kind: &str, port: u16, token: &str) -> Result<String> {
    if token.is_empty() {
        return Err("请先启用网关");
    }
    let root = format!("http://127.0.0.1:{port}");
    let escaped = Zeroizing::new(token.replace('\'', "''"));
    let token = escaped.as_str();
    Ok(match kind {
        "openai" => {
            format!("$env:OPENAI_BASE_URL = '{root}/v1'\r\n$env:OPENAI_API_KEY = '{token}'")
        }
        "anthropic" => {
            format!("$env:ANTHROPIC_BASE_URL = '{root}'\r\n$env:ANTHROPIC_AUTH_TOKEN = '{token}'")
        }
        "codex" => format!(
            "model_provider = \"luma_local\"\n\n[model_providers.luma_local]\nname = \"LumaBrowse\"\nbase_url = \"{root}/v1\"\nenv_key = \"OPENAI_API_KEY\"\nwire_api = \"responses\""
        ),
        "curl" => format!(
            "curl.exe --fail --silent --show-error '{root}/v1/models' -H 'Authorization: Bearer {token}'"
        ),
        _ => return Err(INVALID),
    })
}
