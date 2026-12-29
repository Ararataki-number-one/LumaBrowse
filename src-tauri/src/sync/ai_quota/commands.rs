use super::account::account;
use super::account::clean_filter;
use super::account::clear_cooldown;
use super::listener::serve;
use super::pool::switched;
use super::refresh::refresh;
use super::sensitive::SensitiveJson;
use super::types::INVALID;
use super::types::Result;
use crate::core::RecoverLock;
use crate::core::context::AppState;
use crate::core::model::now_ms;
use serde_json::Value;
use serde_json::json;
use std::sync::Arc;
use tokio::net::TcpListener;
use zeroize::Zeroize;

pub async fn command(state: Arc<AppState>, input: Value, local: bool) -> Result<Value> {
    let radar = &state.sync.ai;
    let input = SensitiveJson(input);
    let action = input["action"].as_str().unwrap_or_default();
    let id = input["accountId"].as_str().unwrap_or_default();
    match action {
        "self_test" if local => return Ok(radar.health()),
        "status" => {
            if input["refresh"] == true {
                refresh(&state, "").await?
            }
            return Ok(radar.view(&state, local));
        }
        "refresh_all" => refresh(&state, "").await?,
        "probe" if local => refresh(&state, id).await?,
        "gateway" if local => {
            let _guard = radar.manage.lock().await;
            if input["enabled"] == true {
                if input["independent"] != true {
                    return Err("请确认只在独立授权、允许故障转移的上游之间切换");
                }
                let port = input["port"].as_u64().unwrap_or(17892);
                if !(1024..=65535).contains(&port) || port == 17890 {
                    return Err("端口不可用");
                }
                let token = input["token"].as_str().unwrap_or_default();
                if !(20..=256).contains(&token.len())
                    || !token.bytes().all(|b| b.is_ascii_graphic())
                {
                    return Err("请输入 20 至 256 位本机令牌");
                }
                let listener = TcpListener::bind(("127.0.0.1", port as u16))
                    .await
                    .map_err(|_| "端口已被占用")?;
                radar.change(&state, "quota_updated", |p| {
                    if p.accounts.iter().any(|a| {
                        a.key == token
                            || a.name.contains(token)
                            || a.group.contains(token)
                            || a.model_filter.contains(token)
                    }) {
                        return Err(INVALID);
                    }
                    p.token.zeroize();
                    p.token = token.into();
                    p.port = port as u16;
                    Ok(())
                })?;
                radar.stop();
                *radar.listener.lock().or_recover() =
                    Some(tokio::spawn(serve(Arc::downgrade(&state), listener)));
            } else {
                radar.stop();
                radar.change(&state, "quota_updated", |p| {
                    p.token.zeroize();
                    Ok(())
                })?;
            }
        }
        "add" if local => {
            let a = account(&state, &input)?;
            radar.change(&state, "quota_updated", move |p| {
                if p.accounts.len() >= 64
                    || p.accounts.iter().any(|b| {
                        (!a.web() && a.key == b.key)
                            || (a.web() && b.profile == a.profile)
                            || (!b.key.is_empty()
                                && (a.name.contains(&b.key)
                                    || a.group.contains(&b.key)
                                    || a.model_filter.contains(&b.key)))
                    })
                    || (!p.token.is_empty()
                        && (a.key == p.token
                            || a.name.contains(&p.token)
                            || a.group.contains(&p.token)
                            || a.model_filter.contains(&p.token)))
                    || (!a.key.is_empty()
                        && p.accounts.iter().any(|b| {
                            b.name.contains(&a.key)
                                || b.group.contains(&a.key)
                                || b.model_filter.contains(&a.key)
                        }))
                {
                    return Err("账号已存在或配置不安全");
                }
                if p.active.is_empty() {
                    p.active = a.id.clone()
                }
                p.accounts.push(a);
                Ok(())
            })?
        }
        "delete" | "toggle" if local => radar.change(&state, "quota_updated", |p| {
            let a = p.accounts.iter_mut().find(|a| a.id == id).ok_or(INVALID)?;
            if action == "delete" {
                p.accounts.retain(|a| a.id != id)
            } else {
                a.enabled = !a.enabled
            }
            if p.active == id {
                p.active = p
                    .accounts
                    .iter()
                    .find(|a| a.ready())
                    .map(|a| a.id.clone())
                    .unwrap_or_default()
            }
            Ok(())
        })?,
        "set_strategy" => radar.change(&state, "quota_updated", |p| {
            let st = input["strategy"].as_str().unwrap_or_default();
            if !matches!(
                st,
                "priority" | "round_robin" | "highest_quota" | "health_weighted"
            ) {
                return Err(INVALID);
            }
            p.strategy = st.into();
            p.cursor = 0;
            Ok(())
        })?,
        "set_filter" if local => radar.change(&state, "quota_updated", |p| {
            let value = clean_filter(input["modelFilter"].as_str().ok_or(INVALID)?)?;
            if (!p.token.is_empty() && value.contains(&p.token))
                || p.accounts
                    .iter()
                    .any(|a| !a.key.is_empty() && value.contains(&a.key))
            {
                return Err(INVALID);
            }
            let a = p
                .accounts
                .iter_mut()
                .find(|a| a.id == id && !a.web())
                .ok_or(INVALID)?;
            a.model_filter = value;
            Ok(())
        })?,
        "clear_cooldown" => radar.change(&state, "quota_updated", |p| {
            let a = p.accounts.iter_mut().find(|a| a.id == id).ok_or(INVALID)?;
            clear_cooldown(a)
        })?,
        "mark_cooldown" => radar.change(&state, "quota_updated", |p| {
            let a = p.accounts.iter_mut().find(|a| a.id == id).ok_or(INVALID)?;
            a.revive();
            if !a.ready() {
                return Err("当前账号已有额度限制，请等待重置或重新检测");
            }
            let until = input["resetAtMs"].as_i64().unwrap_or_else(|| {
                now_ms()
                    + 1000
                        * input["cooldownSec"]
                            .as_u64()
                            .unwrap_or(a.window)
                            .clamp(1, 2592000) as i64
            });
            if until <= now_ms() || until > now_ms() + 2592000000 {
                return Err(INVALID);
            }
            a.cool(until);
            Ok(())
        })?,
        "activate" | "next_ready" => {
            let (from, target) = {
                let mut p = radar.pool.write().or_recover();
                for a in &mut p.accounts {
                    a.revive();
                }
                let source = if action == "next_ready" && !id.is_empty() {
                    id
                } else {
                    &p.active
                };
                let from = p.accounts.iter().find(|a| a.id == source).cloned();
                let to = p
                    .accounts
                    .iter()
                    .filter(|a| {
                        a.ready()
                            && if action == "activate" {
                                a.id == id
                            } else {
                                a.id != source
                                    && from.as_ref().is_none_or(|f| {
                                        f.web() == a.web()
                                            && (a.web()
                                                || (f.provider == "anthropic")
                                                    == (a.provider == "anthropic"))
                                    })
                                    && a.status == "ready"
                            }
                    })
                    .min_by_key(|a| a.priority)
                    .cloned()
                    .ok_or("暂无可用账号")?;
                (from, to)
            };
            if target.web() {
                let valid = state
                    .library
                    .read()
                    .or_recover()
                    .get(target.profile)
                    .is_ok_and(|p| !p.archived && p.trashed == 0 && p.sync_uuid == target.uuid);
                if !valid
                    || !crate::browser::navigation_service::launch_url(
                        &state,
                        target.profile,
                        &target.base,
                    )
                    .await
                {
                    return Err("无法打开绑定环境");
                }
            }
            radar.change(&state, "account_switched", |p| {
                if !p.accounts.iter().any(|a| a.id == target.id && a.ready()) {
                    return Err(INVALID);
                }
                if target.web()
                    && action == "next_ready"
                    && let Some(a) = p
                        .accounts
                        .iter_mut()
                        .find(|a| from.as_ref().is_some_and(|f| a.id == f.id))
                {
                    a.cool(now_ms() + a.window as i64 * 1000)
                }
                let old = p.active.clone();
                switched(p, &old, &target.id, "手动选择");
                Ok(())
            })?;
        }
        _ => return Err("不支持的操作"),
    }
    if local {
        return Ok(radar.view(&state, true));
    }
    let p = radar.pool.write().or_recover();
    Ok(
        json!({"ok":true,"action":action,"activeAccountId":p.active,"activeAccountName":p.accounts.iter().find(|a|a.id==p.active).map(|a|a.name.as_str()).unwrap_or_default(),"message":"设置已更新"}),
    )
}
