# LumaBrowse × PocketChat 双端互联与开源拼装总契约（`SYNC_PROTOCOL_V2.md`）

- **协议版本**：`LumaPocket Sync v2.0`（正式总契约 · 唯一权威基准）
- **总控指挥窗口**：`ccc9def1-b364-473b-b253-dd7da21eb123`（负责协议治理、双端派单、联调验收与发版放行）
- **双端执行窗口与基线**：
  - **电脑端（主机总库）**：`LumaBrowse`（Windows 11，Tauri v2 + Rust 2024 + React 19 + Base UI + Tailwind v4，开源许可 **MIT**，基线 **`v3.1.0`**）
    - 仓库：`<WORKSPACE>\LumaBrowse-v2`
    - 负责窗口：`d06f91b7-8b1e-4005-ba3f-7432a7f9ce5c`
  - **手机端（随身工作台）**：`PocketChat / 元婴期院士`（Android minSdk 31，Kotlin Compose + Glasmio + Chromium 158 Cefrium + Go Mihomo v1.19.31 + Rust Core 2.0 + `.pcplugin` Bento 工作台，开源许可 **GPL-3.0**，基线 **`v4.4.0 / v4.4.1`**）
    - 仓库：`<WORKSPACE>\PocketChat`
    - 负责窗口：`f711d3ce-b55f-4b07-81c4-5b090791a682`（主力开发：`161b4efc-f3ff-4506-abde-d59625c85901`）

---

## 0. 最高原则与不可突破红线

1. **绝不从零造重型轮子（站在开源巨人肩膀上）**：
   - 网络发现、公钥直连、NAT 穿透、加密信道与大文件断点续传 → **`n0-computer/iroh`**（MIT / Apache-2.0）。
   - 离线跨端加密包 → **`age`**（`age-encryption.org/v1`，MIT / Apache-2.0）。
   - 异地零知识云备份（WebDAV / S3 / R2）→ **`CloudSyncClient`**（reqwest + Schannel）。
   - 手机远控电脑真画面 → **`Apollo`（Sunshine 虚拟屏增强版）+ `Artemis / Moonlight`**（GPL-3.0，**外置伴侣联动**）。
   - 电脑反控手机画面 → **`scrcpy`**（Apache-2.0，**外置按需伴侣**）。
2. **许可证绝对洁净（License Hygiene）**：
   - `LumaBrowse`（MIT）源码内 **只允许直接链接 MIT / Apache-2.0 / BSD 依赖**（`iroh`, `iroh-blobs`, `age`）。
   - 所有 GPL / AGPL 工具（`Apollo`, `Mihomo` Windows 伴侣等）一律与现有 `yt-dlp.exe` / `FFmpeg` 一样，采用 **外部独立进程检测/唤起** 模式，绝不静态链接或拷贝源码进 `LumaBrowse`。
3. **双端既有架构零退化**：
   - **PocketChat 绝对红线**：
     - **原有 8 个本机浏览器环境（`slot 0..7`、`ProfileCatalog`、`ProfileActivity1..7`、`BrowserActivity$Profile1..7`）100% 保留原样不动！**
     - **严禁修改 `libpocket_core.so` 与 `rust-core-checksums.json`（23/23 Direct JNI 契约锁定）**；
     - 保持底部悬浮 Dock（5+1）结构不变、保持「✨ 工作台」默认 0 预装（新增互联/遥控小组件以官方 `.pcplugin` 形式按需安装）、严格通过 **16 KiB ELF 对齐**、**Release Lint 0/0** 与 **Android 15 `W^X`** 门禁。
   - **LumaBrowse 绝对红线**：
     - 严禁把现有 `127.0.0.1:17890` Control API 改为 `0.0.0.0` 对外暴露；
     - 保持 0 AntD、Win11 `Mica Alt` 三主题、千窗虚拟滚动（>150 FPS）、Windows DPAPI 磁盘零明文、5 大风控站全过与 `Observed foreground activations: 0` 静默测试纪律。

---

## 1. 整体开源拼装架构图

```mermaid
flowchart TB
    subgraph PC["LumaBrowse v3.2+ (Windows 11 · MIT)"]
        PC_Browser["浏览器空间 (3000 窗口 + 侧栏「手机互联」+ Ctrl+K 聚合手机标签)"]
        PC_Bento["工作台空间 (Bento「手机互联」砖块 + 传输队列远程代下 + 便签/网盘收藏同步)"]
        PC_Link["Device Link 引擎 (Rust: iroh 1.7 + iroh-blobs + age + reqwest)"]
        PC_Proxy["ProxyBridge (支持经 Iroh 加密流为手机互通浏览器提供同 IP 出口)"]
        PC_Comp["外置开源伴侣 (Apollo 虚拟屏串流 · scrcpy 电脑控手机)"]
    end

    subgraph Transport["统一端到端加密通道 (Iroh QUIC + TLS 1.3 + Ed25519 NodeId)"]
        LAN["局域网直连 (mDNS 本地发现 · 毫秒级)"]
        WAN["外网自动 NAT 打洞 + 中继兜底 (出门 5G 照常连回家)"]
        OFF["离线兜底: .lpenv (标准 age 加密) / 可选 CloudSyncClient WebDAV·S3"]
    end

    subgraph Phone["PocketChat v4.5+ (Android · GPL-3.0)"]
        PH_Local["「本机环境」栏 (原 slot 0..7 · 100% 保留不动)"]
        PH_Synced["新增「电脑互通」栏 (独立 SyncedEnvironmentCatalog + 动态 CefriumProfile · 不限 8 个)"]
        PH_Bento["「✨ 工作台」按需 .pcplugin (电脑遥控 · 远程代下 · 隔空快传 · 便签/收藏同步)"]
        PH_Link["Device Link 引擎 (computer.iroh:iroh-android:2.0.0 + age / QrScanActivity)"]
        PH_Comp["外置伴侣联动 (Intent 一键唤起 Artemis / Moonlight 进入 Apollo 虚拟屏)"]
    end

    PC_Browser & PC_Bento --> PC_Link
    PC_Link <--> LAN & WAN & OFF
    LAN & WAN & OFF <--> PH_Link
    PH_Link --> PH_Synced & PH_Bento
    PC_Proxy -.->|"ALPN: /lumapocket/proxy/1 (100% 同出口 IP)"| PH_Synced
    PC_Comp -.->|"Apollo 凭证同步 + Intent 联动"| PH_Comp
```

---

## 2. 核心产品设计：手机「保留原窗口 + 新增电脑互通栏」

### 2.1 手机端「环境」页双栏结构（零破坏原 8 槽位）

- **UI 落点**：在 `HomeWorkbenchScreen.kt` 顶部标题下方增加极简双分段控制器（与现有 `CardModeToggle` 同源视觉）：
  - **`本机环境`**（默认选中）：完整保留现有 8 个槽位（`slot 0..7`）、原有分组/筛选/收藏/简洁详细切换，**零行为变化**。
  - **`电脑互通`**（未配对时显示清爽引导卡 + 「扫码连接电脑」主按钮；配对后显示电脑名称、在线/外网打洞/离线状态胶囊、一键同步按钮、以及从电脑同步过来的环境列表）。
- **底层隔离机制（动态突破 8 槽位限制）**：
  - 复用已核实的 Cefrium 能力：PocketChat 的 Chromium 158（`CefriumProfile.get(name)`）按目录隔离浏览器数据。
  - 新增完全独立的持久化与运行时层（不碰 `environment-catalog.db` 和 `Profiles.MAX = 8`）：
    - 数据库：`synced-environments.db`（`SyncedEnvironmentCatalog`，以 `syncUuid: String` 为主键，支持 1..100+ 个电脑同步环境，按需 LRU 清理本地未置顶缓存）。
    - 独立浏览器页：`SyncedBrowserActivity`（独立 `taskAffinity="local.pocketchat.pcbrowser"`，复用现有夸克级 `BrowserChromeCompose`、地址栏、标签墙、自定义网页工具与 1Password 式大字 2FA 快填卡）。
    - 独立目录隔离：`CefriumProfile.get("profile-pc-" + syncUuid)`，磁盘位于 `noBackupFilesDir/cefrium-browser/profile-pc-<syncUuid>`；删除/解除同步时仅清理 `profile-pc-<syncUuid>`，绝不触碰 `profile-env-*`。
    - 独立网络出口（双模自动切换）：
      1. **同 IP 隧道模式（默认 · 电脑在线时）**：手机 `CefriumProxyRelay` 将出站流量经 Iroh 专线流（ALPN `/lumapocket/proxy/1`）直连电脑 `LumaBrowse` 对应 `syncUuid` 的 `ProxyBridge` —— **电脑配什么住宅代理/系统代理，手机 100% 复用同一出口 IP**。
      2. **随身离线模式（电脑离线或用户手动切换）**：自动回退为随环境同步下来的加密 `HTTP/SOCKS5` 代理，或允许用户在「电脑互通」环境网络菜单一键临时借用手机本机 `Mihomo`（`4.3.2` FlClash 节点选择器）。

### 2.2 电脑端同步控制与防撞号接力（LumaBrowse）

- **主键引入**：在 `Profile` 结构体（`src-tauri/src/core/model.rs`）增加持久化字段：
  - `sync_uuid: String`（UUIDv4，旧环境启动迁移时懒补全，稳定永不变）
  - `sync_to_phone: bool`（是否同步到手机「电脑互通」栏，默认 `false`）
  - `sync_revision: u64`（每次可同步字段或 Cookie 变更单调递增）
  - `mobile_fingerprint: Option<serde_json::Value>`（原样透传保存手机端移动指纹画像，绝不与桌面 46 项 `fingerprint` 混写）
- **防撞号接力机制（Handoff Lease）**：
  - 手机点开「电脑互通」栏某环境时，先查电脑是否正在运行该窗口：
    - 若电脑运行中，弹窗提供一步选择：**「从电脑接力（拉取实时 CDP Cookie + 当前打开标签，并自动关闭电脑该窗）」** 或 **「仅镜像只读打开（提示同 Cookie 撞号风险）」**。
  - 电脑点开标记为 `handed_off`（最近由手机打开）的窗口时，顶部弹出非阻塞提示条：**「该环境刚在手机端使用，点击立即拉取手机最新 Cookie 与标签后再打开」**。
- **UI 极简落点（严格守护 `v3.1.0` 9/10 UI）**：
  - 侧栏 `系统与工具` 组新增 **「手机互联」**（连上显示绿点 + 设备名；点击进入互联中心，显示配对二维码、设备信任列表、一键勾选同步窗口、伴侣远控状态）。
  - `WindowsPage` 主表**不增加默认列**；已勾选同步的窗口在名称旁仅显示轻量手机小标；右键菜单与 `ProfileDetailDrawer` 新增 **「同步到手机 / 接力到手机」**。
  - `Ctrl+K` Raycast 面板直接聚合手机「电脑互通浏览器」当前打开的标签，回车一键在电脑对应窗口打开。
  - `DataPage → 备份与迁移` 标签页新增 **跨端加密包（`.lpenv` · 标准 `age` 格式）** 导出/导入与 Diff 预览。

---

## 3. 统一网络与线缆协议规范（`Iroh` + `age`）

### 3.1 依赖锁定与互操作硬校验（Phase 1 第一个必须跑通的 Spike）

| 端 | 核心依赖 | 版本（2026-12-25 实测已存在） | 注意事项 |
| :--- | :--- | :--- | :--- |
| 电脑 Rust | `iroh` | `1.7.0`（或与 `iroh-android:2.0.0` 实测线协议一致的 `1.x`） | 纯 Rust，兼容 `x86_64-pc-windows-gnu` |
| 电脑 Rust | `iroh-blobs` | `0.105.0`（对应 `iroh` 版本） | 用于大文件/视频/安装包 BLAKE3 断点续传 |
| 电脑 Rust | `age` | `0.13.0` | MIT/Apache-2.0，用于 `.lpenv` 离线加密包 |
| 电脑 Rust | CloudSyncClient | reqwest + Schannel、sha2、age | WebDAV / S3 / R2 加密备份 |
| 手机 Android | `computer.iroh:iroh-android` | `2.0.0`（Maven Central 已有正式 AAR） | **必须首先验证**：① 16 KiB ELF 对齐；② `arm64-v8a` & `x86_64` ABI 齐全；③ 与电脑 Rust `iroh` 真实互通握手。若 `iroh-android:2.0.0` 不满足 16 KiB 或线协议版本不匹配，立即改用主机已装的 `aarch64-linux-android` + `x86_64-linux-android` 工具链编出独立薄壳 `liblumapocket_link.so`（带 `-Wl,-z,max-page-size=16384`，不动 `libpocket_core.so`）！ |

> [!CAUTION]
> **强制先跑“双端互通最小探针（Wire Smoke Test）”**
> 两边开始写大规模 UI 之前，必须先验证「Windows Rust `iroh` 进程 ↔ Android `iroh` 进程」在局域网直连和 relay 路径下能成功交换一条双向 RPC 消息。任何一方发现版本不兼容，立刻通过 `send_message` 上报总控协调锁定完全一致的 `iroh` 主次版本。

### 3.2 ALPN 协议路由表（单 Iroh Endpoint 复用全部能力）

所有互联流量共享每个设备唯一持久化的 Ed25519 `SecretKey`（电脑用 Windows DPAPI 加密存盘，手机用 `SecretStore` 加密存盘），通过 ALPN 严格隔离业务通道：

| ALPN 标识 | 所属阶段 | 协议语义 | 安全门禁 |
| :--- | :---: | :--- | :--- |
| `/lumapocket/pair/1` | Phase 1 | 首次扫码配对握手（校验 5 分钟有效一次性 `code` + 电脑端弹窗人工确认，加入信任公钥白名单） | 未配对设备**仅允许**访问此 ALPN，其它全部 ALPN 直接在 accept 阶段按 `remote_node_id` 拒绝！ |
| `/lumapocket/rpc/1` | Phase 1 | 长度前缀 UTF-8 JSON-RPC 2.0（环境同步、接力、Cookie/2FA 增量、便签/网盘收藏、远程代下、轻遥控、事件订阅） | 强制校验 `remote_node_id ∈ TrustedPeers`，单帧上限 `8 MiB` |
| `/lumapocket/proxy/1` | Phase 1 | 经 Iroh QUIC 双向流转发手机「电脑互通浏览器」的出站连接至电脑指定 `syncUuid` 的 `ProxyBridge` | 帧头携带 `{ "syncUuid", "host", "port" }`；仅允许访问已绑定且用户授权隧道的环境，拒绝内网回环探测（SSRF 防护） |
| `/iroh-bytes/4`（`iroh-blobs` 标准 ALPN） | Phase 2 | 手机下载中心 ↔ 电脑传输队列大文件快传、远程代下成品拉回、大体积离线包传输 | BLAKE3 内容寻址 + 断点续传；仅信任对端且需经 `/lumapocket/rpc/1` 发放一次性下载票据（Ticket） |

### 3.3 首次扫码配对二维码格式（直接复用 PocketChat `QrScanActivity`）

```text
lumapocket://pair/v2?node=<IrohNodeIdBase32>&code=<32字符一次性CSPRNG配对码>&relay=<UrlEncodedRelayUrl>&addrs=<逗号分隔局域网IP:Port提示>&name=<UrlEncoded主机名>&exp=<UnixSec>
```
- PocketChat 现有 `QrScanActivity.java` 扫到 `lumapocket://pair/v2` 前缀后，直接拉起配对确认弹窗，连接目标 `node`，经 `/lumapocket/pair/1` 提交一次性 `code` 与手机设备名；电脑端弹窗确认后双方落盘永久信任公钥。

---

## 4. 全量 JSON-RPC 接口与数据结构规范（`/lumapocket/rpc/1`）

### 4.1 帧封装
- 每个 QUIC 双向流承载 1 次 Request/Response（或多帧 Event 推送）：`[u32 BE length][UTF-8 JSON]`。
- Request：`{ "id": "req-1", "method": "<method>", "params": { ... } }`
- Response：`{ "id": "req-1", "ok": true, "result": { ... } }` 或 `{ "id": "req-1", "ok": false, "error": { "code": "...", "message": "..." } }`

### 4.2 标准化环境载荷（`SyncedEnvPayload` — 线上 RPC 与离线 `.lpenv` 共用！）

```json
{
  "schema": "lumapocket.env.v2",
  "syncUuid": "550e8400-e29b-41d4-a716-446655440000",
  "revision": 14,
  "updatedAtMs": 1798200000000,
  "identity": {
    "name": "美区运营主力-01",
    "group": "跨境主力",
    "note": "静态 US 住宅代理",
    "tags": ["US", "核心"],
    "color": 1,
    "favorite": true,
    "homeUrl": "https://example.com",
    "startupPages": ["https://example.com/dashboard"],
    "restoreTabs": true,
    "pageZoomPercent": 100
  },
  "fingerprints": {
    "sharedPolicy": {
      "timezoneMode": "custom",
      "timezone": "America/New_York",
      "languageMode": "custom",
      "languages": ["en-US", "en"],
      "geolocationMode": "prompt",
      "geo": { "latitude": 40.7128, "longitude": -74.006, "accuracy": 35 },
      "webrtcPolicy": "disabled",
      "doNotTrack": "default",
      "protections": { "canvas": true, "webgl": true, "audio": true, "clientRects": true }
    },
    "desktop": { "...": "LumaBrowse 46项 FingerprintConfig (手机端只原样透传，绝不覆盖/修改)" },
    "mobile": { "...": "PocketChat ChromiumFingerprintSpec (电脑端只原样透传，绝不覆盖/修改)" }
  },
  "cookies": [
    {
      "name": "session_id",
      "value": "...",
      "domain": "example.com",
      "hostOnly": false,
      "path": "/",
      "expires": 1829705980.0,
      "httpOnly": true,
      "secure": true,
      "sameSite": "lax"
    }
  ],
  "vault": [
    {
      "id": "b1c2d3e4-0001-4000-8000-000000000001",
      "title": "Example",
      "url": "https://example.com/login",
      "domain": "example.com",
      "username": "ops01@example.com",
      "password": "...",
      "totpSecret": "JBSWY3DPEHPK3PXP",
      "note": "主账号",
      "updatedAtMs": 1798199000000,
      "deleted": false
    }
  ],
  "bookmarks": [{ "title": "后台", "url": "https://example.com/dashboard" }],
  "network": {
    "preferPcTunnel": true,
    "fallbackMode": "standard",
    "standard": { "scheme": "socks5", "host": "203.0.113.10", "port": 1080, "username": "u", "password": "p" },
    "mihomo": null,
    "geoHint": { "countryCode": "US", "city": "New York", "timezone": "America/New_York", "lastExitIp": "203.0.113.10" }
  },
  "tabs": {
    "activeIndex": 0,
    "urls": ["https://example.com/dashboard"]
  }
}
```

**关键数据归一化硬规则（双端必须严格一致）**：
- **Cookie**：`sameSite` 统一小写 `lax | strict | none | unspecified`；`sameSite == "none"` 强制 `secure = true`；`hostOnly == true` 禁止前导 `.`；唯一键 `(name, cleanDomain.toLowerCase(), hostOnly, path)`；单环境上限 `2000` 条。
- **账号与 2FA**：`totpSecret` 统一提取并规范为大写无空格 Base32；冲突时**绝不静默丢密码**，保留新时间戳条目并把旧版本另存为 `（冲突副本）`；支持 `deleted: true` 墓碑防复活。
- **离线文件 `.lpenv`**：将 `{ "schema": "lumapocket.bundle.v2", "exportedAtMs": ..., "environments": [SyncedEnvPayload...] }` 经 gzip 压缩后，直接用标准 **`age`** 格式加密（支持口令 scrypt 或对端 X25519 公钥），无需自造加密头！

### 4.3 RPC 方法全表（分阶段启用）

| 阶段 | RPC Method | 方向 | 说明 |
| :---: | :--- | :---: | :--- |
| **P1** | `device.info` | 双向 | 返回设备名、App 版本、能力位图（`synced_browser`, `proxy_tunnel`, `vault_sync`, `remote_download`, `file_transfer`, `bento_sync`, `apollo_companion`, `scrcpy_companion`） |
| **P1** | `env.list` | 双向 | 列出已标记 `syncToPhone` 的电脑环境摘要（含 `syncUuid`, `revision`, `running`, `name`, `group`, `color`, `geoHint`, `activeUrls`） |
| **P1** | `env.pull` | 双向 | 按 `syncUuid` 与勾选模块（`cookies`/`vault`/`bookmarks`/`network`/`tabs`）拉取完整 `SyncedEnvPayload` |
| **P1** | `env.push` | 双向 | 推回最新 `SyncedEnvPayload`（带 `handoff: bool` 标记；返回合并 Diff 摘要，保留冲突副本） |
| **P1** | `env.handoff_acquire` | 双向 | 接力前通知对端暂停/关闭对应窗口并导出最新实时 CDP Cookie + 打开标签，防双端撞号 |
| **P1** | `vault.sync` | 双向 | 平台账号与 2FA 增量双向同步（支持全库同步，不仅限于已同步浏览器环境） |
| **P2** | `download.submit` | 手机 → 电脑 | 远程代下：提交 `{ kind: "video" | "cloud", rawText, syncUuid?, quality?, autoPullBack }`，直接入队 LumaBrowse `TransferQueue` |
| **P2** | `download.status` | 手机 → 电脑 | 查询电脑统一传输队列实时进度、速度、完成态与可拉回文件的 `iroh-blobs` Ticket |
| **P2** | `file.offer` | 双向 | 隔空快传：携带 `{ fileName, sizeBytes, mime, targetScope: "workbench" | syncUuid, blobTicket }`，对方确认或自动接收后经 `iroh-blobs` 断点续传落盘 |
| **P2** | `workbench.sync` | 双向 | Bento 工作台同步：桌面便签/待办（`StickyNote ↔ Memo`）、网盘收藏夹（`CloudBookmark`）、自定义网址工具卡（`web-tool`） |
| **P2** | `inbox.send` | 双向 | 剪贴板雷达 & 防串号定向投送：`{ scope: "clipboard" | syncUuid, kind: "url" | "text" | "totp", content, title }` |
| **P3** | `pc.control` | 手机 → 电脑 | 轻量无画面遥控：直接调用 AppState（状态、开关窗口、热切代理、窗口排布） |
| **P3** | `companion.apollo_info` | 手机 → 电脑 | 获取电脑 Apollo（Sunshine 虚拟屏）在线状态、局域网/直连地址、端口与配对引导状态，手机一键唤起 Artemis/Moonlight |
| **P3** | `events.subscribe` | 双向长流 | 实时推送事件（环境变更、接力提醒、远程代下完成、新隔空文件、定向链接到达） |

---

## 5. 外置开源伴侣联动规范（Phase 3 · 零造轮子、零许可污染）

### 5.1 手机远控电脑桌面：`Apollo`（Windows）+ `Artemis / Moonlight`（Android）
- **电脑端 `LumaBrowse`**（MIT 洁净）：
  - 在「手机互联」设置与工作台新增 **「桌面远控伴侣（Apollo）」** 卡片（完全复用 `yt-dlp / FFmpeg` 外置工具的检测交互范式）：
  - 自动探测本机是否已安装/运行 Apollo（默认配置与状态端口探测），未装时提供官方 GitHub Release 直达链接与一键配置指引（推荐启用 SudoVDA 自动按手机分辨率建虚拟屏）。
  - 经 Iroh RPC `companion.apollo_info` 安全告知手机当前可达地址（支持局域网 IP + 经 Iroh/局域网端口映射信息）与配置好的应用入口（如“完整虚拟桌面”、“仅 LumaBrowse 窗口”）。
- **手机端 `PocketChat`**（GPL-3.0）：
  - 在「✨ 工作台」组件市场新增官方轻量 `.pcplugin`：**「电脑桌面远控」**（默认 0 预装，用户按需安装到 Bento 画布）：
  - 顶部区域显示电脑运行中窗口速控（无画面极速遥控，直调 `pc.control`）；
  - 主按钮 **「连接虚拟桌面（Artemis / Moonlight）」**：检测手机是否安装 `Artemis` / `Moonlight`（包名自动探测），已装直接通过 Android Intent 拉起连接；未装弹出清爽引导直达官方开源下载页。

### 5.2 电脑反控手机：`scrcpy`（Apache-2.0）
- **电脑端 `LumaBrowse`**：
  - 工作台「手机互联」砖块提供可选 **「投屏控制手机（scrcpy）」** 按钮：像 `yt-dlp.exe` 一样支持一键从官方 GitHub Release 下载/检测 `scrcpy.exe` + `adb.exe`，自动发现 USB 或无线调试设备并 `CREATE_NO_WINDOW` 启动，直接键鼠控 OPPO 手机。

### 5.3 电脑控制与活动记录

仅已配对节点能调用 `/lumapocket/rpc/1`。电脑直接操作 AppState，控制 API 仍仅监听回环。`pc.control` 接收以下参数。

| action | 参数及行为 |
| --- | --- |
| status | 列出非归档且未删除的环境。proxySummary 仅含协议、主机和端口，直连返回 direct。activeUrl 仅返回 HTTP(S) 来源，去掉路径、凭据、查询与片段。 |
| open_profile / close_profile | 优先按非空 syncUuid 解析，否则读取正整数 profileId。 |
| close_all | 返回 closedCount。 |
| hot_swap_proxy | 目标环境须已运行并启用代理桥。传入 proxy，空字符串恢复直连。 |
| arrange_windows | layout 支持 grid、tile、vertical、cascade，默认 grid。 |

未知操作返回 invalid_action。活动记录仅保留最近 12 条操作、时间和固定文案。联调用 `live_luma_rpc_bridge --mock-apollo` 可模拟 Apollo 运行状态。正常探测结果只表示本机端口可连接，手机仍需完成独立配对。

### 5.4 异地零知识云同步（默认关闭）

桌面端手动将已开启手机同步的环境及工作台合并打包。WebDAV 支持 Basic 和 Bearer，S3 支持路径式与虚拟主机式访问并按 SigV4 签名，R2 可使用区域 auto。外部服务使用 HTTPS 与系统代理，本机测试允许 HTTP 回环。密钥和口令用 Windows DPAPI 加密保存，更换服务地址后需重新输入访问密钥。请另行保管 age 口令。

默认目录为 `lumapocket-sync/`。v3.6.2 写入 `lumapocket.cloud.v2`。对象代次为 10 至 16 位毫秒时间戳、连字符和 8 位小写十六进制随机数。上传先写 `snapshots/<generation>.lpenv`，回读核对长度及 SHA-256，再写并回读 `manifests/<generation>.json`，最后发布同内容的 `manifest.json`。首次创建要求 `If-None-Match: *`，有强 ETag 时用 `If-Match`。发生 412 冲突时重新预览。无强 ETag 的存储只能在提交前后复读检测并发变更，无法保证原子比较交换。桌面端保留全部历史对象，需留意存储空间。

公开清单包含代次、设备标识、时间、数量摘要、路径、长度及密文摘要（`sha256` 和 `snapshotSha256`）。`previousGeneration`、`previousSnapshotPath`、`previousSha256` 和 `previousSizeBytes` 指向上一份可验证快照。读取 v1 或无 schema 的旧清单时仍使用 `vault-snapshot.lpenv`。当前密文无法获取或校验失败时可预览上一份，须经用户确认才恢复。旧版只识别 v1 的客户端需要升级才能读取 v2。

云端和离线包均使用 age v1 加密的 gzip 流，内容为 `lumapocket.bundle.v2`。导入和导出限制按字节计算，UTF-8 JSON 和 gzip 分别不超过 32 MiB，最终密文或 ASCII Armor 不超过 48 MiB。环境内账号和 2FA 通过 `environments[].vault` 交换。顶层工作台及全局账号为可选项。

确认时核对预览过的指针及所选密文摘要。桌面在副本中合并并保留已有指纹，先记录文件恢复日志，再把环境库和提交状态写入同一 redb 事务。结果包含 `restoreId` 和 `status`。本地提交成功为 `Committed`，浏览器暂未确认的为 `Partial`，加密 Cookie 队列等待重试。回滚完成为 `RolledBack`，尚需重启恢复为 `RetryRequired`。

---

## 6. 分阶段实施排期与总控验收硬门禁

> 每阶段双端并行开发完成后，均由**总控窗口（`ccc9def1`）执行跨端真机/实测联调验收 + 独立视觉盲审**，通过后同步放行双方版本发布！

| 阶段 | 电脑端版本 | 手机端版本 | 必达交付物 | 总控硬验收门禁（缺一不可） |
| :--- | :--- | :--- | :--- | :--- |
| **Phase 1：骨架 + 电脑互通浏览器 + 2FA 同步** | **`LumaBrowse v3.2.0`** | **`PocketChat v4.5.0`** | 1. 双端 `Iroh` 节点 + `QrScanActivity` 扫码永久公钥配对（LAN 直连 + WAN 打洞）<br>2. 手机「环境」页上线 **「本机环境｜电脑互通」** 双栏（原 8 槽位零改动，新栏动态 `CefriumProfile` 不限数量）<br>3. 电脑侧栏「手机互联」中心 + 勾选同步 + 防撞号接力（Cookie/书签/标签/账号2FA）<br>4. 经 Iroh `/lumapocket/proxy/1` 复用电脑 `ProxyBridge` 实现双端 100% 同出口 IP<br>5. 标准 `age` 离线 `.lpenv` 双端无损互导 | • 实跑 **Windows ↔ Android 真实 Iroh 握手 + RPC 闭环测试**<br>• 电脑导出含 Cookie+2FA+代理的 `.lpenv` → 手机导入成功且原 8 槽位零受影响；回传后电脑 46 项指纹 0 字节改动<br>• 同 Wi-Fi 下手机「电脑互通浏览器」经 Iroh 走电脑代理出口 IP 验证 100% 一致<br>• 双方原有全部门禁 100% 绿灯（LumaBrowse 41+ 单测/0 AntD/0 抢焦点；PocketChat 16 KiB/Release Lint 0/0/23/23 JNI 未改动/模拟器实拍盲审 PASS） |
| **Phase 2：工作台大互通（代下 / 快传 / Bento）** | **`LumaBrowse v3.3.0`** | **`PocketChat v4.6.0`** | 1. 手机剪贴板雷达 & 插件一键 **「交给电脑高速代下」**（接入电脑 `yt-dlp` / 17 家网盘队列 + 手机实时看进度）<br>2. 基于 `iroh-blobs` 的 **下载中心 ↔ 电脑传输队列双向隔空快传**（断点续传 + BLAKE3 校验 + 支持按环境隔离）<br>3. Bento **便签待办 / 网盘收藏夹 / 自定义工具卡** 双向同步<br>4. 剪贴板雷达 & 夸克地址栏跨端链接胶囊 + 防串号环境定向投送<br>5. 电脑 `Ctrl+K` 聚合手机「电脑互通浏览器」实时标签 | • 手机下发一条真实链接到电脑下载完成后，经 `iroh-blobs` 拉回手机下载中心，SHA-256 100% 一致<br>• 手机与电脑便签、网盘收藏双向同步冲突不丢数据<br>• 定向投送链接至某 `syncUuid` 时不写入系统全局剪贴板 |
| **Phase 3：远控伴侣联动 + 零知识云备份** | **`LumaBrowse v3.4.0`** | **`PocketChat v4.7.0`** | 1. `Apollo + Artemis/Moonlight` 伴侣检测、配置引导与手机 Bento `.pcplugin` 一键唤起 + 无画面轻量遥控（直调 AppState）<br>2. `LumaBrowse` 工作台接入 `scrcpy`（Apache-2.0）一键投屏控手机<br>3. `CloudSyncClient` + `age` 零知识 WebDAV/S3 异地同步（可选开关） | • LumaBrowse 依赖审计 0 GPL/AGPL 源码静态引入<br>• 手机 Bento 遥控卡片实时列/停电脑窗口实测通过<br>• Apollo / scrcpy 伴侣探测与唤起路径实测验证 + 盲审 0 P0 / 0 P1 |

## 7. Phase 4 · 实时互联、云备份与 AI 额度

本节对应 [LumaBrowse v3.5.0](releases/v3.5.0.md) 与 [PocketChat v4.8.0-chromium](https://github.com/Ararataki-number-one/yuanying-chat/releases/tag/v4.8.0-chromium)。升级后两端自动备份仍默认关闭。确认云端恢复时，无论是否勾选单独环境，顶层全局账号和删除标记都会合并。请在操作前核对预览。

### 7.1 可信事件流

两端通过 `device.info` 的 `capabilities` 与 `capabilityMap` 声明 `events_stream` 和 `ai_quota_radar`。ALPN `/lumapocket/events/1` 使用已有 Iroh 身份和受信设备表。未配对的连接会收到 403。取消信任后，已有订阅也不能再读取下一条事件。

帧格式为四字节大端长度和 UTF-8 JSON。每个方向各建立一条订阅流，握手和确认示例如下。

```json
{"type":"hello","deviceName":"PocketChat Android","sinceMs":0,"topics":["transfer","workbench","inbox","pc_control","ai_quota","env"]}
{"ok":true,"serverNowMs":1798270000000,"heartbeatSec":25}
{"eventId":"cb69ba78-272c-4e4c-873f-eea10718e281","topic":"ping","kind":"heartbeat","tsMs":1798270025000,"payload":{}}
```

- 每 25 秒推送心跳。客户端断开后按指数退避重连，用 `sinceMs` 补拉近期事件，按 `eventId` 去重。桌面端只保留最近 256 条非进度事件，最长回放 29 分钟。重启后应通过 RPC 获取当前状态。
- `download.submit` 保存 `autoPullBack` 和通过 Iroh 鉴别的提交设备。完成后仅该设备能收到 `transfer/download_completed`，载荷包含 `taskId`、`title`、`fileName`、`sizeBytes`、`blobTicketId`、`sha256`、`syncUuid`、`autoPullBack`。手机按任务 ID 去重后使用现有 Blob 通道获取文件并校验 SHA-256。其他配对设备不能通过 `download.status` 为该任务重新获取票据。
- 环境、工作台、收件箱、窗口状态和 AI 额度变化均发送小型通知。收件箱事件不携带正文、验证码或剪贴板内容。状态读取不会触发额度更新。
- `companion.apollo_info` 保留 `hostAddresses`，增加 `networkEndpoints`。每项有 `address`、`kind`、`label`、`priority`，按 LAN、Tailscale、ZeroTier、WireGuard 顺序展示。代理网卡和基准测试网段会被过滤。网络可达性和串流配对仍需单独确认。
- `pc.control` 增加 `{"action":"open_url","syncUuid":"…","url":"https://example.com/"}`，仅允许启用手机同步的有效环境和公开 HTTP(S) 链接。运行中的窗口通过 CDP 新建标签，未启动的窗口按传入链接启动。成功返回 `ok`、`action`、`profileId`、`syncUuid`、`url`、`message`。

### 7.2 云端全局账号

从 v3.5.0 开始，云快照在原有环境与可选工作台之外，还可包含顶层 `vault`。全局账号和删除标记使用现有 `SyncedVaultEntry` 结构，与环境内账号按 ID 和时间戳合并。预览显示全局条目数量，确认恢复时即合并全局库。账号冲突保留副本，已有桌面指纹不变。旧快照可省略此字段。

自动备份开关 `autoSyncEnabled` 默认关闭，只允许使用已启用的 HTTPS 存储与独立口令。开启后，桌面端在最近一次同步内容变动 15 秒后上传，退出时尝试提交未备份的修改。失败记录在配置状态中。仅成功上传的本地代次会被确认，拉取不会清除待上传变更。跨设备编辑前先拉取。

### 7.3 AI 额度与路由

- `ai.quota_status` 接收 `{"refresh":false}`，返回 `gatewayRunning`、`gatewayPort`、`strategy`、`activeAccountId`、`updatedAtMs`、`accounts`、`recentSwitches`。传入 `refresh:true` 时并发探测启用且不在冷却期内的 API 账号。未提供可计算的总限额时，`remainingPercent` 为 null。浏览器环境只显示本机绑定和手动计时。
- `ai.switch_account` 支持 `activate`、`next_ready`、`mark_cooldown`、`set_strategy`、`refresh_all`。成功响应包含 `ok`、`action`、`activeAccountId`、`activeAccountName` 和 `message`。账号增删、密钥录入、网关配置均限桌面本机。切换与状态更新推送到 `ai_quota` 主题。
- 账号池和本机令牌以 Windows DPAPI 保护。网关默认关闭，启动后只能通过 `127.0.0.1` 上配置的端口访问。客户端必须使用独立 Bearer 令牌。只允许 GET `/v1/models` 和 POST `/v1/chat/completions`、`/v1/responses`、`/v1/messages`。网关重建上游认证头，不转发客户端认证和 Cookie，不跟随重定向。SSE 成功响应按流转发。
- 只将允许相互故障转移的独立授权上游放在同组。启用前确认请求内容可交给这些服务。每次在同组同协议内按优先级、轮询或最高余量选取健康账号，每个候选至多一次。限流遵守服务端冷却时间，余额耗尽或鉴权失败时暂停路由到该账号。禁止利用切换规避组织级或服务商共享用量限制。
- [OpenRouter](https://openrouter.ai/docs/api/reference/limits) 读取每个密钥的额度上限和剩余量，主路径为 `/api/v1/key`，旧服务在返回 404/405 时使用同源 `/api/v1/auth/key`。[DeepSeek](https://api-docs.deepseek.com/api/get-user-balance/) 读取分币种余额。New API 兼容服务使用订阅及用量端点。OpenAI、Anthropic、SiliconFlow 和自定义兼容服务通过模型列表和响应头检查可用性。[Gemini](https://ai.google.dev/api/models) 使用原生 `/v1beta/models`。未提供余额时不会推算账户总额。

## 8. Phase 5 · 单台电脑的诊断、额度与分组控制

### 8.1 兼容性与连接诊断

`device.info` 在原能力列表和映射中新增 `ai_quota_v2`、`pc_health`、`batch_group`、`link_diagnostics`。保留现有配对入口和事件订阅机制。

「手机互联」中的连接诊断只访问已信任设备。四条通道都使用真实握手。RPC 请求 `device.info`，事件、代理与文件通道使用下列独立探针，沿用大端四字节长度和 UTF-8 JSON。响应中的 `alpn` 必须与当前连接完全一致。事件探针不发送 `hello`，不注册订阅、不回放消息、不替换已有推送流。文件和代理探针不读取文件，不使用票据，不建立代理出口。

```json
{"type":"probe"}
{"ok":true,"type":"probe","alpn":"/lumapocket/events/1"}
{"ok":true,"type":"probe","alpn":"/lumapocket/proxy/1"}
{"ok":true,"type":"probe","alpn":"/lumapocket/blob/1"}
```

桌面本机命令 `sync_run_diagnostics` 返回脱敏节点摘要、实际选择的局域网直连 / 公网直连 / 中继路径、各通道状态与测量延迟、N0 状态及代理网卡提示。若 Iroh 尚未提供 RTT，界面保留无测量值状态。本机测试模式未启用中继。重置操作会关闭备用代理桥、刷新网络地址并重建事件订阅，保留现有设备信任关系。每项探针超时 6 秒。仅在重置后，失败通道可于 400 毫秒后再次确认信任、重新解析地址并复测一次。结果中的 `attempts` 记录实际次数。未声明 `link_diagnostics` 的旧对端若不支持探针，界面单独提示其版本能力。诊断不会重放业务操作。

桌面接收端在节点运行期间为每个可信设备保留最近接收时间与最多 256 个事件 ID，重建订阅时沿用。相同毫秒内收到的新 ID 仍可正常分发。取消配对即清除此设备的记录，记录不会写入磁盘。

### 8.2 已同步环境的体检与分组

- `pc.control` 的 `health_check` 接收 `syncUuid` 和 `limit`。省略或留空标识时，最多并发探测 10 个有效且已同步的环境，每个环境限时 4 秒。使用与本机相同的外部 IP 检测服务。结果只包含环境标识、名称、脱敏代理摘要、状态、延迟、出口 IP、地区代码与固定错误提示。
- `batch_group` 要求非空分组名和 `open` 或 `close`。只处理明确开启手机同步的未归档、未删除环境。打开时跳过已运行窗口，最多启动 6 个，仍有更多目标时返回 `capped:true`。关闭时覆盖该分组中全部符合条件的运行窗口。`affectedCount` 为实际完成操作数。

### 8.3 AI 额度与接入

- `modelFilter` 为逗号分隔的模型前缀，空值表示不限。生成请求按协议和前缀筛选，再按用户授权分组和既有策略选择。模型列表查询无需模型参数。
- `ai.quota_status` 返回按电脑本地自然日汇总的 `todayRequests`、`todayFailovers`、`todayTokens`。一次已转发的客户端请求只计一次，失败后每次实际尝试另一个上游计一次切换。单账号按实际尝试数统计请求。平均延迟 `avgLatencyMs` 统计发出请求到收到响应头或网络失败的耗时。Token 仅读取上游 JSON 和流式响应提供的用量，去重累计快照，未报告时不估算。统计与账号配置写入受 DPAPI 保护的本机文件，不记录提示词或请求体。
- `ai.switch_account` 的 `clear_cooldown` 将手动冷却或错误状态恢复为 `ready`，并通知手机。若服务商仍在限流，`providerRetryUntilMs` 和 `resetAtMs` 保留服务商的重试时刻，`lastError` 返回「仍需等待服务商重置」。届时才允许重新选号、检测和计入可用数。
- 本机接入指南只在明确点击复制时写剪贴板，不自动修改外部软件。环境变量和 cURL 片段含本机令牌。请勿分享，注意剪贴板同步和终端历史。敏感复制默认 60 秒后尝试清空，可通过 `LUMA_CLIPBOARD_TTL_SECS` 设置 5 至 600 秒。仅在系统序列号和内容摘要都匹配时清理，无法清除历史记录或其他设备的副本。Codex CLI 示例使用 `env_key` 和 `wire_api="responses"`，需另设环境变量。

### 8.4 可选 AI 账号池备份

`includeAiPool` 默认关闭，关闭时桌面上传不会写入该字段对应的账号资料。开启后，云快照可带顶层 `aiQuotaPool` 对象，仅包含 `format="age-v1"` 和 `ciphertext`。后者是另一次标准 age 口令加密输出的 Base64，使用同一备份口令，不含本机网关令牌、主号指针、请求统计或切换记录。整个快照继续使用原有 gzip 和外层 age 加密。

恢复同样要求开启此选项。已存在的凭据或绑定不会被覆盖。新账号默认停用，浏览器账号只有在本机找得到对应的有效已同步环境时才导入。核对上游和绑定后再启用。多端操作前先拉取最新数据。

### 8.5 退出更新

退出更新按次选择，默认关闭。更新说明通过纯文本列表显示。后台下载须通过官方来源、整包和包内 SHA-256、路径与文件集合检查。正常退出前再次校验已固定的清单摘要，安装助手等待原进程退出并复核完整文件集合及各文件摘要。安装失败时按本次替换记录回滚，既有同名备份会阻止替换，不会遍历删除其他 `.old` 文件。仅在旧文件逐项复核通过后报告 `rolled_back`。复核失败时保留备份并标记 `recovery_required`，请先恢复原文件再重试。退出模式不重新启动应用。
