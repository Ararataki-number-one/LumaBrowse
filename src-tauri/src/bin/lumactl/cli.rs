//! Command-line argument parsing, command routing and exit status.
use crate::{client::Control, mcp::serve_mcp, snapshot::query_snapshot};
use serde_json::json;
use std::path::PathBuf;

fn default_data_dir() -> Option<PathBuf> {
    std::env::var_os("LUMA_DATA_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("LumaBrowse-v2"))
        })
}

pub(super) fn run() {
    let mut args = std::env::args().skip(1).peekable();
    let dir = if args.peek().is_some_and(|s| s == "--data-dir") {
        args.next();
        args.next().map(PathBuf::from)
    } else {
        default_data_dir()
    };
    let Some(dir) = dir else { usage() };
    let mode = args.next().unwrap_or_default();
    let rest: Vec<String> = args.collect();
    if mode == "mcp" {
        if let Err(e) = serve_mcp(&dir) {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return;
    }
    let res = match mode.as_str() {
        "profiles" | "windows" | "projects" | "status" | "summary" => query_snapshot(&dir, &mode),
        "tabs" => Control::load(&dir).and_then(|c| c.request("GET", "tabs", "")),
        "memory" => Control::load(&dir).and_then(|c| c.request("GET", "telemetry/memory", "")),
        "align-geo" | "align-profile-geo" | "align_profile_geo" => {
            let id = rest
                .first()
                .and_then(|v| v.parse::<u32>().ok())
                .filter(|&n| n > 0)
                .unwrap_or_else(|| usage());
            let probe = match &rest[1..] {
                [] => false,
                [flag] if flag == "--probe-if-missing" => true,
                _ => usage(),
            };
            Control::load(&dir).and_then(|api| api.align_geo(id, probe))
        }
        "freeze-inactive-tabs" | "freeze_inactive_tabs" => {
            let id = rest
                .first()
                .and_then(|v| v.parse::<u32>().ok())
                .filter(|&n| n > 0)
                .unwrap_or_else(|| usage());
            Control::load(&dir).and_then(|api| {
                api.request(
                    "POST",
                    &format!("profiles/{id}/tabs/freeze-inactive"),
                    &json!({"keepTargetId":rest.get(1)}).to_string(),
                )
            })
        }
        "cache-scan" => {
            Control::load(&dir).and_then(|api| api.request("GET", "maintenance/cache-scan", ""))
        }
        "cache-clean" => {
            let id = rest.first().map(|v| {
                v.parse::<u32>()
                    .ok()
                    .filter(|&n| n > 0)
                    .unwrap_or_else(|| usage())
            });
            Control::load(&dir).and_then(|api| {
                api.request(
                    "POST",
                    "maintenance/cache-clean",
                    &json!({"profileId":id}).to_string(),
                )
            })
        }
        "memory-optimize" => {
            Control::load(&dir).and_then(|c| c.request("POST", "telemetry/memory/optimize", ""))
        }
        "integrity" => Control::load(&dir).and_then(|c| c.request("GET", "system/integrity", "")),
        "kernels-health" => {
            Control::load(&dir).and_then(|c| c.request("GET", "kernels/health", ""))
        }
        "kernels-repair" => {
            Control::load(&dir).and_then(|c| c.request("POST", "kernels/repair", ""))
        }
        "hibernated" => Control::load(&dir).and_then(|c| c.request("GET", "hibernated", "")),
        "hibernate-all" => Control::load(&dir).and_then(|c| {
            c.request(
                "POST",
                "hibernated/all",
                &json!({"reason": "cli-all"}).to_string(),
            )
        }),
        "audit-fleet" => Control::load(&dir).and_then(|c| c.request("GET", "audit/fleet", "")),
        "audit-fix-all" => Control::load(&dir).and_then(|c| c.request("POST", "audit/fix-all", "")),
        "rpa-list" => Control::load(&dir).and_then(|c| c.request("GET", "rpa/macros", "")),
        "hibernate" => {
            let id = rest
                .first()
                .and_then(|s| s.parse::<u32>().ok())
                .filter(|&n| n > 0)
                .unwrap_or_else(|| usage());
            Control::load(&dir).and_then(|c| {
                c.request(
                    "POST",
                    &format!("profiles/{id}/hibernate"),
                    &json!({"reason": "cli"}).to_string(),
                )
            })
        }
        "wake" => {
            let id = rest
                .first()
                .and_then(|s| s.parse::<u32>().ok())
                .filter(|&n| n > 0)
                .unwrap_or_else(|| usage());
            let launch_mode = rest.get(1).and_then(|flag| match flag.as_str() {
                "--headless" | "headless" => Some("headless"),
                "--stealth" | "stealth" => Some("stealth"),
                "--visible" | "visible" => Some("visible"),
                _ => None,
            });
            let body = launch_mode
                .map(|m| json!({"mode": m}).to_string())
                .unwrap_or_default();
            Control::load(&dir)
                .and_then(|c| c.request("POST", &format!("profiles/{id}/wake"), &body))
        }
        "snapshots" => {
            let id = rest
                .first()
                .and_then(|s| s.parse::<u32>().ok())
                .filter(|&n| n > 0)
                .unwrap_or_else(|| usage());
            Control::load(&dir)
                .and_then(|c| c.request("GET", &format!("profiles/{id}/snapshots"), ""))
        }
        "snapshot-create" => {
            let id = rest
                .first()
                .and_then(|s| s.parse::<u32>().ok())
                .filter(|&n| n > 0)
                .unwrap_or_else(|| usage());
            let label = rest.get(1..).map(|s| s.join(" ")).unwrap_or_default();
            Control::load(&dir).and_then(|c| {
                c.request(
                    "POST",
                    &format!("profiles/{id}/snapshots"),
                    &json!({"label": label}).to_string(),
                )
            })
        }
        "rpa-run" => {
            if rest.len() < 2 {
                usage();
            }
            let ids: Vec<u32> = rest[1]
                .split(',')
                .filter_map(|s| s.trim().parse::<u32>().ok())
                .filter(|&n| n > 0)
                .collect();
            if ids.is_empty() {
                usage();
            }
            Control::load(&dir).and_then(|c| {
                c.request(
                    "POST",
                    "rpa/run",
                    &json!({"macroId": rest[0], "profileIds": ids}).to_string(),
                )
            })
        }
        "open" => {
            let id = rest
                .first()
                .and_then(|s| s.parse::<u32>().ok())
                .filter(|&n| n > 0)
                .unwrap_or_else(|| usage());
            let launch_mode = rest.get(1).and_then(|flag| match flag.as_str() {
                "--headless" | "headless" => Some("headless"),
                "--stealth" | "stealth" => Some("stealth"),
                "--visible" | "visible" => Some("visible"),
                _ => None,
            });
            let body = launch_mode
                .map(|m| json!({"mode": m}).to_string())
                .unwrap_or_default();
            Control::load(&dir)
                .and_then(|c| c.request("POST", &format!("profiles/{id}/open"), &body))
        }
        "mode" => {
            if rest.len() != 2 {
                usage();
            }
            let id = rest[0]
                .parse::<u32>()
                .ok()
                .filter(|&n| n > 0)
                .unwrap_or_else(|| usage());
            let target = match rest[1].as_str() {
                "visible" | "headless" | "stealth" => rest[1].as_str(),
                _ => usage(),
            };
            Control::load(&dir).and_then(|c| {
                c.request(
                    "POST",
                    &format!("profiles/{id}/mode"),
                    &json!({"mode": target}).to_string(),
                )
            })
        }
        "screenshot" => {
            let id = rest
                .first()
                .and_then(|s| s.parse::<u32>().ok())
                .filter(|&n| n > 0)
                .unwrap_or_else(|| usage());
            Control::load(&dir)
                .and_then(|c| c.request("GET", &format!("profiles/{id}/screenshot"), ""))
        }
        "audit" => {
            let id = rest
                .first()
                .and_then(|s| s.parse::<u32>().ok())
                .filter(|&n| n > 0)
                .unwrap_or_else(|| usage());
            Control::load(&dir).and_then(|c| c.request("GET", &format!("profiles/{id}/audit"), ""))
        }
        "ai-quota-health" | "get-ai-quota-health" | "get_ai_quota_health" => {
            Control::load(&dir).and_then(|api| api.request("GET", "ai-quota/health", ""))
        }
        "ai-activity" | "get-ai-activity" | "get_ai_activity" => {
            let path = if rest.is_empty() {
                "ai-activity".into()
            } else {
                let id = rest[0]
                    .parse::<u32>()
                    .ok()
                    .filter(|&v| v > 0)
                    .unwrap_or_else(|| usage());
                format!("profiles/{id}/ai-activity")
            };
            Control::load(&dir).and_then(|c| c.request("GET", &path, ""))
        }
        "page-snapshot" | "page-wait-idle" | "page-diagnostics" | "page-recover"
        | "page_snapshot" | "page_wait_idle" | "page_diagnostics" | "page_recover" => {
            let id = rest
                .first()
                .and_then(|s| s.parse::<u32>().ok())
                .filter(|&v| v > 0)
                .unwrap_or_else(|| usage());
            let op = mode[5..].replace('_', "-");
            let path = format!("profiles/{id}/page/{op}");
            Control::load(&dir).and_then(|c|{
                if op=="diagnostics" {return c.request("GET",&path,"");}
                let number = |idx:usize|rest.get(idx).map(|v|v.parse::<u64>().unwrap_or_else(|_|usage()));
                let body = match op.as_str() {
                    "snapshot" => json!({"selector":rest.get(1),"maxElements":number(2),"maxChars":number(3),"targetId":rest.get(4)}),
                    "wait-idle" => json!({"quietMs":number(1),"timeoutMs":number(2),"targetId":rest.get(3)}),
                    _ => json!({"url":rest.get(1),"targetId":rest.get(2)}),
                };
                c.request("POST",&path,&body.to_string())
            })
        }
        "page-open" => {
            if rest.len() < 2 {
                usage();
            }
            let id = rest[0]
                .parse::<u32>()
                .ok()
                .filter(|&n| n > 0)
                .unwrap_or_else(|| usage());
            Control::load(&dir).and_then(|c| {
                c.request(
                    "POST",
                    &format!("profiles/{id}/page/open-url"),
                    &json!({"url": rest[1]}).to_string(),
                )
            })
        }
        "page-dom" => {
            let id = rest
                .first()
                .and_then(|s| s.parse::<u32>().ok())
                .filter(|&n| n > 0)
                .unwrap_or_else(|| usage());
            let body = rest
                .get(1)
                .map(|sel| json!({"selector": sel}).to_string())
                .unwrap_or_default();
            Control::load(&dir)
                .and_then(|c| c.request("POST", &format!("profiles/{id}/page/read-dom"), &body))
        }
        "page-click" | "page-type" => {
            let id = rest
                .first()
                .and_then(|s| s.parse::<u32>().ok())
                .filter(|&v| v > 0)
                .unwrap_or_else(|| usage());
            let (mut body, idx) = match rest.get(1).map(String::as_str) {
                Some("--ref") => (json!({"ref":rest.get(2).unwrap_or_else(||usage())}), 3),
                Some(selector) => (json!({"selector":selector}), 2),
                None => usage(),
            };
            if mode == "page-type" {
                body["text"] = json!(rest.get(idx).unwrap_or_else(|| usage()));
            }
            let op = &mode[5..];
            Control::load(&dir).and_then(|c| {
                c.request(
                    "POST",
                    &format!("profiles/{id}/page/{op}"),
                    &body.to_string(),
                )
            })
        }
        "page-eval" => {
            if rest.len() < 2 {
                usage();
            }
            let id = rest[0]
                .parse::<u32>()
                .ok()
                .filter(|&n| n > 0)
                .unwrap_or_else(|| usage());
            Control::load(&dir).and_then(|c| {
                c.request(
                    "POST",
                    &format!("profiles/{id}/page/eval"),
                    &json!({"expression": rest[1..].join(" ")}).to_string(),
                )
            })
        }
        "close" | "clone" | "cdp" => {
            let id = rest
                .first()
                .and_then(|s| s.parse::<u32>().ok())
                .filter(|&n| n > 0)
                .unwrap_or_else(|| usage());
            let method = if mode == "cdp" { "GET" } else { "POST" };
            Control::load(&dir)
                .and_then(|c| c.request(method, &format!("profiles/{id}/{mode}"), ""))
        }
        "hot-swap" => {
            if rest.len() != 2 {
                usage();
            }
            let id = rest[0]
                .parse::<u32>()
                .ok()
                .filter(|&n| n > 0)
                .unwrap_or_else(|| usage());
            let proxy = if rest[1].eq_ignore_ascii_case("direct") {
                ""
            } else {
                rest[1].as_str()
            };
            Control::load(&dir).and_then(|c| {
                c.request(
                    "POST",
                    &format!("profiles/{id}/hot-swap-proxy"),
                    &json!({"proxy": proxy}).to_string(),
                )
            })
        }
        _ => usage(),
    };
    match res {
        Ok(v) => println!("{v}"),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}

fn usage() -> ! {
    eprintln!("lumactl.exe [--data-dir DIR] align-geo <id> [--probe-if-missing]");
    eprintln!(
        "lumactl.exe [--data-dir DIR] (profiles | windows | projects | status | summary | tabs | memory | memory-optimize | freeze-inactive-tabs <id> [keepTargetId] | cache-scan | cache-clean [id] | integrity | kernels-health | kernels-repair | hibernated | hibernate-all | audit-fleet | audit-fix-all | rpa-list) | mcp | open <id> [--headless|--stealth|--visible] | mode <id> <visible|headless|stealth> | (screenshot | audit | hibernate | snapshots | close | clone | cdp) <id> | wake <id> [--headless|--stealth|--visible] | snapshot-create <id> [label] | rpa-run <macro_id> <id1,id2> | page-open <id> <url> | page-dom <id> [sel] | ai-quota-health | ai-activity [id] | page-snapshot <id> [sel] [maxElements] [maxChars] [targetId] | page-wait-idle <id> [quietMs] [timeoutMs] [targetId] | page-diagnostics <id> | page-recover <id> [url] [targetId] | page-click <id> (<sel>|--ref <ref>) | page-type <id> (<sel>|--ref <ref>) <text> | page-eval <id> <js> | hot-swap <id> <proxy|direct>"
    );
    std::process::exit(2);
}
