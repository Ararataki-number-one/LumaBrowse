# LumaBrowse v3.0.1

**本地优先、零云端绑定、开源架构的 Windows 独立指纹多开浏览器工作台**。  
基于 **Tauri v2（100% 纯 Rust）+ React 19 + `@base-ui/react` + Tailwind CSS v4 (OKLCH) + `redb` + Windows DPAPI + Win11 DWM Mica Alt** 构建，全部窗口拉起真实独立的外部浏览器内核（`Fingerprint-Chromium 148` C++ 底层指纹核 / `Camoucat` Gecko C++ / 本机 Chromium）。

---

## 核心特性

### 1. 极致轻量化与原生 Win11 云母美学（100% 零 AntD）
- **零重型 UI 框架依赖**：全站 10 个页面、弹窗、抽屉与控件均采用 `@base-ui/react` + Tailwind CSS v4 构建，彻底移除 `antd`，主入口仅 **`24.39 KB`**（gzip `7.79 KB`），实测冷启动 **P50 `667 ms`**。
- **三主题 OKLCH 视觉矩阵**：原生支持 **纯净浅色 / 曜石深色 / 暖砂纸感（Warm Sand）** 三套校准主题与 Windows 11 **Mica Alt** 云母窗口材质，并支持一键切换「降低透明度（实色表面）」。
- **零卡顿大规模管控**：`@tanstack/react-virtual` 32 槽 DOM 复用 + 1Hz 遥测严格隔离，1,000 窗口 + 300 代理 + 120 账号规模下虚拟滚动 **`229.1 FPS`**（P95 帧耗 `4.6 ms`、0 长帧），全文检索 P95 **`5.9 ms`**，504 窗口乐观 UI 点击 P95 **`14.9 ms`**。

### 2. 真 C++ 底层 46 项指纹隔离与双模过检
- **独立外部内核引擎**：每个窗口拥有独立进程、独立 User Data Dir 与独立本地 `ProxyBridge`，绝不使用 WebView2 壳体充当隔离浏览器。
- **完整 46 项参数与冲突体检**：覆盖系统/UA/Client Hints、Canvas、WebGL、Audio、ClientRects、字体白名单、硬件并发、时区/语言/地理与 WebRTC 防泄漏；内置实时一致性冲突扫描、一键自动对齐、双窗口指纹碰撞并排对比与一键安全差异化。
- **5 站实测验证**（真实 `Fingerprint-Chromium 148.0.7778.215`）：
  - **均衡防追踪模式**：Sannysoft **`57 / 57`**、CreepJS **`0 lies`**（2,366 属性 0 破绽）、IPHey **`100% Trustworthy`**、BrowserScan **`100%`**；
  - **高兼容零噪点直通模式**：**Pixelscan 5/5 全绿**（`Consistent` / `No masking detected` / `No bot` / `No proxy`）+ **BrowserScan `100%`**。

### 3. 全链路运营工作台（RoxyBrowser 效率 × Edge 秩序）
- **极速窗口管控**：`Ctrl+N` 3 秒极速创建面板（4 场景预设 + 最快健康代理择优）、简洁/详细视图与运行置顶、聚合多维筛选与命名视图持久化、1→N 智能衍生克隆（0 指纹与 IP 碰撞）、`Ctrl+K` 跨窗实时标签秒切与关闭。
- **独立代理池与热切桥接**：HTTP / SOCKS5 认证账密由 Windows DPAPI 硬件级加密存储，支持 6 槽历史延迟微柱状图、并发测速、一键去重、反查绑定窗口与**运行中零重启热切代理**；本机网络（直连模式）自动跟随 Windows 系统代理并完整支持绕过规则，而绑定独立代理的窗口严格隔离零回退。
- **资产与生态闭环**：
  - 平台账号与 **RFC 6238 TOTP 动态 2FA**（大字等宽验证码 + 倒计时条 + 直开登录页）；
  - 离线 DPAPI / 实时 CDP 跨窗 Cookie 同步（按域名过滤，零明文暴露）；
  - MV3 扩展中心（目录导入 + 纯 Rust CRX2/CRX3 解包与 ZipSlip 路径防御）；
  - 集中书签栏无损合并同步与多启动页；
  - 数据健康体检与自愈、在线 `redb` 紧缩、不伤登录态的安全缓存瘦身、DPAPI 加密单窗备份差异恢复与 v1.2 无损迁移；
  - 默认关闭的本地 **Control API**（Bearer Token + Host/Origin 校验）与 **`lumactl`** CLI / **MCP JSON-RPC 2.0** 自动化接口。

---

## 本地构建与验证

### 环境要求
- Windows 10 / 11 x64（已安装 WebView2 Runtime）
- Node.js 20+、`npm`
- Rust stable toolchain（`x86_64-pc-windows-gnu`）

### 常用命令

```powershell
# 前端类型检查与生产构建
npm run build

# Rust 格式、Clippy 与全量单元测试
cd src-tauri
cargo fmt --all -- --check
cargo clippy --release --all-targets -- -D warnings
cargo test --release

# 打包本地 Windows x64 便携版 + ZIP + SHA256SUMS.txt
cd ..
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\Build-Windows.ps1 -Zip

# 静默后台冒烟验证（零崩溃、零前台抢焦点）
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\Test-Windows.ps1 -Executable ..\LumaBrowse-v3.0.1-Windows-x64\LumaBrowse.exe
```

---

## 发布记录与设计文档
- 完整发版说明：[docs/releases/v3.0.1.md](docs/releases/v3.0.1.md)（架构跃迁详录：[v3.0.0](docs/releases/v3.0.0.md)）
- 历史变更记录：[CHANGELOG.md](CHANGELOG.md)
- 设计规范与 OKLCH Token 治理：[DESIGN.md](DESIGN.md)
- 开源许可：[LICENSE](LICENSE)（MIT License）
