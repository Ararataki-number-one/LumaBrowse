# LumaBrowse

<p align="center">
  <strong>开源、本地优先的 Windows 独立指纹多开浏览器 &amp; 模块化桌面小组件个人工作台</strong><br />
  Tauri v2（100% 纯 Rust） · React 19 · <code>@base-ui/react</code> · Tailwind CSS v4 (OKLCH) · <code>redb</code> · Windows DPAPI · Win11 Mica Alt
</p>

<p align="center">
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/License-MIT-blue.svg" /></a>
  <img alt="Platform: Windows x64" src="https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0078D4.svg" />
  <img alt="Version: v3.1.0" src="https://img.shields.io/badge/Release-v3.1.0-16a34a.svg" />
</p>

**LumaBrowse** 将两个彼此干净隔离的生产力空间融于同一款极致轻量、零云端绑定的原生桌面应用之中：
1. **独立指纹多开浏览器空间（「浏览器」）**：拉起真实独立的 C++ 底层指纹浏览器内核（`Fingerprint-Chromium 148` / `Camoucat` Gecko / 本机 Chromium），内置 46 项指纹隔离、独立热切 `ProxyBridge`、DPAPI 硬件加密账密与 2FA、跨窗 Cookie/标签协同与本地自动化 API/MCP。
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

---

## 核心特性

### 1. 独立模块化个人工作台（「工作台」空间，与浏览器清晰隔离）
- **自由拼装的 Bento 桌面小组件画布**：支持新建多个独立画布（如「主桌面」「效率与便签墙」）、开启「自定义布局」拖拽排序、自由切换 **`1×1 (S)` / `2×1 (M)` / `2×2 (L)` / `4×2 (XL)`** 尺寸、内联改名、6 套克制 OKLCH 色卡点缀与 3 种桌面背景质感（纯净纸面 / 极细点阵 / 柔雾网格）。
- **8 类模块化小组件 + 开放本地插件清单**：内置视频下载、网盘下载、统一传输队列、多开自由便签、自定义网页/工具卡片、本地 `luma-plugin.json` 插件模块（含防路径穿越与 ID 冒充校验）、可选隔离环境快启与桌面时钟快捷指令。
- **内置旗舰插件 · 视频下载**：100% MIT 纯 Rust 编排外部 `yt-dlp.exe`（一键安装/更新，自动跟随系统代理）并自动识别本机 `FFmpeg` / `Node.js`，支持 B站 / 抖音 / YouTube / 小红书 / X 等上千站点画质、音频 MP3 与字幕下载；可选复用任意隔离窗口的实时 Cookie 与独立代理，临时 Cookie 受 RAII 守卫在结束或异常退出时覆零销毁。
- **内置旗舰插件 · 网盘下载**：粘贴分享文本自动识别百度、夸克、UC、阿里、123、115、蓝奏、移动、天翼、PikPak、TeraBox、OneDrive、Google Drive、MEGA、迅雷、微云、城通等 17+ 主流网盘与提取码；支持原生纯 Rust `HEAD` 探测 + HTTP `Range` 断点续传直链下载（严格按域名隔离 Cookie 与独立代理），以及一键复制提取码并在绑定隔离窗口中打开，多账号互不串号（严格遵守各平台官方权益与速率策略）。

### 2. 真 C++ 底层 46 项指纹隔离与多环境运营（「浏览器」空间）
- **真实独立外部内核**：每个隔离窗口拥有独立进程、独立 User Data Dir 与独立本地 `ProxyBridge`，绝不使用 WebView2 壳体充当隔离浏览器。
- **完整 46 项指纹体检与双模过检**：覆盖系统/UA/Client Hints、Canvas、WebGL、Audio、ClientRects、字体白名单、硬件并发、时区/语言/地理与 WebRTC 防泄漏；支持实时冲突扫描、一键对齐、双窗碰撞并排对比与一键安全差异化。
  - **均衡防追踪模式**（`Fingerprint-Chromium 148` 实测）：Sannysoft **`57 / 57`**、CreepJS **`0 lies`**、IPHey **`100% Trustworthy`**、BrowserScan **`100%`**；
  - **高兼容零噪点模式**：Pixelscan **`5/5 全绿`** + BrowserScan **`100%`**。
- **独立代理池与热切桥接**：HTTP / SOCKS5 账密由 Windows DPAPI 硬件级加密存储，支持并发测速、6 槽历史延迟微柱状图、一键去重与**运行中零重启热切代理**；「本机网络」自动跟随 Windows 系统代理并支持绕过规则，而显式绑定代理的窗口**严格隔离零回退**。
- **全链路本地资产与自动化**：
  - `Ctrl+N` 3 秒极速创建、`Ctrl+K` 跨空间命令面板与跨窗实时标签秒切、1→N 智能衍生克隆；
  - 平台账号与 **RFC 6238 TOTP 动态 2FA**、跨窗按域名过滤 Cookie 同步（零明文落盘）；
  - MV3 扩展中心（文件夹 + 纯 Rust CRX2/CRX3 解包与 ZipSlip 防御）、无损书签同步；
  - 数据健康体检与自愈、在线 `redb` 紧缩、不伤登录态的安全缓存瘦身、DPAPI 加密备份恢复；
  - 默认关闭的本地 **Control API**（`127.0.0.1` + Bearer Token + Host/Origin 校验）与 **`lumactl`** CLI / **MCP JSON-RPC 2.0** 自动化接口。

### 3. 极致轻量与零卡顿性能（100% 零 AntD）
- 全部页面、弹窗、抽屉与桌面小组件均基于 **`@base-ui/react` + Tailwind CSS v4 (OKLCH)** 原生打造，彻底零重型 UI 库依赖；支持 **纯净浅色 / 曜石深色 / 暖砂纸感** 三套主题与 Windows 11 原生 **Mica Alt** 云母材质（可一键切换实色表面）。
- `@tanstack/react-virtual` 32 槽 DOM 复用 + 1Hz 遥测隔离：1,000 窗口 + 300 代理 + 120 账号规模下实测虚拟滚动 **`229.1 FPS`**（P95 帧耗 `4.6 ms`），冷启动 P50 **`667 ms`**。

---

## 快速开始（下载便携版）

前往 [GitHub Releases](https://github.com/Ararataki-number-one/LumaBrowse/releases/latest) 下载最新的 `LumaBrowse-v3.1.0-Windows-x64.zip`（附带 `SHA256SUMS.txt` 校验文件），解压后直接运行 `LumaBrowse.exe` 即可使用（无需安装器，全部数据加密保存在本地）。

> 系统要求：Windows 10 / 11 x64（系统自带 Microsoft Edge WebView2 Runtime）。

---

## 从源码构建与验证

### 环境要求
- Windows 10 / 11 x64（已安装 WebView2 Runtime）
- Node.js 20+、`npm`
- Rust stable toolchain（`x86_64-pc-windows-gnu`）及 MinGW `windres` / `dlltool`（位于 `PATH`、`C:\msys64\mingw64\bin`，或通过环境变量 `LUMA_MINGW_BIN` 指定）

### 常用命令

```powershell
# 安装前端依赖并执行类型检查 + 生产构建
npm ci
npm run build

# Rust 代码格式、Clippy 零警告检查与全量单元/集成测试（41 tests）
cd src-tauri
cargo fmt --all -- --check
cargo clippy --release --all-targets -- -D warnings
cargo test --release

# 打包 Windows x64 便携版 + ZIP + SHA256SUMS.txt
cd ..
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\Build-Windows.ps1 -Zip

# 静默后台冒烟验证（零崩溃、零前台抢焦点）
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\Test-Windows.ps1 -Executable ..\LumaBrowse-v3.1.0-Windows-x64\LumaBrowse.exe
```

---

## 文档与开源许可
- 最新发版说明：[docs/releases/v3.1.0.md](docs/releases/v3.1.0.md)（历史版本：[v3.0.1](docs/releases/v3.0.1.md) · [v3.0.0](docs/releases/v3.0.0.md)）
- 完整变更日志：[CHANGELOG.md](CHANGELOG.md)
- 设计规范与 OKLCH Token 治理：[DESIGN.md](DESIGN.md)
- 开源许可：[MIT License](LICENSE)（第三方许可声明见 [licenses/](licenses/)；外部工具如 `yt-dlp`、`FFmpeg`、`Fingerprint-Chromium` 仅按独立外部进程调用，不包含于本仓库源码中）
