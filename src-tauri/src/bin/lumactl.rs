#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
//! Standalone CLI and stdio MCP server for LumaBrowse v2.
//! Reads sanitized `public_snapshot.json` (zero secrets) and forwards authenticated actions to 127.0.0.1 Control API.
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, BufRead, Read, Write},
    net::{Ipv4Addr, TcpStream},
    path::{Path, PathBuf},
    time::Duration,
};

const OFFLINE: &str =
    "请先运行 LumaBrowse v2，并在「API & AI MCP」中启用本地可控自动化 API，确认数据目录一致";

#[derive(Deserialize)]
struct Control {
    port: u16,
    token: String,
}

impl Control {
    fn load(dir: &Path) -> Result<Self, String> {
        let file = fs::File::open(dir.join("control_api.json")).map_err(|_| OFFLINE)?;
        let mut bytes = Vec::new();
        file.take(4097)
            .read_to_end(&mut bytes)
            .map_err(|_| OFFLINE)?;
        if bytes.len() > 4096 {
            return Err(OFFLINE.into());
        }
        let config: Self = serde_json::from_slice(&bytes).map_err(|_| OFFLINE)?;
        if config.port == 0
            || !(1..=1024).contains(&config.token.len())
            || !config.token.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err(OFFLINE.into());
        }
        Ok(config)
    }

    fn align_geo(&self, id: u32, probe: bool) -> Result<Value, String> {
        self.request(
            "POST",
            &format!("profiles/{id}/align-geo"),
            &json!({"probeIfMissing": probe}).to_string(),
        )
    }

    fn request(&self, method: &str, path: &str, body: &str) -> Result<Value, String> {
        let timeout = if path == "health" {
            Duration::from_secs(2)
        } else {
            Duration::from_secs(32)
        };
        let mut socket = TcpStream::connect_timeout(
            &(Ipv4Addr::LOCALHOST, self.port).into(),
            Duration::from_secs(2),
        )
        .map_err(|_| OFFLINE)?;
        socket
            .set_read_timeout(Some(timeout))
            .map_err(|_| OFFLINE)?;
        socket
            .set_write_timeout(Some(timeout))
            .map_err(|_| OFFLINE)?;
        write!(
            socket,
            "{method} /api/v1/{path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.port,
            self.token,
            body.len()
        )
        .map_err(|_| OFFLINE)?;
        let err = "本地控制接口响应无效";
        let mut response = String::new();
        socket
            .take(8 * 1024 * 1024 + 1)
            .read_to_string(&mut response)
            .map_err(|_| "本地控制接口读取失败或超时")?;
        let (head, body) = response.split_once("\r\n\r\n").ok_or(err)?;
        let status = head
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|s| s.parse::<u16>().ok())
            .ok_or(err)?;
        if status == 401 {
            return Err("本地控制接口认证失败，请检查令牌".into());
        }
        let data: Value = serde_json::from_str(body).map_err(|_| err)?;
        if status != 200 {
            return Err(format!(
                "本地控制接口错误 ({status}) {}",
                data["error"].as_str().unwrap_or("操作失败")
            ));
        }
        Ok(data)
    }
}

fn query_snapshot(dir: &Path, action: &str) -> Result<Value, String> {
    let path = dir.join("public_snapshot.json");
    let raw = fs::read_to_string(path).map_err(|_| "请先运行 LumaBrowse v2")?;
    let snap: Value = serde_json::from_str(&raw).map_err(|_| "无法读取本机配置快照")?;
    if snap["apiEnabled"] != true {
        return Err("请在「API & AI MCP」中启用本地控制与自动化接口".into());
    }
    match action {
        "profiles" | "windows" => Ok(json!({ "profiles": snap["windows"] })),
        "projects" => Ok(json!({
            "projects": snap["projects"],
            "projectLayouts": snap["projectLayouts"],
        })),
        "status" | "summary" => Ok(json!({
            "version": snap["version"],
            "windows": snap["windows"].as_array().map(|a| a.len()).unwrap_or(0),
            "projects": snap["projects"].as_array().map(|a| a.len()).unwrap_or(0),
            "projectLayouts": snap["projectLayouts"],
        })),
        _ => Err("未知查询命令".into()),
    }
}

fn tool_schema(name: &str, description: &str, id: bool, proxy: bool, read_only: bool) -> Value {
    let mut properties = json!({});
    let mut required = Vec::new();
    if id {
        properties["id"] = json!({"type": "integer", "minimum": 1, "maximum": u32::MAX});
        required.push("id");
    }
    if proxy {
        properties["proxy"] = json!({"type": "string"});
        required.push("proxy");
    }
    json!({
        "name": name,
        "description": description,
        "inputSchema": {
            "type": "object",
            "properties": properties,
            "required": required,
            "additionalProperties": false
        },
        "annotations": {
            "readOnlyHint": read_only,
            "openWorldHint": !read_only
        }
    })
}

fn list_tools(dir: &Path) -> Vec<Value> {
    let mut tools = vec![
        tool_schema(
            "list_profiles",
            "列出本机隔离窗口公开摘要",
            false,
            false,
            true,
        ),
        tool_schema("get_profile", "读取指定窗口公开摘要", true, false, true),
        tool_schema("list_projects", "列出项目与窗口数量", false, false, true),
        tool_schema(
            "get_summary",
            "读取版本、窗口数与项目布局",
            false,
            false,
            true,
        ),
    ];
    if Control::load(dir)
        .and_then(|api| api.request("GET", "health", ""))
        .is_ok()
    {
        tools.extend([
            json!({
                "name": "open_profile",
                "description": "打开指定窗口（可选 mode: visible | headless | stealth，支持 AI 无头后台与隐形后台）",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "id": {"type": "integer", "minimum": 1, "maximum": u32::MAX},
                        "mode": {"type": "string", "enum": ["visible", "headless", "stealth"]}
                    },
                    "required": ["id"],
                    "additionalProperties": false
                },
                "annotations": {"readOnlyHint": false, "openWorldHint": true}
            }),
            json!({
                "name": "switch_profile_mode",
                "description": "无缝切换运行中窗口的显示模式（headless ⇄ visible ⇄ stealth），方便人工观察或接管 AI 进度",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "id": {"type": "integer", "minimum": 1, "maximum": u32::MAX},
                        "mode": {"type": "string", "enum": ["visible", "headless", "stealth"]}
                    },
                    "required": ["id", "mode"],
                    "additionalProperties": false
                },
                "annotations": {"readOnlyHint": false, "openWorldHint": true}
            }),
            tool_schema(
                "get_memory_telemetry",
                "实时读取主控台、系统内存及每个运行中隔离浏览器进程树的内存占用",
                false,
                false,
                true,
            ),
            tool_schema(
                "capture_profile_screenshot",
                "截取运行中窗口（含无头后台）当前页面的 JPEG 截图",
                true,
                false,
                true,
            ),
            tool_schema("close_profile", "关闭指定窗口", true, false, false),
            tool_schema(
                "hot_swap_proxy",
                "运行中热切窗口代理（direct 表示直连）",
                true,
                true,
                false,
            ),
            tool_schema("clone_profile", "克隆窗口配置", true, false, false),
            tool_schema(
                "get_cdp_endpoint",
                "获取运行中窗口本机 CDP 调试地址",
                true,
                false,
                true,
            ),
            tool_schema(
                "list_running_tabs",
                "聚合列出所有运行中隔离窗口的实时标签页",
                false,
                false,
                true,
            ),
            tool_schema(
                "check_system_integrity",
                "执行 redb 事务库与 Windows DPAPI 密文实时完整性体检",
                false,
                false,
                true,
            ),
            tool_schema(
                "inspect_kernels_health",
                "体检所有已安装浏览器内核（含 Servo Rust）的 PE 文件完整性、孤立临时残留与上游可更新状态",
                false,
                false,
                true,
            ),
            tool_schema(
                "repair_kernel_storage",
                "一键清理内核下载孤立临时分片、剔除损坏清单项并修复失效默认内核指针",
                false,
                false,
                false,
            ),
            json!({
                "name": "page_open_url",
                "description": "免 Playwright 直控网页：让指定运行中隔离窗口（Chromium CDP 或 Servo WebDriver）打开目标 URL",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "id": {"type": "integer", "minimum": 1, "maximum": u32::MAX},
                        "url": {"type": "string"},
                        "waitMs": {"type": "integer", "minimum": 0, "maximum": 8000}
                    },
                    "required": ["id", "url"],
                    "additionalProperties": false
                },
                "annotations": {"readOnlyHint": false, "openWorldHint": true}
            }),
            json!({
                "name": "page_read_dom",
                "description": "免 Playwright 直读网页：提取运行中窗口当前页面的正文摘要与可交互元素列表（含 selector/text/href）",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "id": {"type": "integer", "minimum": 1, "maximum": u32::MAX},
                        "selector": {"type": "string"},
                        "maxChars": {"type": "integer", "minimum": 500, "maximum": 64000}
                    },
                    "required": ["id"],
                    "additionalProperties": false
                },
                "annotations": {"readOnlyHint": true, "openWorldHint": false}
            }),
            tool_schema(
                "get_ai_quota_health",
                "自检本机 AI 网关，查看可用账号数、路由选择、健康分和首包延迟",
                false,
                false,
                true,
            ),
            json!({
                "name":"get_ai_activity",
                "description":"查看运行窗口的 AI 动作、人工提醒与接管锁。传 id 返回最近 40 条，不传则每窗口 8 条。",
                "inputSchema":{"type":"object","properties":{"id":{"type":"integer","minimum":1,"maximum":u32::MAX}},"additionalProperties":false},
                "annotations":{"readOnlyHint":true,"openWorldHint":false}
            }),
            json!({
                "name":"page_snapshot",
                "description":"紧凑网页快照与可点击、可输入的短 ref。页面变化后请重新获取。",
                "inputSchema":{"type":"object","properties":{
                    "id":{"type":"integer","minimum":1,"maximum":u32::MAX},
                    "targetId":{"type":"string"},"selector":{"type":"string"},
                    "maxElements":{"type":"integer","minimum":10,"maximum":200,"default":80},
                    "maxChars":{"type":"integer","minimum":400,"maximum":24000,"default":4000}
                },"required":["id"],"additionalProperties":false},
                "annotations":{"readOnlyHint":true,"openWorldHint":false}
            }),
            json!({
                "name":"page_wait_idle",
                "description":"等待页面加载完成且 DOM 文本与元素数量稳定。",
                "inputSchema":{"type":"object","properties":{
                    "id":{"type":"integer","minimum":1,"maximum":u32::MAX},
                    "targetId":{"type":"string"},
                    "quietMs":{"type":"integer","minimum":150,"maximum":4000,"default":500},
                    "timeoutMs":{"type":"integer","minimum":500,"maximum":20000,"default":10000}
                },"required":["id"],"additionalProperties":false},
                "annotations":{"readOnlyHint":true,"openWorldHint":false}
            }),
            tool_schema("page_diagnostics","检查网页响应、可交互元素、人工验证提醒与 AI 活动。需要人工介入时请等待用户处理。",true,false,true),
            json!({
                "name":"page_recover",
                "description":"在当前浏览器会话中重载卡住的网页或恢复上次地址。验证与登录请交由人工处理。",
                "inputSchema":{"type":"object","properties":{
                    "id":{"type":"integer","minimum":1,"maximum":u32::MAX},
                    "targetId":{"type":"string"},"url":{"type":"string"}
                },"required":["id"],"additionalProperties":false},
                "annotations":{"readOnlyHint":false,"openWorldHint":true}
            }),
            json!({
                "name": "page_click",
                "description": "免 Playwright 直控网页：按快照 ref、CSS selector、可见文本或视口坐标点击运行中窗口内的页面元素",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "id": {"type": "integer", "minimum": 1, "maximum": u32::MAX},
                        "targetId":{"type":"string"},
                        "ref":{"type":"string","pattern":"^[A-Za-z0-9_-]{1,16}$"},
                        "refId":{"type":"string","pattern":"^[A-Za-z0-9_-]{1,16}$"},
                        "selector": {"type": "string"},
                        "text": {"type": "string"},
                        "x": {"type": "number"},
                        "y": {"type": "number"}
                    },
                    "required": ["id"],
                    "additionalProperties": false
                },
                "annotations": {"readOnlyHint": false, "openWorldHint": true}
            }),
            json!({
                "name": "page_type",
                "description": "免 Playwright 直控网页：向快照 ref 或 CSS selector 指定的输入框填入文本（兼容 React/Vue，支持清空与回车提交）",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "id": {"type": "integer", "minimum": 1, "maximum": u32::MAX},
                        "targetId":{"type":"string"},
                        "ref":{"type":"string","pattern":"^[A-Za-z0-9_-]{1,16}$"},
                        "refId":{"type":"string","pattern":"^[A-Za-z0-9_-]{1,16}$"},
                        "selector": {"type": "string"},
                        "text": {"type": "string"},
                        "clear": {"type": "boolean"},
                        "pressEnter": {"type": "boolean"}
                    },
                    "required": ["id", "text"],
                    "anyOf":[{"required":["selector"]},{"required":["ref"]},{"required":["refId"]}],
                    "additionalProperties": false
                },
                "annotations": {"readOnlyHint": false, "openWorldHint": true}
            }),
            json!({
                "name": "page_wait",
                "description": "免 Playwright 直控网页：等待指定 CSS selector 或页面文本出现（最长 15 秒）",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "id": {"type": "integer", "minimum": 1, "maximum": u32::MAX},
                        "selector": {"type": "string"},
                        "text": {"type": "string"},
                        "timeoutMs": {"type": "integer", "minimum": 100, "maximum": 15000}
                    },
                    "required": ["id"],
                    "additionalProperties": false
                },
                "annotations": {"readOnlyHint": true, "openWorldHint": false}
            }),
            json!({
                "name": "page_eval_js",
                "description": "免 Playwright 直控网页：在运行中隔离窗口页面上下文执行 JS 表达式并返回 JSON 结果",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "id": {"type": "integer", "minimum": 1, "maximum": u32::MAX},
                        "expression": {"type": "string"}
                    },
                    "required": ["id", "expression"],
                    "additionalProperties": false
                },
                "annotations": {"readOnlyHint": false, "openWorldHint": true}
            }),
            tool_schema(
                "audit_profile_environment",
                "对指定隔离窗口执行 100 分制防关联体检打分（WebRTC/DNS/UA/时区/熵值/运行态实检）",
                true,
                false,
                true,
            ),
            tool_schema(
                "get_profile_network_logs",
                "读取指定运行中窗口 ProxyBridge 捕获的最近 100 条请求、屏蔽与 Mock 日志",
                true,
                false,
                true,
            ),
            tool_schema(
                "list_hibernated_profiles",
                "列出所有已智能休眠的隔离窗口（含冻结标签页数量与释放前内存）",
                false,
                false,
                true,
            ),
            json!({
                "name": "hibernate_profile",
                "description": "立即休眠指定运行中窗口：保存全部标签页并关闭进程释放内存，后续可秒级原样唤醒",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "id": {"type": "integer", "minimum": 1, "maximum": u32::MAX},
                        "reason": {"type": "string"}
                    },
                    "required": ["id"],
                    "additionalProperties": false
                },
                "annotations": {"readOnlyHint": false, "openWorldHint": true}
            }),
            json!({
                "name": "wake_hibernated_profile",
                "description": "秒级唤醒已休眠窗口并自动恢复冻结前打开的全部标签页",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "id": {"type": "integer", "minimum": 1, "maximum": u32::MAX},
                        "mode": {"type": "string", "enum": ["visible", "headless", "stealth"]}
                    },
                    "required": ["id"],
                    "additionalProperties": false
                },
                "annotations": {"readOnlyHint": false, "openWorldHint": true}
            }),
            tool_schema(
                "list_profile_snapshots",
                "列出指定隔离窗口的所有时间机器快照（含 SHA-256 校验与 Cookie/标签数）",
                true,
                false,
                true,
            ),
            json!({
                "name": "create_profile_snapshot",
                "description": "为指定隔离窗口创建带 SHA-256 完整性保护与 DPAPI 代理加密的时间机器快照",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "id": {"type": "integer", "minimum": 1, "maximum": u32::MAX},
                        "label": {"type": "string"}
                    },
                    "required": ["id"],
                    "additionalProperties": false
                },
                "annotations": {"readOnlyHint": false, "openWorldHint": true}
            }),
            tool_schema(
                "list_rpa_macros",
                "列出已保存的全部轻量 RPA 自动化宏脚本",
                false,
                false,
                true,
            ),
            json!({
                "name": "run_rpa_macro",
                "description": "在多个运行中隔离窗口上按交错延迟回放指定 RPA 自动化宏脚本",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "macroId": {"type": "string"},
                        "profileIds": {"type": "array", "items": {"type": "integer", "minimum": 1}},
                        "staggerMs": {"type": "integer", "minimum": 0, "maximum": 10000}
                    },
                    "required": ["macroId", "profileIds"],
                    "additionalProperties": false
                },
                "annotations": {"readOnlyHint": false, "openWorldHint": true}
            }),
            json!({
                "name": "sync_broadcast_action",
                "description": "多窗口群控同步广播（支持 openUrl/click/type/scroll/evalJs，自动叠加拟人随机延迟与像素抖动）",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "profileIds": {"type": "array", "items": {"type": "integer", "minimum": 1}},
                        "action": {"type": "object"},
                        "humanize": {"type": "boolean"}
                    },
                    "required": ["profileIds", "action"],
                    "additionalProperties": false
                },
                "annotations": {"readOnlyHint": false, "openWorldHint": true}
            }),
            tool_schema(
                "audit_all_profiles_summary",
                "一键汇总全库所有隔离窗口的 100 分制防关联健康评分、等级分布与待修复项数量",
                false,
                false,
                true,
            ),
            tool_schema(
                "fix_all_profiles_environment",
                "全库防关联一键自动修复（先自动为待修窗口创建安全快照，再统一消除全部可修指纹冲突）",
                false,
                false,
                false,
            ),
            tool_schema(
                "hibernate_all_running_profiles",
                "一键休眠当前全部运行中的隔离窗口，保存全部标签页并瞬间释放 100% 浏览器内存",
                false,
                false,
                false,
            ),
            json!({
                "name": "align_profile_geo",
                "description": "按绑定代理出口同步窗口地区设置，修改前创建快照。默认仅使用近期测速缓存，明确允许后才通过代理联网探测。",
                "inputSchema": { "type":"object", "properties": {
                    "id":{"type":"integer","minimum":1,"maximum":u32::MAX},
                    "probeIfMissing":{"type":"boolean","default":false}
                }, "required":["id"], "additionalProperties":false },
                "annotations":{"readOnlyHint":false,"openWorldHint":true}
            }),
            json!({
                "name": "freeze_inactive_tabs",
                "description": "通过 Chromium 冻结后台标签，保留指定或首个普通标签",
                "inputSchema": { "type":"object", "properties": {
                    "id":{"type":"integer","minimum":1,"maximum":u32::MAX},
                    "keepTargetId":{"type":"string"}
                }, "required":["id"], "additionalProperties":false },
                "annotations":{"readOnlyHint":false,"openWorldHint":false}
            }),
            tool_schema("scan_browser_caches","统计已停止窗口可清理的缓存",false,false,true),
            json!({
                "name":"clean_browser_caches",
                "description":"按白名单清理已停止窗口的磁盘缓存，可指定窗口，保留登录数据和 GPU 着色器",
                "inputSchema":{"type":"object","properties":{
                    "profileId":{"type":"integer","minimum":1,"maximum":u32::MAX}
                },"additionalProperties":false},
                "annotations":{"readOnlyHint":false,"destructiveHint":true,"openWorldHint":false}
            }),
            json!({
                "name": "optimize_browser_memory",
                "description": "活体一键内存瘦身（不关标签、不掉登录）：冻结后台标签 + V8/Blink 深度 GC + 管理器工作集回收 + 后台 EcoQoS 调度",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "profileId": {"type": "integer", "minimum": 1, "maximum": u32::MAX},
                        "includeManager": {"type": "boolean"}
                    },
                    "additionalProperties": false
                },
                "annotations": {"readOnlyHint": false, "openWorldHint": false}
            }),
        ]);
    }
    tools
}

fn call_tool(dir: &Path, params: &Value) -> Result<Value, &'static str> {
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

fn serve_mcp(dir: &Path) -> io::Result<()> {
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

fn default_data_dir() -> Option<PathBuf> {
    std::env::var_os("LUMA_DATA_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("LumaBrowse-v2"))
        })
}

fn main() {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_initialize_and_offline_tools() {
        let dir = std::env::temp_dir().join(format!("luma-v2-ctl-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("public_snapshot.json"),
            json!({
                "version": "2.0.0",
                "apiEnabled": true,
                "windows": [{"id": 1, "name": "主店", "runtime": "chromium"}],
                "projects": [{"name": "", "label": "默认项目", "count": 1}],
                "projectLayouts": {}
            })
            .to_string(),
        )
        .unwrap();
        let init = handle_rpc(&dir, json!({"jsonrpc":"2.0","id":1,"method":"initialize"})).unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], "lumabrowse");
        let list = handle_rpc(&dir, json!({"jsonrpc":"2.0","id":2,"method":"tools/list"})).unwrap();
        assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 4);
        let got = handle_rpc(
            &dir,
            json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"get_profile","arguments":{"id":1}}}),
        )
        .unwrap();
        assert_eq!(got["result"]["isError"], false);
        assert!(
            got["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("主店")
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
