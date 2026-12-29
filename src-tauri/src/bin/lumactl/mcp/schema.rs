//! Tool descriptors in the original discovery order. Live tools require a healthy manager.
use crate::client::Control;
use serde_json::{Value, json};
use std::path::Path;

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

pub(super) fn list_tools(dir: &Path) -> Vec<Value> {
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
