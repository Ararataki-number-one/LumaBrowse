//! Decode request bodies and map paths and methods to local API actions.

use super::actions::{ApiAction, Parsed};
use crate::browser::{
    engines::LaunchMode,
    page_types::{ClickArgs, EvalArgs, OpenUrlArgs, ReadDomArgs, TypeArgs, WaitArgs},
};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
struct Create {
    name: String,
    #[serde(default)]
    runtime: String,
    #[serde(default)]
    group: String,
    #[serde(default)]
    proxy: String,
}

#[derive(Deserialize)]
struct Swap {
    proxy: String,
}

#[derive(Deserialize, Default)]
struct OpenBody {
    #[serde(default)]
    mode: Option<LaunchMode>,
    #[serde(default)]
    urls: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct ModeBody {
    mode: LaunchMode,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OptimizeMemBody {
    #[serde(default, deserialize_with = "present")]
    profile_id: Option<std::num::NonZeroU32>,
    #[serde(default, deserialize_with = "present")]
    include_manager: Option<bool>,
}

// Omission means all windows. Invalid values, including explicit null,
// must not widen a request to that default.
fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FreezeBody {
    keep_target_id: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
struct AlignGeoBody {
    probe_if_missing: bool,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CleanBody {
    profile_id: Option<u32>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct HibernateBody {
    #[serde(default)]
    reason: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct WakeBody {
    #[serde(default)]
    mode: Option<LaunchMode>,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct SnapshotBody {
    #[serde(default)]
    label: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RunRpaBody {
    macro_id: String,
    profile_ids: Vec<u32>,
    #[serde(default)]
    stagger_ms: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SyncBroadcastBody {
    profile_ids: Vec<u32>,
    action: Value,
    #[serde(default)]
    humanize: Option<bool>,
}

fn page_options<T: serde::de::DeserializeOwned + Default>(body: &[u8]) -> Parsed<T> {
    if body.is_empty() {
        Ok(T::default())
    } else {
        serde_json::from_slice(body).map_err(|_| 400)
    }
}

pub(super) fn route(method: &str, path: &str, body: &[u8]) -> Parsed<ApiAction> {
    use ApiAction::*;
    match (method, path) {
        ("GET", "/api/v1/health") => Ok(Health),
        ("GET", "/api/v1/profiles") => Ok(ListProfiles),
        ("GET", "/api/v1/ai-activity") => Ok(AiActivity { id: None }),
        ("GET", "/api/v1/ai-quota/health") => Ok(AiQuotaHealth),
        ("GET", "/api/v1/tabs") | ("GET", "/api/tabs") => Ok(ListRunningTabs),
        (
            "GET",
            "/api/v1/telemetry/memory" | "/api/telemetry/memory" | "/api/v1/telemetry/memory/fresh",
        ) => Ok(MemoryTelemetry {
            force_refresh: path.ends_with("/fresh"),
        }),
        ("GET", "/api/v1/memory/breakdown" | "/api/v1/memory/breakdown/fresh") => {
            Ok(MemoryBreakdown {
                force_refresh: path.ends_with("/fresh"),
            })
        }
        ("GET", "/api/v1/maintenance/cache-scan") => Ok(ScanCaches),
        ("POST", "/api/v1/maintenance/cache-clean") => {
            let args: CleanBody = page_options(body)?;
            if args.profile_id == Some(0) {
                return Err(400);
            }
            Ok(CleanCaches {
                profile_id: args.profile_id,
            })
        }
        ("POST", "/api/v1/memory/optimize" | "/api/v1/telemetry/memory/optimize") => {
            let parsed: OptimizeMemBody = page_options(body)?;
            Ok(OptimizeMemory {
                profile_id: parsed.profile_id.map(std::num::NonZeroU32::get),
                include_manager: parsed.include_manager.unwrap_or(true),
            })
        }
        ("GET", "/api/v1/system/integrity") | ("GET", "/api/system/integrity") => {
            Ok(SystemIntegrity)
        }
        ("GET", "/api/v1/kernels/health") => Ok(KernelsHealth),
        ("POST", "/api/v1/kernels/repair") => Ok(KernelsRepair),
        ("GET", "/api/v1/hibernated") => Ok(ListHibernated),
        ("POST", "/api/v1/hibernated/all") => {
            let parsed: HibernateBody = if body.is_empty() {
                HibernateBody::default()
            } else {
                serde_json::from_slice(body).map_err(|_| 400u16)?
            };
            Ok(HibernateAll {
                reason: parsed.reason.unwrap_or_else(|| "api-all".into()),
            })
        }
        ("GET", "/api/v1/audit/fleet") => Ok(AuditFleet),
        ("POST", "/api/v1/audit/fix-all") => Ok(FixAuditFleet),
        ("GET", "/api/v1/rpa/macros") => Ok(ListRpaMacros),
        ("POST", "/api/v1/rpa/run") => {
            let parsed: RunRpaBody = serde_json::from_slice(body).map_err(|_| 400u16)?;
            if !crate::core::limits::valid_target_batch(&parsed.profile_ids) {
                return Err(400);
            }
            Ok(RunRpaMacro {
                macro_id: parsed.macro_id,
                profile_ids: parsed.profile_ids,
                stagger_ms: parsed.stagger_ms.unwrap_or(200),
            })
        }
        ("POST", "/api/v1/sync-broadcast") => {
            let parsed: SyncBroadcastBody = serde_json::from_slice(body).map_err(|_| 400u16)?;
            if !crate::core::limits::valid_target_batch(&parsed.profile_ids) {
                return Err(400);
            }
            Ok(SyncBroadcast {
                profile_ids: parsed.profile_ids,
                action: parsed.action,
                humanize: parsed.humanize.unwrap_or(true),
            })
        }
        ("POST", "/api/v1/profiles") => {
            let Create {
                name,
                runtime,
                group,
                proxy,
            } = serde_json::from_slice(body).map_err(|_| 400u16)?;
            Ok(CreateProfile {
                name,
                runtime,
                group,
                proxy,
            })
        }
        _ => {
            let (number, op) = path
                .strip_prefix("/api/v1/profiles/")
                .and_then(|p| p.split_once('/'))
                .ok_or(404u16)?;
            let id = number
                .parse::<u32>()
                .ok()
                .filter(|&id| id > 0 && !number.starts_with('+'))
                .ok_or(400u16)?;
            match (method, op) {
                ("POST", "tabs/freeze-inactive") => {
                    let args: FreezeBody = page_options(body)?;
                    Ok(FreezeInactiveTabs {
                        id,
                        keep_target_id: args.keep_target_id,
                    })
                }
                ("POST", "open") => {
                    let parsed = if body.is_empty() {
                        OpenBody::default()
                    } else {
                        serde_json::from_slice(body).map_err(|_| 400u16)?
                    };
                    Ok(OpenProfile {
                        id,
                        mode: parsed.mode,
                        urls: parsed.urls,
                    })
                }
                ("POST", "mode") => {
                    let ModeBody { mode } = serde_json::from_slice(body).map_err(|_| 400u16)?;
                    Ok(SwitchMode { id, mode })
                }
                ("GET", "screenshot") => Ok(CaptureScreenshot { id }),
                ("POST", "page/open-url") => {
                    let args: OpenUrlArgs = serde_json::from_slice(body).map_err(|_| 400u16)?;
                    Ok(PageOpenUrl { id, args })
                }
                ("POST", "page/read-dom") => {
                    let args: ReadDomArgs = if body.is_empty() {
                        ReadDomArgs::default()
                    } else {
                        serde_json::from_slice(body).map_err(|_| 400u16)?
                    };
                    Ok(PageReadDom { id, args })
                }
                ("GET", "ai-activity") => Ok(AiActivity { id: Some(id) }),
                ("GET", "page/diagnostics") => Ok(PageDiagnostics { id }),
                ("POST", "page/snapshot") => Ok(PageSnapshot {
                    id,
                    args: page_options(body)?,
                }),
                ("POST", "page/wait-idle") => Ok(PageWaitIdle {
                    id,
                    args: page_options(body)?,
                }),
                ("POST", "page/recover") => Ok(PageRecover {
                    id,
                    args: page_options(body)?,
                }),
                ("POST", "page/click") => {
                    let args: ClickArgs = serde_json::from_slice(body).map_err(|_| 400u16)?;
                    Ok(PageClick { id, args })
                }
                ("POST", "page/type") => {
                    let args: TypeArgs = serde_json::from_slice(body).map_err(|_| 400u16)?;
                    Ok(PageType { id, args })
                }
                ("POST", "page/wait") => {
                    let args: WaitArgs = serde_json::from_slice(body).map_err(|_| 400u16)?;
                    Ok(PageWait { id, args })
                }
                ("POST", "page/eval") => {
                    let args: EvalArgs = serde_json::from_slice(body).map_err(|_| 400u16)?;
                    Ok(PageEval { id, args })
                }
                ("GET", "audit") => Ok(AuditProfile { id }),
                ("POST", "align-geo") => {
                    let args: AlignGeoBody = page_options(body)?;
                    Ok(AlignProfileGeo {
                        id,
                        probe_if_missing: args.probe_if_missing,
                    })
                }
                ("POST", "audit/fix") => Ok(FixProfileAudit { id }),
                ("GET", "network-logs") => Ok(ProfileNetworkLogs { id }),
                ("POST", "close") => Ok(CloseProfile { id }),
                ("POST", "clone") => Ok(CloneProfile { id }),
                ("GET", "cdp") => Ok(GetCdp { id }),
                ("POST", "hot-swap-proxy") => {
                    let Swap { proxy } = serde_json::from_slice(body).map_err(|_| 400u16)?;
                    Ok(HotSwapProxy { id, proxy })
                }
                ("POST", "hibernate") => {
                    let parsed: HibernateBody = if body.is_empty() {
                        HibernateBody::default()
                    } else {
                        serde_json::from_slice(body).map_err(|_| 400u16)?
                    };
                    Ok(HibernateProfile {
                        id,
                        reason: parsed.reason.unwrap_or_else(|| "api".into()),
                    })
                }
                ("POST", "wake") => {
                    let parsed: WakeBody = if body.is_empty() {
                        WakeBody::default()
                    } else {
                        serde_json::from_slice(body).map_err(|_| 400u16)?
                    };
                    Ok(WakeProfile {
                        id,
                        mode: parsed.mode,
                    })
                }
                ("GET", "snapshots") => Ok(ListSnapshots { id }),
                ("POST", "snapshots") => {
                    let parsed: SnapshotBody = if body.is_empty() {
                        SnapshotBody::default()
                    } else {
                        serde_json::from_slice(body).map_err(|_| 400u16)?
                    };
                    Ok(CreateSnapshot {
                        id,
                        label: parsed.label.unwrap_or_default(),
                    })
                }
                (
                    _,
                    "open" | "mode" | "screenshot" | "page/open-url" | "page/read-dom"
                    | "page/click" | "page/type" | "page/wait" | "page/eval" | "audit"
                    | "audit/fix" | "align-geo" | "network-logs" | "close" | "clone" | "cdp"
                    | "hot-swap-proxy" | "hibernate" | "wake" | "snapshots",
                ) => Err(405),
                _ => Err(404),
            }
        }
    }
}
