# LumaBrowse v2.0 架构重塑总契约（Tauri v2 + React + Ant Design + 真 C++ 指纹内核）

> **生成时间**：2026-12-24 23:03 (+08:00)  
> **参考存档（严格只读，绝不修改）**：`C:\Users\ZQY\Documents\Codex\2026-12-22\LumaBrowse-v0.4`（v1.2.0）  
> **新项目仓库**：`C:\Users\ZQY\Documents\Codex\2026-12-22\LumaBrowse-v2`  
> **本地发布目录**：`C:\Users\ZQY\Documents\Codex\2026-12-22\LumaBrowse-v2.X.Y-Windows-x64\` 与同名 `.zip`（不动 GitHub）

---

## 1. 本机实测编译与运行环境（所有工作窗口必读）

- **OS**：Windows 11 x64，C 盘可用空间 ~32 GB（**必须全程复用唯一构建目录 `LumaBrowse-v2\src-tauri\target`，禁止在外部新建多个 target 目录浪费磁盘！**）
- **Rust**：`C:\Users\ZQY\.cargo\bin\cargo.exe` / `rustc.exe`（`1.100.1`，默认工具链为 **`stable-x86_64-pc-windows-gnu`**，使用 Rust 内置 `rust-lld` 链接器；**本机未安装外置 `gcc`/`g++`/`cl.exe`**！执行 Cargo 命令前务必把 `C:\Users\ZQY\.cargo\bin` 加入 `PATH`）。
  - **关键选型红线（Zero-C-Compiler 原则）**：所有新增 Rust crate **必须是 100% 纯 Rust（不需要 C/C++ 编译器）**：
    - 桌面框架：`tauri = "2"`、`tauri-build = "2"`、`tauri-plugin-dialog`（验证 `x86_64-pc-windows-gnu` 编译，若 `tauri-winres` 因无 `windres` 报错则检查其配置/特性或用纯 Rust 方案确保 0 报错编译）。
    - 本地存储：**`redb = "2"`**（100% 纯 Rust ACID 嵌入式数据库，零 C 依赖）或原子 WAL JSON；**禁止引入需要 C 编译的 `rusqlite(bundled)`**！
    - HTTP 客户端：**`reqwest` 使用 `native-tls`**（Windows 上走纯 Rust FFI 调 Schannel `secur32.dll`，无需 OpenSSL/ring/aws-lc-rs/gcc）或纯 Rust 方案；或者经 `cargo check` 实测零 C 依赖编译通过的 crate。
    - ZIP 解压：`zip` 关闭 C 依赖特性（`default-features = false, features = ["deflate"]`）或复用 v1.2 的纯 Rust 防 ZipSlip 解压逻辑。
    - 已有可复用纯 Rust 资产（位于 `LumaBrowse-v0.4/src/`）：`proxy_bridge.rs`（SOCKS5 认证 + HTTP 认证 + 热切代理）、`vault.rs`（Windows DPAPI `crypt32.dll`）、`accounts.rs`（RFC 6238 TOTP 2FA）、`cdp.rs`（纯 Rust 回环 RFC 6455 CDP 持久会话）、`cookies.rs`（JSON/Netscape/`Name=Value` 解析与脱敏）、`extensions.rs`（CRX2/CRX3 解析与安全解包）、`fingerprint.rs` / `privacy.js`、`control_api.rs`、`engines.rs`、`engine_manager.rs`。
  - **打包必需**：`x86_64-pc-windows-gnu` 构建的便携发行包必须把对应版本的 `WebView2Loader.dll` 复制到 `LumaBrowse.exe` 同级目录！
- **Node / Frontend**：`node v24.19.0`、`npm 11.17.0`、`pnpm`（支持在线安装 `react`、`react-dom`、`antd`、`@ant-design/icons`、`lucide-react`、`zustand`、`@tanstack/react-table`、`@tanstack/react-virtual`、`vite`、`typescript`、`playwright` 等）。
- **本机已有浏览器**：
  - `C:\Program Files\Google\Chrome\Application\chrome.exe`（Chrome 159）
  - `C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe`
  - Playwright Chromium 缓存位于 `C:\Users\ZQY\AppData\Local\ms-playwright\`
- **实测真实上游 C++ 指纹内核 GitHub Releases**：
  - **`adryfish/fingerprint-chromium`**（主力默认推荐 C++ 指纹内核）：最新 `150.0.7871.186` → `ungoogled-chromium_150.0.7871.186-1.1_windows_x64.zip`（184.8 MB）
  - **`daijro/camoucat`**（原 Camoufox，高风控 Gecko C++ 指纹内核）：最新 `v159.0-beta.52` → `camoucat-159.0-beta.52-win.x86_64.zip`（1.67 GB），注意可执行文件兼容检测 `camoucat.exe` 与 `camoufox.exe`！
- **Codex CLI 混合协作规则**：
  - 常规/明确任务由工作窗口直接高质实现；
  - 特别复杂的算法/底层难题（如并发桥接/深度 CDP/复杂反检测调优）可尝试调用 `C:\Users\ZQY\AppData\Local\Programs\OpenAI\Codex\bin\codex.exe exec ...`，但若遇到额度上限或失败，**立即无缝切回工作窗口自行完成，绝不阻塞**！

---

## 2. 产品定位与红线（不可偏离）

1. **彻底砍掉 WebView2 自绘假浏览壳**：
   - WebView2 仅承载 **LumaBrowse 管理端主控台**（Tauri v2 窗口）。
   - 打开的每一个隔离浏览器窗口均由 **真实独立浏览器内核** 启动：
     - **默认优先**：已安装的 **Fingerprint-Chromium**（C++ 底层指纹内核）→ 若未安装则自动回退到本机 **Google Chrome / Edge**（配合持久 CDP + Stealth 引擎），并在顶部/设置中温和引导一键安装 `Fingerprint-Chromium`；
     - **备选内核**：**Camoucat（原 Camoufox，Gecko C++ 底层指纹）**、**Ungoogled-Chromium**、**本机 Chrome/Edge/Brave**。
2. **保留的开源定位 & 排除项**：
   - 品牌名：`LumaBrowse` / `Luma浏览器`，MIT 开源本地优先，保留标志性蓝青翼形 Logo 与 `assets/logo.ico`。
   - **明确不做**：云手机环境、窗口同步器（群控）、团队计费/充值账单、商业推广广告横幅。
   - **保留并做强**：浏览器窗口管理、项目管理（含一键启动与 3 种 Win32 布局编排）、代理 IP 池（HTTP/SOCKS5 账密认证 + 启动前探活 + 运行中无重启热切 + 国旗/地区/延迟诊断）、平台账号 & DPAPI 加密 2FA（RFC 6238 动态验证码）、集中式 Chrome 扩展库（文件夹 + `.crx` 解包）、开源 C++ 内核中心（动态拉取 GitHub Releases + 进度下载 + 校验 + 本地 `.zip` 导入）、本地可控自动化 API & MCP（`127.0.0.1` + Bearer Token + `lumactl.exe`）、数据管理（含 v1.2 `profiles.json` 无损导入、DPAPI 加密单窗/全量备份与差异恢复）。
3. **安全底线**：
   - 代理密码、平台账号密码/2FA 密钥、本地 API Token 一律使用 Windows DPAPI（`CryptProtectData`）加密落盘，绝不以明文出现在命令行参数、DOM、导出配置或日志中。
   - 所有自动化测试与截图验收必须在 `LUMA_TEST_BACKGROUND=1` 下**离屏静默运行，0 前台焦点抢占**！

---

## 3. UI/UX 与视觉升级标准（React + TypeScript + Ant Design v5）

- **视觉骨架**：承袭 **RoxyBrowser 4.1.6 清爽轻盈布局**（浅色优先 + 高完成度深色模式切换），但全面升级为商业级组件质感：
  - **真无边框 Win11 主窗**（Tauri `decorations: false` + 优雅集成顶栏，不要把两条顶栏叠出违和感！把窗口拖拽与 `— □ ×` 自然融入主顶栏最右侧，零多余 30px 灰条！）；
  - **柔和浅蓝紫微渐变侧栏**（`#f4f8ff → #f6f5ff`，深色 `#0f131c`），品牌区 + 蓝色主 CTA「创建窗口」+ 清晰分组导航（浏览器窗口 / 项目管理 / 代理 IP / 平台账号 / 扩展库 / API & AI MCP / 内核中心 / 数据管理 / 软件设置）+ 底部简洁状态指示器；
  - **商业级 AntD 表格**：支持**表头拖拽列宽**、固定左右列（选择+编号+名称左固定，操作列右固定阴影）、**行内快捷编辑**（点击即改窗口名/备注/标签）、单行清爽「系统图标 — 国旗+状态灯/运行彩波流光 — +」链路组件、多选磨砂底部批量浮条、右侧滑出详情抽屉（含实时代理流量、CDP 实时标签页列表、关联账号与 2FA 验证码、快捷 Cookie 管理与热切代理）；
  - **极简优先的创建/编辑抽屉或独立页**：顶部 3 秒极速模式（名称 + 场景模板 + 内核 + 代理）+ 清晰折叠的「高级指纹（46 项）」「扩展与启动页」「偏好与限制」+ 右侧实时无裁切摘要卡 + 一键随机指纹；
  - **零廉价原生控件**：全部使用 Ant Design `ConfigProvider` 统一 Design Token（主色 `#1684ff`、圆角 `8px/10px`、精细边框与阴影、中文系统字体栈 + `tabular-nums`），**禁用丑陋的原生 `<select>` / `alert` / `confirm`**；
  - **零遮挡 / 零截断**：Toast 固定在顶部居中（绝不压底部保存按钮！），所有长文本配 Tooltip 与合理列宽，1440×900 / 1280×800 / 960×680 双主题零横向溢出。

---

## 4. 目录结构规范（`LumaBrowse-v2`）

```text
LumaBrowse-v2/
├── docs/
│   ├── V2_MASTER_CONTRACT.md
│   └── releases/              # 每版发布记录
├── DESIGN.md                  # v2.0 现代设计规范
├── package.json               # React 19 + TS + AntD v5 + Zustand + Vite + Playwright
├── vite.config.ts
├── tsconfig.json
├── index.html
├── src/                       # React + TS 前端
│   ├── main.tsx
│   ├── App.tsx
│   ├── theme/                 # AntD Token + 浅/深色变量
│   ├── api/                   # Tauri invoke + mock fallback（支持纯浏览器预览与单测）
│   ├── store/                 # Zustand 细粒度状态管理
│   ├── components/            # 顶栏、侧栏、链路徽章、命令面板 Ctrl+K、抽屉、弹窗
│   └── pages/                 # Windows / CreateEdit / Projects / Proxies / Accounts / Extensions / Kernels / ApiMcp / Data / Settings
├── src-tauri/                 # Tauri v2 + 模块化 Rust 后端（禁止巨石 app.rs！）
│   ├── Cargo.toml
│   ├── tauri.conf.json
│   ├── build.rs
│   ├── icons/
│   └── src/
│       ├── main.rs
│       ├── lib.rs
│       ├── commands/          # 按业务拆分的 Tauri IPC commands（profiles, proxies, kernels, extensions, accounts, cookies, api, system）
│       ├── core/              # state, storage(redb/atomic), vault(DPAPI), migration(v1.2)
│       ├── network/           # proxy_bridge, proxy_probe, address
│       ├── browser/           # engines, engine_manager, cdp, fingerprint, privacy.js, cookies, win32_layout
│       ├── extensions/        # crx + folder hub
│       ├── accounts/          # platform accounts + RFC 6238 TOTP
│       ├── automation/        # control_api (127.0.0.1 Bearer) + MCP
│       └── bin/lumactl.rs
├── tests/                     # Playwright UI 测试 + Tauri 真机静默 E2E + 风控站实测脚本
└── scripts/
    ├── Build-Windows.ps1      # 全量门禁 + 打包便携目录 + zip + SHA256SUMS.txt
    └── Test-Windows.ps1       # 全量后台静默回归（0 前台抢占）
```
