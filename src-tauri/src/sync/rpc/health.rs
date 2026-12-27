use crate::core::RecoverLock;
use crate::core::context::AppState;
use crate::core::validation::public_label;
use crate::sync::node::RpcResponse;
use serde_json::Value;
use serde_json::json;
use std::time::Duration;

pub(super) async fn health(state: &AppState, id: String, input: Value) -> RpcResponse {
    use futures_util::{StreamExt, stream};
    let key = match input.get("syncUuid") {
        None => "",
        Some(Value::String(s)) => s.trim(),
        _ => return RpcResponse::err(id, "invalid_params", "环境标识无效"),
    };
    let limit = input["limit"].as_u64().unwrap_or(10).clamp(1, 10) as usize;
    let entries: Vec<_> = state
        .library
        .read()
        .or_recover()
        .profiles
        .iter()
        .filter(|p| {
            p.sync_to_phone
                && !p.archived
                && p.trashed == 0
                && (key.is_empty() || p.sync_uuid == key)
        })
        .take(limit)
        .map(|p| {
            (
                p.id,
                p.sync_uuid.clone(),
                public_label(&p.config.name).to_owned(),
                p.config.proxy.clone(),
            )
        })
        .collect();
    if !key.is_empty() && entries.is_empty() {
        return RpcResponse::err(id, "profile_not_found", "未找到已同步环境");
    }
    let results:Vec<Value>=stream::iter(entries).map(|(pid,uuid,name,proxy)|async move{
 let start=std::time::Instant::now();
 let summary=crate::network::address::mask_proxy(&proxy);
 let info=tokio::time::timeout(Duration::from_secs(4),crate::network::probe::probe_proxy(&proxy,4)).await;
 let latency=start.elapsed().as_millis().min(4000);
 let timeout=info.is_err();let info=info.unwrap_or_default();
 let exit=info.ip.parse::<std::net::IpAddr>().map(|v|v.to_string()).unwrap_or_default();
 let healthy=info.ok&&!exit.is_empty();
 let code=if healthy&&info.country_code.len()==2&&info.country_code.bytes().all(|b|b.is_ascii_alphabetic()){info.country_code.to_ascii_uppercase()}else{String::new()};
 json!({"profileId":pid,"syncUuid":uuid,"name":name,"proxySummary":summary,"healthy":healthy,"latencyMs":latency,"exitIp":if healthy{exit}else{String::new()},"countryCode":code,"error":if healthy{""}else if timeout{"体检超时"}else{"出口不可用"}})
 }).buffered(10).collect().await;
    let checked = results.len();
    let good = results.iter().filter(|x| x["healthy"] == true).count();
    RpcResponse::ok(
        id,
        json!({"ok":true,"action":"health_check","checkedCount":checked,"healthyCount":good,"results":results,"message":format!("已完成 {checked} 个环境代理体检（{good} 正常）")}),
    )
}
