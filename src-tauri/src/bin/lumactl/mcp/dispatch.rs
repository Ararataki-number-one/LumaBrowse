//! Validate a single tool call and dispatch to the snapshot reader or local API.
use crate::{client::Control, snapshot::query_snapshot};
use serde_json::{Value, json};
use std::path::Path;

pub(super) fn call_tool(dir: &Path, params: &Value) -> Result<Value, &'static str> {
    let name = params["name"].as_str().ok_or("Unknown tool")?;
    let args = &params["arguments"];
    let id_val = || -> Option<u32> { u32::try_from(args["id"].as_u64()?).ok().filter(|&n| n > 0) };
    let result = match name {
        "list_profiles" => query_snapshot(dir, "profiles"),
        "list_projects" => query_snapshot(dir, "projects"),
        "get_summary" => query_snapshot(dir, "summary"),
        "get_profile" => {
            let id = id_val().ok_or("Invalid profile id")?;
            query_snapshot(dir, "profiles").and_then(|mut data| {
                data["profiles"]
                    .as_array_mut()
                    .and_then(|arr| arr.iter_mut().find(|v| v["id"] == id).map(Value::take))
                    .ok_or_else(|| "找不到指定窗口".into())
            })
        }
        "get_ai_quota_health" => {
            Control::load(dir).and_then(|api| api.request("GET", "ai-quota/health", ""))
        }
        "get_ai_activity" => {
            let path = if args.get("id").is_some() {
                format!(
                    "profiles/{}/ai-activity",
                    id_val().ok_or("Invalid profile id")?
                )
            } else {
                "ai-activity".into()
            };
            Control::load(dir).and_then(|api| api.request("GET", &path, ""))
        }
        "list_running_tabs" => Control::load(dir).and_then(|api| api.request("GET", "tabs", "")),
        "get_memory_telemetry" => {
            Control::load(dir).and_then(|api| api.request("GET", "telemetry/memory", ""))
        }
        "check_system_integrity" => {
            Control::load(dir).and_then(|api| api.request("GET", "system/integrity", ""))
        }
        "inspect_kernels_health" => {
            Control::load(dir).and_then(|api| api.request("GET", "kernels/health", ""))
        }
        "repair_kernel_storage" => {
            Control::load(dir).and_then(|api| api.request("POST", "kernels/repair", ""))
        }
        "list_hibernated_profiles" => {
            Control::load(dir).and_then(|api| api.request("GET", "hibernated", ""))
        }
        "list_rpa_macros" => {
            Control::load(dir).and_then(|api| api.request("GET", "rpa/macros", ""))
        }
        "run_rpa_macro" => {
            Control::load(dir).and_then(|api| api.request("POST", "rpa/run", &args.to_string()))
        }
        "sync_broadcast_action" => Control::load(dir)
            .and_then(|api| api.request("POST", "sync-broadcast", &args.to_string())),
        "audit_all_profiles_summary" => {
            Control::load(dir).and_then(|api| api.request("GET", "audit/fleet", ""))
        }
        "fix_all_profiles_environment" => {
            Control::load(dir).and_then(|api| api.request("POST", "audit/fix-all", ""))
        }
        "hibernate_all_running_profiles" => Control::load(dir).and_then(|api| {
            api.request(
                "POST",
                "hibernated/all",
                &json!({"reason": "mcp-all"}).to_string(),
            )
        }),
        "align_profile_geo" => {
            let id = id_val().ok_or("Invalid profile id")?;
            let probe = match args.get("probeIfMissing") {
                None => false,
                Some(v) => v.as_bool().ok_or("Invalid probeIfMissing")?,
            };
            Control::load(dir).and_then(|api| api.align_geo(id, probe))
        }
        "freeze_inactive_tabs" => {
            let id = id_val().ok_or("Invalid profile id")?;
            Control::load(dir).and_then(|api| {
                api.request(
                    "POST",
                    &format!("profiles/{id}/tabs/freeze-inactive"),
                    &json!({"keepTargetId":args["keepTargetId"]}).to_string(),
                )
            })
        }
        "scan_browser_caches" => {
            Control::load(dir).and_then(|api| api.request("GET", "maintenance/cache-scan", ""))
        }
        "clean_browser_caches" => {
            let body = if args.is_null() {
                String::new()
            } else {
                args.to_string()
            };
            Control::load(dir).and_then(|api| api.request("POST", "maintenance/cache-clean", &body))
        }
        "optimize_browser_memory" => Control::load(dir)
            .and_then(|api| api.request("POST", "telemetry/memory/optimize", &args.to_string())),
        "open_profile"
        | "switch_profile_mode"
        | "capture_profile_screenshot"
        | "page_open_url"
        | "page_read_dom"
        | "page_snapshot"
        | "page_wait_idle"
        | "page_diagnostics"
        | "page_recover"
        | "page_click"
        | "page_type"
        | "page_wait"
        | "page_eval_js"
        | "audit_profile_environment"
        | "get_profile_network_logs"
        | "hibernate_profile"
        | "wake_hibernated_profile"
        | "list_profile_snapshots"
        | "create_profile_snapshot"
        | "close_profile"
        | "clone_profile"
        | "get_cdp_endpoint"
        | "hot_swap_proxy" => {
            let id = id_val().ok_or("Invalid profile id")?;
            let api = Control::load(dir).map_err(|_| "Control API unavailable")?;
            match name {
                "open_profile" => {
                    let body = if let Some(m) = args["mode"].as_str() {
                        json!({"mode": m}).to_string()
                    } else {
                        String::new()
                    };
                    api.request("POST", &format!("profiles/{id}/open"), &body)
                }
                "switch_profile_mode" => {
                    let m = args["mode"].as_str().ok_or("Invalid mode")?;
                    api.request(
                        "POST",
                        &format!("profiles/{id}/mode"),
                        &json!({"mode": m}).to_string(),
                    )
                }
                "capture_profile_screenshot" => {
                    api.request("GET", &format!("profiles/{id}/screenshot"), "")
                }
                "page_open_url" => api.request(
                    "POST",
                    &format!("profiles/{id}/page/open-url"),
                    &args.to_string(),
                ),
                "page_read_dom" => api.request(
                    "POST",
                    &format!("profiles/{id}/page/read-dom"),
                    &args.to_string(),
                ),
                "page_diagnostics" => {
                    api.request("GET", &format!("profiles/{id}/page/diagnostics"), "")
                }
                "page_snapshot" | "page_wait_idle" | "page_recover" => {
                    let op = name.trim_start_matches("page_").replace('_', "-");
                    api.request(
                        "POST",
                        &format!("profiles/{id}/page/{op}"),
                        &args.to_string(),
                    )
                }
                "page_click" => api.request(
                    "POST",
                    &format!("profiles/{id}/page/click"),
                    &args.to_string(),
                ),
                "page_type" => api.request(
                    "POST",
                    &format!("profiles/{id}/page/type"),
                    &args.to_string(),
                ),
                "page_wait" => api.request(
                    "POST",
                    &format!("profiles/{id}/page/wait"),
                    &args.to_string(),
                ),
                "page_eval_js" => api.request(
                    "POST",
                    &format!("profiles/{id}/page/eval"),
                    &args.to_string(),
                ),
                "audit_profile_environment" => {
                    api.request("GET", &format!("profiles/{id}/audit"), "")
                }
                "get_profile_network_logs" => {
                    api.request("GET", &format!("profiles/{id}/network-logs"), "")
                }
                "hibernate_profile" => api.request(
                    "POST",
                    &format!("profiles/{id}/hibernate"),
                    &args.to_string(),
                ),
                "wake_hibernated_profile" => {
                    api.request("POST", &format!("profiles/{id}/wake"), &args.to_string())
                }
                "list_profile_snapshots" => {
                    api.request("GET", &format!("profiles/{id}/snapshots"), "")
                }
                "create_profile_snapshot" => api.request(
                    "POST",
                    &format!("profiles/{id}/snapshots"),
                    &args.to_string(),
                ),
                "close_profile" => api.request("POST", &format!("profiles/{id}/close"), ""),
                "clone_profile" => api.request("POST", &format!("profiles/{id}/clone"), ""),
                "get_cdp_endpoint" => api.request("GET", &format!("profiles/{id}/cdp"), ""),
                "hot_swap_proxy" => {
                    let proxy = args["proxy"].as_str().ok_or("Invalid proxy")?;
                    let norm = if proxy.eq_ignore_ascii_case("direct") {
                        ""
                    } else {
                        proxy
                    };
                    api.request(
                        "POST",
                        &format!("profiles/{id}/hot-swap-proxy"),
                        &json!({"proxy": norm}).to_string(),
                    )
                }
                _ => unreachable!(),
            }
        }
        _ => return Err("Unknown tool"),
    };
    let (is_err, text) = match result {
        Ok(v) => (false, v.to_string()),
        Err(e) => (true, e),
    };
    Ok(json!({"isError": is_err, "content": [{"type": "text", "text": text}]}))
}
