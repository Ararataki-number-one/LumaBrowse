use super::account::account_for;
use super::sensitive::SensitiveJson;
use super::types::IO;
use super::types::Pool;
use super::types::Result;
use crate::core::RecoverLock;
use crate::core::context::AppState;
use serde::Serialize;
use serde_json::Value;
use serde_json::json;
use zeroize::Zeroizing;

/// No local gateway credential, active pointer, statistics or recent activity belongs in a backup.
pub(in crate::sync) fn seal_pool(state: &AppState, pass: &str) -> Result<(Value, usize)> {
    use age::secrecy::SecretString;
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let entries:Vec<_>=state.sync.ai.pool.lock().or_recover().accounts.iter().map(|a|json!({
 "mode":a.mode,"provider":a.provider,"name":a.name,"priority":a.priority,"group":a.group,
 "modelFilter":a.model_filter,"syncUuid":a.uuid,"windowSec":a.window,"lowThresholdPercent":a.threshold,
 "baseUrl":if a.web(){""}else{&a.base},"url":if a.web(){&a.base}else{""},"apiKey":a.key
 })).collect();
    let count = entries.len();
    let entries = SensitiveJson(Value::Array(entries));
    let mut encrypted = Vec::new();
    let mut writer = age::Encryptor::with_user_passphrase(SecretString::from(pass.to_owned()))
        .wrap_output(&mut encrypted)
        .map_err(|_| IO)?;
    #[derive(Serialize)]
    struct Backup {
        schema: &'static str,
        entries: SensitiveJson,
    }
    serde_json::to_writer(
        &mut writer,
        &Backup {
            schema: "lumapocket.ai-pool.v1",
            entries,
        },
    )
    .map_err(|_| IO)?;
    writer.finish().map_err(|_| IO)?;
    Ok((
        json!({"format":"age-v1","ciphertext":STANDARD.encode(encrypted)}),
        count,
    ))
}
pub(in crate::sync) fn open_pool(sealed: &Value, pass: &str) -> Result<Vec<SensitiveJson>> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use std::io::Read;
    const BAD: &str = "AI 账号池密封数据无效";
    if sealed.as_object().is_none_or(|m| m.len() != 2) || sealed["format"] != "age-v1" {
        return Err(BAD);
    }
    let raw = sealed["ciphertext"]
        .as_str()
        .filter(|s| s.len() <= 4 * 1024 * 1024)
        .ok_or(BAD)?;
    let b = STANDARD.decode(raw).map_err(|_| BAD)?;
    let id = age::scrypt::Identity::new(age::secrecy::SecretString::from(pass.to_owned()));
    let reader = age::Decryptor::new(&b[..])
        .map_err(|_| BAD)?
        .decrypt(std::iter::once(&id as &dyn age::Identity))
        .map_err(|_| BAD)?;
    let mut data = Zeroizing::new(Vec::new());
    reader
        .take(2 * 1024 * 1024 + 1)
        .read_to_end(&mut data)
        .map_err(|_| BAD)?;
    if data.len() > 2 * 1024 * 1024 {
        return Err(BAD);
    }
    let mut decoded = SensitiveJson(serde_json::from_slice(&data).map_err(|_| BAD)?);
    if decoded["schema"] != "lumapocket.ai-pool.v1" {
        return Err(BAD);
    }
    if !decoded["entries"].is_array() {
        return Err(BAD);
    }
    let Value::Array(list) = decoded.0["entries"].take() else {
        return Err(BAD);
    };
    let list: Vec<_> = list.into_iter().map(SensitiveJson).collect();
    if list.len() > 64 {
        return Err(BAD);
    }
    Ok(list)
}
#[cfg(test)]
pub(in crate::sync) fn merge_pool(state: &AppState, entries: Vec<SensitiveJson>) -> Result<usize> {
    let lib = state.library.read().or_recover();
    state
        .sync
        .ai
        .change(state, "quota_updated", |p| plan_pool(&lib, p, entries))
}
pub(in crate::sync) fn plan_pool(
    lib: &crate::core::model::Library,
    pool: &mut Pool,
    entries: Vec<SensitiveJson>,
) -> Result<usize> {
    let mut checked = vec![];
    for mut raw in entries {
        if raw["mode"] == "browser_profile" {
            let Some(uuid) = raw["syncUuid"].as_str().filter(|s| !s.is_empty()) else {
                continue;
            };
            let Some(profile) = lib
                .find_by_sync_uuid(uuid)
                .filter(|p| p.sync_to_phone && !p.archived && p.trashed == 0)
            else {
                continue;
            };
            raw.0["profileId"] = json!(profile.id);
        }
        let mut a = account_for(lib, &raw)?;
        a.enabled = false;
        checked.push(a);
    }
    let mut count = 0;
    for a in checked {
        if pool.accounts.len() >= 64
            || pool.accounts.iter().any(|old| {
                (!a.web() && a.key == old.key)
                    || (a.web() && old.profile == a.profile)
                    || (!old.key.is_empty()
                        && (a.name.contains(&old.key)
                            || a.model_filter.contains(&old.key)
                            || a.group.contains(&old.key)))
                    || (!a.web()
                        && (old.name.contains(&a.key)
                            || old.model_filter.contains(&a.key)
                            || old.group.contains(&a.key)))
            })
            || (!pool.token.is_empty()
                && (a.key == pool.token
                    || a.name.contains(&pool.token)
                    || a.model_filter.contains(&pool.token)
                    || a.group.contains(&pool.token)))
        {
            continue;
        }
        pool.accounts.push(a);
        count += 1;
    }
    Ok(count)
}
