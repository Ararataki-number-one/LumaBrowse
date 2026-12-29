# lulu浏览器

<p align="center">
  <strong>开源、本地优先的 Windows 独立指纹多开浏览器 &amp; 模块化桌面小组件工作台 · 支持手机互联与一键更新</strong><br />
  Tauri v2（100% 纯 Rust） · React 19 · <code>@base-ui/react</code> · Tailwind CSS v4 (OKLCH) · <code>redb</code> · Windows DPAPI · <code>iroh 1.7</code> · <code>age</code> · Win11 Mica Alt
</p>

<p align="center">
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/License-MIT-blue.svg" /></a>
  <img alt="Platform: Windows x64" src="https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0078D4.svg" />
  <a href="https://github.com/Ararataki-number-one/LumaBrowse/releases/latest"><img alt="最新正式版" src="https://img.shields.io/github/v/release/Ararataki-number-one/LumaBrowse?color=16a34a" /></a>
</p>

**lulu浏览器**（LumaBrowse）为 Windows 提供两个独立的工作空间。
1. **独立指纹多开浏览器空间（「浏览器」）**：拉起真实独立的 C++ 底层指纹浏览器内核（`Fingerprint-Chromium 148` / `Camoucat` Gecko / 本机 Chromium），内置 46 项指纹隔离、独立热切 `ProxyBridge`、**隔离窗口启动体检首页（`工作台`）**、DPAPI 硬件加密账密与 2FA、**LumaPocket Sync v2.0 手机端到端加密互联与同 IP 代理隧道**、便携版**应用内自动更新**以及本地自动化 API/MCP。
2. **高度自定义、模块化桌面小组件空间（「工作台」）**：与浏览器彻底隔离的个人效率桌面，支持多画布、拖拽排序与 `S/M/L/XL` 自由缩放、8 类桌面小组件、开放 `luma-plugin.json` 本地插件导入，并开箱内置 **「视频下载」** 与 **「网盘下载」** 两大旗舰模块及统一高速传输队列。

---

## 实机界面预览

### 模块化个人工作台桌面（纯净浅色 / 曜石深色）

| 纯净浅色 · Bento 桌面小组件画布 | 曜石深色 · 统一传输队列实时联动 |
| :---: | :---: |
| ![LumaBrowse Workbench Light](docs/images/workbench-light.png) | ![LumaBrowse Workbench Dark](docs/images/workbench-dark.png) |

### 独立多环境浏览器空间 & 17 家网盘聚合直链下载

| 浏览器模式 · 纯净多环境隔离管控 | 网盘下载模块 · 17 家网盘口令识别与断点续传 |
| :---: | :---: |
| ![LumaBrowse Browser Mode](docs/images/browser-mode.png) | ![LumaBrowse Cloud Drive Hub](docs/images/cloud-drive.png) |

### 手机端到端互联、工作台大互通 & 应用内双重校验自动更新

| 工作台 · 手机互联与隔空快传小组件 | `Ctrl+K` · 聚合手机实时标签秒开 |
| :---: | :---: |
| ![LumaBrowse Phone Link Workbench](docs/images/workbench-phone-link.png) | ![LumaBrowse Remote Phone Tabs](docs/images/remote-tabs-cmdk.png) |

| 手机互联 · Iroh QUIC 矢量二维码与同步清单 | 软件设置 · 双重 SHA-256 自动更新与三主题 |
| :---: | :---: |
| ![LumaBrowse Phone Sync](docs/images/phone-sync-light.png) | ![LumaBrowse Auto Updater](docs/images/updater-ready.png) |

---

## 核心特性

### 1. LumaPocket Sync v2.0 手机互联（Phase 1–5）& 应用内自动更新
- **纯 Rust `iroh 1.7` 端到端加密互联**：支持局域网毫秒直连与公网 N0 自动打洞，Ed25519 私钥由 Windows DPAPI 加密落盘；本地矢量 SVG 二维码扫码 + 桌面弹窗人工确认，未信任设备在握手层即被 QUIC `403` 拒收。
- **防撞号接力、同 IP 隧道与 `.lpenv` 离线包**：勾选环境一键同步至手机端「电脑互通」栏（桌面 46 项指纹保持 0 字节改动），支持实时 CDP Cookie / 标签接力防撞号、经 `/lumapocket/proxy/1` 复用电脑 `ProxyBridge` 出口实现双端 100% 同 IP（内置严格 SSRF 防护），并支持标准开源 `age`（`age-encryption.org/v1`）`.lpenv` 跨端离线加密导出与 Diff 预览导入。
- **工作台大互通（v3.3.0 新增）**：新增受信任专享断点续传通道 `/lumapocket/blob/1`（SHA-256 逐字节校验）与 6 项跨端能力——手机远程提交电脑高速代下、双向隔空快传（传输队列一键「发到手机」与「手机快传」独立筛选）、Bento 便签/网盘收藏/网址卡双向同步（冲突保留副本不丢笔记）、防串号定向收件箱（绝不写入系统全局剪贴板）、`Ctrl+K` 聚合手机实时标签秒开及可选「手机互联与快传」桌面小组件。
- **手机遥控与外置伴侣（v3.4.0）**。在 PocketChat 工作台按需安装「电脑桌面远控」，可查看、开关和排列电脑窗口，或切换代理。已配对设备可以管理所有可用窗口，请仅与可信设备配对。需要完整画面时，可用 Apollo 配合 Artemis 或 Moonlight。电脑端也可按需下载 scrcpy，反向控制已授权的手机。
- **实时互联与下载回传**。搭配 [PocketChat v4.9.6-chromium](https://github.com/Ararataki-number-one/yuanying-chat/releases)，手机可订阅窗口、工作台、收件箱、传输和 AI 状态。委托下载时选择自动拉回，电脑只向提交设备发送票据。手机还可将公开网页交给对应的已同步窗口打开。
- **连接诊断与远程体检**。在「手机互联」查看当前连接路径、延迟和四条加密通道，必要时重置连接池并刷新地址。手机可对已同步环境发起代理体检，一次最多 10 个，也可按分组开关窗口，一次最多打开 6 个。
- **AI 额度与切号**。从侧栏进入，或在工作台按需添加组件。可按模型前缀筛选账号，查看今日请求、自动切换、上游报告的 Token 用量和账号平均延迟。可解除本地冷却，服务商限流仍然有效。公开 API 和响应头决定可展示的额度。OpenRouter 显示单个密钥的限额，DeepSeek 显示按币种划分的余额，未返回总限额时不推算百分比。隔离浏览器只使用手动冷却计时，不读取第三方应用的内部数据。
- **可选本机网关**。默认关闭，启用时仅监听 `127.0.0.1`，客户端使用独立 Bearer 令牌。请求内容可转交给同组、同协议的其他上游。只配置合法独立授权且允许故障转移的服务，遵守共享限额与冷却期。支持优先级、轮询和最高余量三种策略，密钥和令牌由 Windows DPAPI 加密保存。接入指南可复制 CLI 或 SDK 配置，不改动外部文件。部分片段含网关令牌，请勿分享。
- **加密云备份**。云同步和自动备份默认关闭。可另行开启 AI 账号池备份，备份使用同一口令再次加密，不含网关令牌。新增的恢复账号默认停用。在「手机互联」配置自有 WebDAV 或 S3 兼容存储。自动模式要求 HTTPS 与独立口令，变更后等待 15 秒上传，退出时尝试上传未备份的修改。采用 `lumapocket.cloud.v2` 保存不可变快照，回读校验后再发布清单。桌面端保留历史对象，请关注云端剩余空间。多端编辑前先拉取最新数据。云快照和离线 `.lpenv` 的原始 JSON 和 gzip 各限 32 MiB，密文或 ASCII Armor 限 48 MiB。请另行妥善保管口令。
- **升级前请注意**。云快照包含已同步环境、工作台、全局账号、2FA 与删除标记。确认云端恢复后会合并全局凭据库，即使未选中任何环境。请先核对预览并另存备份。
- **隔离窗口启动体检首页（`工作台`）**：每个隔离窗口启动时经本窗独立回环桥展示自包含体检页（零外部 CDN、零密码明文暴露），一眼核验窗口信息、实时出口 IP 与风险评分、实时浏览器指纹 / WebRTC / 自动化检测及 4 组硬件指纹详表（支持设置中自由开关）。
- **便携版应用内自动更新**：双源清单（`updates/latest.json` + GitHub Releases API 兜底）、冷启动 6 秒后静默后台检查、官方 HTTPS 白名单逐跳校验、整包 ZIP + `SHA256SUMS.txt` 双重校验与防 ZipSlip、`CREATE_NO_WINDOW` 原子热替换与 `.old` 异常自动回滚，不改动本地数据目录。软件设置中可直接查看更新亮点。选择后台下载并在退出时更新，正常退出后完成替换，应用保持关闭。

### 2. 独立模块化个人工作台（「工作台」空间，与浏览器清晰隔离）
- **自由拼装的 Bento 桌面小组件画布**：支持新建多个独立画布、开启「自定义布局」拖拽排序、自由切换 **`1×1 (S)` / `2×1 (M)` / `2×2 (L)` / `4×2 (XL)`** 尺寸、内联改名、6 套克制 OKLCH 色卡点缀与 3 种桌面背景质感。
- **8 类模块化小组件 + 开放本地插件清单**：内置视频下载、网盘下载、统一传输队列、多开自由便签、自定义网页/工具卡片、本地 `luma-plugin.json` 插件模块、可选隔离环境快启与桌面时钟快捷指令。
- **内置旗舰插件 · 视频下载 & 网盘下载**：纯 Rust 静默托管官方 `yt-dlp.exe` + 本机 `FFmpeg` / `Node.js` 复用隔离环境 Cookie 与代理（RAII 覆零销毁）；智能识别 17+ 主流网盘口令提取码，支持纯 Rust HTTP `Range` 断点续传直链下载与多账号隔离窗口直开。

### 3. 真 C++ 底层 46 项指纹隔离与极致性能（100% 零 AntD）
- **真实独立外部内核**：每个隔离窗口拥有独立进程、独立 User Data Dir 与独立本地 `ProxyBridge`，绝不使用 WebView2 壳体充当隔离浏览器。
- **双模 5 站过检**：`Fingerprint-Chromium 148` 实测均衡模式 Sannysoft **`57 / 57`**、CreepJS **`0 lies`**、IPHey **`100%`**、BrowserScan **`100%`**；零噪点模式 Pixelscan **`5/5 全绿`** + BrowserScan **`100%`**。
- **零重型 UI 依赖与高帧率**：全站基于 **`@base-ui/react` + Tailwind CSS v4 (OKLCH)** 构建，支持 **纯净浅色 / 曜石深色 / 暖砂纸感** 三主题与 Win11 **Mica Alt** 云母材质（可切实色表面）；3,000 窗口虚拟滚动帧耗时 p95 为 **12.6 ms**，最多挂载 22 行。

---

## 快速开始（直接安装包 / 便携版）

**[下载最新版 lulu浏览器（Windows x64）](https://github.com/Ararataki-number-one/LumaBrowse/releases/latest)**。在页面底部的 Assets 中选择文件。软件升级后仍使用 `LumaBrowse.exe` 和原资料目录。

**跨端用户推荐同步搭配 [PocketChat v4.9.6-chromium](https://github.com/Ararataki-number-one/yuanying-chat/releases/tag/v4.9.6-chromium)。**

- **标准安装**选文件名以 `-Windows-x64-Setup.exe` 结尾的安装程序，支持覆盖升级和桌面快捷方式。
- **便携使用**选文件名以 `-Windows-x64.zip` 结尾的压缩包，解压后运行 `LumaBrowse.exe`。
- **校验下载**时，在同一版 Release 下载 [SHA256SUMS.txt](https://github.com/Ararataki-number-one/LumaBrowse/releases/latest/download/SHA256SUMS.txt)。在 PowerShell 中运行 `Get-FileHash -Algorithm SHA256 -LiteralPath '下载的文件路径'`，与对应文件名的摘要逐字比对。

### 减少后台内存占用

打开顶部内存面板或软件设置，可选择自动冻结闲置的 Chromium 后台标签，默认关闭。开启后默认等待 10 分钟，可调整为 1–120 分钟。切换回标签会恢复脚本。需要持续执行网页任务时请保留默认设置。整个窗口的休眠开关独立生效。

启用本机控制 API 后，可带现有 Bearer 令牌请求 `GET /api/v1/memory/breakdown`。在同一响应中，`snapshot` 给出主控台和各窗口总量，`processes` 按进程列出角色和内存字节数。`profileId` 为 `null` 的行归属于主控台。比较内存时使用 `privateWorkingSetBytes`，不要把提交量和工作集相加。

> 系统要求：Windows 10 / 11 x64（系统自带 Microsoft Edge WebView2 Runtime）。

---

## 从源码构建与验证

### 环境要求
- Windows 10 / 11 x64（已安装 WebView2 Runtime）
- 建议使用 Node.js 24 和 `npm`，打包安装程序还需 Inno Setup 6。
- Rust stable toolchain（`x86_64-pc-windows-gnu`）及 MinGW `windres` / `dlltool`（位于 `PATH`、`C:\msys64\mingw64\bin`，或通过环境变量 `LUMA_MINGW_BIN` 指定；**无需任何 C/C++ 编译器**）

### 常用命令

```powershell
# 安装前端依赖并执行类型检查 + 生产构建
npm ci
npm run build

# Rust 代码格式、Clippy 和全量单元及集成测试
Set-Location src-tauri
cargo fmt --all -- --check
cargo clippy --release --all-targets -- -D warnings
cargo test --release

# 在 artifacts 下生成候选包，保留已发布的 updates/latest.json
Set-Location ..
$v = (Get-Content -Raw package.json | ConvertFrom-Json).version
.\scripts\Build-Windows.ps1 -OutputDirectory "artifacts\release-v$v\LumaBrowse-v$v-Windows-x64" -Zip -Installer -NoUpdateManifest
.\scripts\Test-Release.ps1

# 系统 Chrome、Edge 和 WebView2 的实包回归及性能测试
node tests/run-packaged.mjs
.\scripts\Bench-Windows.ps1
```

---

## 文档与开源许可
- [最新正式版及下载](https://github.com/Ararataki-number-one/LumaBrowse/releases/latest) · [历次发布说明](docs/releases/)
- 双端互联总契约：[docs/SYNC_PROTOCOL_V2.md](docs/SYNC_PROTOCOL_V2.md)
- 历史变更日志 [CHANGELOG.md](CHANGELOG.md)
- 设计规范与 OKLCH Token 治理：[DESIGN.md](DESIGN.md)
- 开源许可：[MIT License](LICENSE)（第三方许可声明见 [licenses/](licenses/)；外部工具如 `yt-dlp`、`FFmpeg`、`Fingerprint-Chromium` 仅按独立外部进程调用，不包含于本仓库源码中）
