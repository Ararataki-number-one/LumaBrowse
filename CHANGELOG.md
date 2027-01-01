# Changelog

See [the latest desktop release](https://github.com/Ararataki-number-one/LumaBrowse/releases/latest) for downloads and [the release notes directory](docs/releases/) for version-specific checks and measurements.

## [v5.11.0](docs/releases/v5.11.0.md)

- Added automatic background/idle AI window memory reclamation (`core/state/reclaim.rs`) with per-window cooldowns, bounded concurrency, active automation/screencast exemptions, and zero-window quiescence.
- Upgraded Fingerprint 3.5 profile alignment across WebGL extensions/precision/caps, `MediaDevices.enumerateDevices`, `speechSynthesis.getVoices`, and `CanvasRenderingContext2D.measureText` / `document.fonts` (verified across desktop/macOS/Linux/Android profiles with 13/13 `live-probe.mjs`).
- Decomposed the remaining 800-line Rust production modules (`sync/crypto_provider.rs`, `plugins/registry.rs`, `plugins/cloud_drive.rs`, and `lib.rs` reduced from 797 to 325 lines; largest extracted module 321 lines) with zero initial bundle growth (`526,758 B`).

## [v5.10.0](docs/releases/v5.10.0.md)

- Updated desktop application, installer, taskbar, favicon, and sidebar brand icons to the new `Lulu3` ribbon emblem (`16..256px` `.ico`, PNG set, and SVG).
- Decomposed `browser/fingerprint.rs` (878 lines) and `browser/screencast.rs` (894 lines) into clean focused submodules (`<= 318` lines each) with zero circular dependencies and 100% byte-identical 46-field `FingerprintConfig` serialization.
- Added Chromium `"158"` fingerprint preset alignment with PocketChat and live `ua_ch_platform_version` drift detection in `env_audit/live.rs`.
- Eliminated full-frame string cloning in live screencast streaming via single-slot overwrite backpressure, clean session buffer release on stop, and requestAnimationFrame-coalesced viewer updates.
- Refactored `VirtualWindowsTable.tsx` (728 -> 228 lines), `api/client.ts` (728 -> 422 lines, removing 20 unused wrappers), and telemetry/app stores to eliminate redundant re-renders and idle wakeups, reducing initial JS bundle size to 527,576 B.

## [v5.9.0](docs/releases/v5.9.0.md)

- Upgraded fingerprint Client Hints with Chromium's official deterministic GREASE brand & permutation algorithm, `formFactors`, unified `platform_version` across C++ `--fingerprint-platform-version` and JS/CDP metadata, and mobile-OS C++ flag safety.
- Closed cross-timezone `Date.prototype.toString()` / `toDateString()` / `toTimeString()` / `toLocale*String()` and local getter leaks across DST and fractional timezones, expanded `Intl` defaults to `RelativeTimeFormat`/`PluralRules`/`ListFormat`/`Segmenter`/`DisplayNames`, added WebGPU `requestAdapterInfo`, full `AnalyserNode` audio protection, `ScreenOrientation`/`matchMedia` alignment, and synchronous blank-`iframe` realm propagation.
- Extended live fingerprint audit (`live_probe.js` & `env_audit/live.rs`) with `Date.toString()` offset agreement, native `Function.prototype.toString` verification, high-entropy UA-CH `platformVersion`, and WebGPU adapter vendor checks.

## [v5.8.0](docs/releases/v5.8.0.md)

- Removed `@base-ui/react` and `tailwind-merge` from the initial synchronous desktop bundle by migrating Checkbox, Switch, Separator, SegmentedTabs and Toast to lightweight native accessible primitives and dynamically loading `@floating-ui/dom` for Tooltip and Popover.
- Slimmed `LumaBrowse.exe`, `lumactl.exe`, portable ZIP and Windows Setup installer using `rlib`, `opt-level = "s"`, fat LTO, symbol stripping (preserving `panic = "unwind"` and native Windows TLS) and `lzma2/ultra64` installer compression. See [packaged Windows measurements](docs/performance/v5.8.0.json).

## [v5.7.0](docs/releases/v5.7.0.md)

- Scheduled evening roll-call and kernel maintenance by deadline and configuration changes. Coalesced CDP tab updates and removed idle memory scans from the window list.
- Shared memory observations for up to 400 ms across concurrent readers. Added explicit fresh readings over IPC and the authenticated control API.
- Reduced work during initial rendering, window filtering and headless startup. See the [packaged Windows measurements](docs/performance/v5.7.0.json) for per-run results.

## [v5.6.1](docs/releases/v5.6.1.md)

- Decoupled evening roll-call completely from phone sync so desktop `lulu浏览器` and mobile `PocketChat` operate 100% independently with zero cross-device dependency.

## [v5.6.0](docs/releases/v5.6.0.md)

- Added native Rust evening roll-call check-in engine (on-campus & off-campus SMS 2FA, 4-format Cookie exchange, DPAPI credential encryption, zero-key Amap GCJ-02 map picker, dry-run probe, CST background scheduler, vacation skips, optional push notifications, and local `fzu-auto-checkin` import).
- Added encrypted Iroh P2P RPCs (`rollcall.get_status`, `rollcall.sync_config`, `rollcall.trigger`) for seamless Desktop ⇄ Mobile (`PocketChat v4.9.7`) sync and remote triggering.

## [v5.5.0](docs/releases/v5.5.0.md)

- Preserved recovery records across partial restores, isolated downloads and verified backup previews before committing.
- Added regression checks for five parser families and for stale UI updates. See the [desktop code review](docs/reviews/v5.5.0-code-review.md).

## [v5.4.0](docs/releases/v5.4.0.md)

- Split 11 large TypeScript files while retaining routes, shortcuts and test selectors.
- Added command registration checks and shared JSON snapshots for 10 IPC data structures.

## [v5.3.0](docs/releases/v5.3.0.md)

- Split 11 large Rust files by responsibility and added build checks for dependencies, file sizes and safety notes.
- Bound browser shutdown to the spawned process handle and verified the local debugging port and page identity.

## [v5.2.0](docs/releases/v5.2.0.md)

- Reduced process sampling overhead and added authenticated per-process memory reports.
- Added optional background tab freezing, delayed cleanup of closed windows and a measured idle CPU gate.

## [v5.1.0](docs/releases/v5.1.0.md)

- Verified profile consistency in Chrome and Edge, preserved site location permissions and fixed legacy snapshot restoration.
- Removed continuously animated status indicators and stopped forcing the integrated GPU.

## [v3.6.4] - 2026-12-27 (Wave 4 modularization and Windows Setup installer)

- Added a standard Windows direct installer (`LumaBrowse-v3.6.4-Windows-x64-Setup.exe`, Inno Setup 6, 10,041,742 bytes) alongside the portable ZIP: per-user default install (no UAC required), optional custom install path, default Desktop shortcut and Start Menu shortcut with `AppUserModelID` (`dev.lumabrowse.desktop`), Windows Apps & Features uninstall entry, in-place upgrades preserving shortcuts, non-destructive uninstall keeping user profiles/data, and in-app updater `DisplayVersion` sync.
- Decomposed the five largest Rust modules (`core/model`, `sync/ai_quota`, `updater`, `sync/rpc`, `network/proxy_bridge`) into acyclic, single-responsibility submodules (max production file 409 lines; entry `mod.rs` <= 39 lines) with automated architecture & dependency-cycle guards.
- Preserved zero production `.unwrap()` / `.expect()` across all 152 production Rust files, zero AntD dependencies/DOM/CSS, first-screen bundle `662,010 B` (below v3.6.3), 36 matching layout anchors across 3 themes × 4 DPI scales, automated silent installer/upgrade/uninstall verification, and UTF-8 / UTF-16 LE / UTF-16 BE zero-path-leak checks on both `Setup.exe` and `.zip`.

[LumaBrowse-v3.6.4-Windows-x64-Setup.exe](https://github.com/Ararataki-number-one/LumaBrowse/releases/download/v3.6.4/LumaBrowse-v3.6.4-Windows-x64-Setup.exe) · 10041742 bytes · SHA-256 `fe9546c5d59c48bd93a4cb83d42a9bc9be43349d305a155ea8053d46634785cd`

[LumaBrowse-v3.6.4-Windows-x64.zip](https://github.com/Ararataki-number-one/LumaBrowse/releases/download/v3.6.4/LumaBrowse-v3.6.4-Windows-x64.zip) · 11821535 bytes · SHA-256 `d3cfd76940b89928880b2bd211761098de585b756c805390deb6163bddf25a7f` · [SHA256SUMS.txt](https://github.com/Ararataki-number-one/LumaBrowse/releases/download/v3.6.4/SHA256SUMS.txt)

## [v3.6.3] - 2026-12-27 (Wave 3 + 3.1 performance and idle power)

- Reduced initial JS and CSS by 20.0% and the Windows page chunk by 60.3%. Removed the remaining legacy AntD selectors.
- Overlapped database initialization, WebView2 startup and table loading. Cold-start p50 and p95 improved in all three runs for both empty and 1,000-profile libraries. Gains ranged from 3.7% to 9.2%, below the original 15% and 20% targets.
- Sent only changed configuration fields to the desktop renderer. At 1,000 profiles, the Bootstrap payload shrank by 69.3% and median IPC time fell by 64.6%, including reconstruction.
- Measured 71.8% less CPU time and a 20.8% lower sampled peak in private memory across two 10-minute minimized runs per version. All four runs restored the original page.
- Kept scrolling at 12.6 ms p95 for 3,000 profiles. TOTP batching reduced calls by 95% against the previous one-second schedule. Near 8 MiB, decoding already parsed RPC JSON took about 1/750 of the previous time at p95, excluding network transit.
- Passed 140 Rust tests with zero production `.unwrap()` or `.expect()` calls. Full `dist` grew by 21,548 bytes. The portable ZIP shrank by 224,569 bytes, partly from stronger compression. [Benchmark details](docs/performance/v3.6.3-wave3.1.md)

[LumaBrowse-v3.6.3-Windows-x64.zip](https://github.com/Ararataki-number-one/LumaBrowse/releases/download/v3.6.3/LumaBrowse-v3.6.3-Windows-x64.zip) · 11816713 bytes · [SHA256SUMS.txt](https://github.com/Ararataki-number-one/LumaBrowse/releases/download/v3.6.3/SHA256SUMS.txt)

SHA-256 `2222e12b435694aef0bf730bb1563a76531c4aec7680c085b394604154444c16`

## [v3.6.2] - 2026-12-27 (Wave 2 maintenance)

- Publish immutable `lumapocket.cloud.v2` snapshots and manifests only after read-back verification. The desktop still reads v1 backups. Upgrade PocketChat to `v4.9.2-chromium` before sharing v2 snapshots.
- Preview the previous verified snapshot if the current one fails validation. Journal multi-stage restores, roll back interrupted writes and preserve pending local changes across pulls.
- Keep encrypted offline cookies until CDP confirms delivery. Isolate concurrent transfers with the same file name.
- Keep the longest active HTTP 429 cooldown across concurrent responses. Account for multiline SSE usage and interrupted streams. Clear sensitive clipboard text only if the copy is unchanged.
- Verify every original file's SHA-256 after an update rollback. Keep the backups if recovery is incomplete.
- Apply the same `.lpenv` limits to offline and cloud transfers. Raw JSON and gzip each allow 32 MiB, and ciphertext or ASCII armor allows 48 MiB.
- Removed all production `.unwrap()` and `.expect()` calls across 59 Rust source files. Startup errors now provide recovery guidance.

[LumaBrowse-v3.6.2-Windows-x64.zip](https://github.com/Ararataki-number-one/LumaBrowse/releases/download/v3.6.2/LumaBrowse-v3.6.2-Windows-x64.zip) · 12041282 bytes · [SHA256SUMS.txt](https://github.com/Ararataki-number-one/LumaBrowse/releases/download/v3.6.2/SHA256SUMS.txt)

SHA-256 `ad4758cfc2e5edb6523f0d6628753f7650dc325718b6ab38ee628736d225c755`

## [v3.6.1] - 2026-12-27 (Wave 1 maintenance)

- Reuse one QUIC RPC connection per paired device and redial once on reuse failure. Across five loopback runs, the median total for 20 sequential calls fell from 232.53 ms to 3.13 ms (98.65%).
- Removed all 302 production `.unwrap()` calls in the audited modules. Added poisoned-lock recovery, explicit key errors and a regression check.
- Batch AI usage writes every two seconds or 128 updates and flush on normal exit. Trust, settings and credentials still commit immediately.
- Bound concurrency and idle time across proxies, tunnels, file transfers and the local AI gateway. Preserve half-closed streams and clear temporary credential buffers after use.

[LumaBrowse-v3.6.1-Windows-x64.zip](https://github.com/Ararataki-number-one/LumaBrowse/releases/download/v3.6.1/LumaBrowse-v3.6.1-Windows-x64.zip) · 11941287 bytes · [SHA256SUMS.txt](https://github.com/Ararataki-number-one/LumaBrowse/releases/download/v3.6.1/SHA256SUMS.txt)

SHA-256 `8d902c5760fa76566f08c41c6bc356e76a317d9ec73f048902c8cd4490d17aaa`

## [v3.6.0] - 2026-12-27 (LumaPocket Sync v2.0 Phase 5)

- Added model prefix routing, daily request and failover counts, provider-reported token usage, latency metrics and local cooldown controls. The setup guide copies CLI and SDK snippets on request. Provider retry limits remain in force.
- Added opt-in AI account backups with a second age envelope. Restored accounts start disabled. Local gateway tokens and usage history stay on the desktop.
- Paired phones can check up to ten synced proxy routes and open up to six windows in a group. Diagnostics probe four authenticated channels without displacing event subscriptions. Reset retains the event cursor and retries failed checks once.
- Windows update highlights are shown as plain text. Optional install on exit verifies the package and its file manifest, waits for shutdown, then replaces files with rollback on failure and no automatic restart.

## [v3.5.0] - 2026-12-26 (LumaPocket Sync v2.0 Phase 4)

- Added authenticated bidirectional event subscriptions, automatic completion notifications and requester-bound download tickets. PocketChat can send a public link back to its synced desktop browser. Apollo now distinguishes LAN and supported private overlay networks.
- Cloud snapshots now include global credentials, 2FA and deletion records. Confirming restore merges the global vault alongside selected environments. Optional HTTPS auto-backup waits 15 seconds after changes and attempts a final upload at exit. Uploads replace the previous snapshot.
- Added the AI quota panel and optional workbench widget. Probes use documented provider endpoints and response headers. Browser timers are manual. The loopback gateway is off by default and requires a local bearer token and explicit confirmation. Failover requires independently authorized, compatible upstreams in the same group. Respect provider-wide limits and cooldowns.
- Added build-time Rust source-path remapping and UTF-8 / UTF-16 LE / UTF-16 BE privacy checks for binaries and ZIP entries. The Windows build now rejects packages containing local build paths.

## [v3.4.0] - 2026-12-26 (LumaPocket Sync v2.0 Phase 3)

- Added window status, open, close, proxy switching and arrangement for trusted PocketChat peers. The local Control API remains loopback-only. Window summaries omit proxy credentials and strip paths and queries from tab URLs.
- Added Apollo detection and setup links, optional standalone scrcpy installation and launch, and shortcuts in the phone link widget.
- Added opt-in WebDAV and S3-compatible backups. Gzip-compressed snapshots use age v1, and Windows DPAPI protects stored secrets. Uploads enforce the 32 MiB uncompressed JSON limit supported by PocketChat. Restore verifies the snapshot digest and preserves existing desktop fingerprints.
- Snapshot uploads replace the previous copy. Desktop imports credentials attached to selected environments only. The phone's separate global vault remains outside desktop restore.

## [v3.3.0] - 2026-12-26 (LumaPocket Sync v2.0 Phase 2 · Workbench Sync, Resumable AirDrop & Remote Tabs)
- Added dedicated authenticated QUIC blob-transfer ALPN **`/lumapocket/blob/1`** (`src-tauri/src/sync/blob.rs`, zero new Rust dependencies, untrusted peers rejected with QUIC `403` at `after_handshake`): 30-min peer-scoped tickets, path-traversal & Windows reserved-name sanitization, byte-offset resumable downloads (`.luma.part`), and full-file SHA-256 tamper verification.
- Implemented all 6 Phase 2 `/lumapocket/rpc/1` methods (`src-tauri/src/sync/rpc.rs`, `src-tauri/src/sync/workbench_sync.rs`):
  - `download.submit` & `download.status` (phone-submitted video/cloud downloads queued in desktop `TransferManager` with automatic `blobTicketId` & SHA-256 issuance on completion);
  - `file.offer` (bidirectional AirDrop between phone and desktop workbench or isolated `<syncUuid>` directories);
  - `workbench.sync` (bidirectional Bento Sticky Notes with lossless checklist items & `（冲突副本）` conflict copies, Cloud Drive Bookmarks, and Custom Web Tools with tombstone anti-resurrection);
  - `inbox.send` (memory-only clipboard radar & scoped anti-collision delivery that strictly NEVER writes to the Windows system clipboard);
  - `tabs.list` (live phone synced-browser tabs aggregated directly into desktop `Ctrl+K` Command Palette).
- Delivered zero-AntD Phase 2 UI: optional `phone-link` (`手机互联与快传`) Bento desktop widget, dedicated `手机快传` filter tab & one-click `发到手机` button in `TransferQueuePanel`, `Ctrl+K` live `手机实时标签（电脑互通）` group, `PhoneSyncPage` Phase 2 capability grid & scoped anti-collision inbox, and `ProfileDetailDrawer` scoped send-link popover.
- Verified **87 / 87** Rust release tests (`cargo fmt --check`, `cargo clippy --release --all-targets -- -D warnings` 0 warnings), `e2e-v330-phase2-workbench-sync` + `e2e-v320` + `e2e-v310` + `Test-Windows.ps1` (`Observed foreground activations: 0`), cross-repo joint acceptance with Android `PocketChat v4.6.0` (100% PASS), and independent `oil-ui-pro` blind visual review (**9 / 10 PASS**, `0 P0 / 0 P1 / 0 P2`, coordinator review `9.5 / 10`).

## [v3.2.0] - 2026-12-26 (LumaPocket Sync v2.0 Phase 1 · Portable Auto-Updater · Isolated Startup Dashboard)
- Implemented **LumaPocket Sync v2.0 Phase 1** in 100% pure Rust (zero C compiler, zero GPL/AGPL static links): `iroh 1.7.0` with pure-Rust `rustls-rustcrypto` RFC 9001 / RFC 9369 / QUIC Multipath crypto provider, Windows DPAPI-encrypted Ed25519 `SecretKey`, LAN direct + public N0 DNS/Pkarr/Relay discovery, persisted `TrustedPeer` relay & direct addresses, pure-Rust vector SVG QR pairing (`lumapocket://pair/v2?...`) with interactive human confirmation, and strict QUIC `403` handshake rejection for untrusted peers.
- Delivered full Phase 1 `/lumapocket/rpc/1` methods (`device.info`, `env.list`, `env.pull`, `env.push`, `env.handoff_acquire`, `vault.sync`) + encrypted same-IP `/lumapocket/proxy/1` tunnel backed by per-profile `ProxyBridge` with strict SSRF defense, standard `age 0.13.0` + gzip `.lpenv` cross-platform offline export/diff-preview/import (0-byte mutation to desktop 46-item fingerprints), and zero-AntD UI (`PhoneSyncPage`, subtle phone badge & anti-collision banner in `WindowsPage` with 0 extra columns, `ProfileDetailDrawer` handoff, `DataPage` `.lpenv` card).
- Built **Portable In-App Auto-Updater** (`src-tauri/src/updater/mod.rs` + `SettingsPage` Edge-style card + `scripts/Build-Windows.ps1 -Zip` auto-generating `updates/latest.json`): dual-source manifest (`updates/latest.json` + GitHub Releases API fallback), 6s delayed non-blocking silent check, Windows system proxy auto-follow, per-hop HTTPS whitelist validation, dual SHA-256 verification (whole ZIP + internal `SHA256SUMS.txt` + anti-ZipSlip), and `CREATE_NO_WINDOW` atomic hot-swap with automatic `.old` rollback leaving user data & running isolated browsers untouched.
- Added **Isolated Browser Startup Dashboard (`工作台`)** served locally via each profile's own loopback `ProxyBridge` (`http://127.0.0.1:<port>/dashboard.html?t=<32-hex>`, zero extra ports, zero external CDN, zero proxy password leaks, zero Chromium `Preferences` tampering): displays profile identity, live timezone clock, quick AI/anti-detect links, live exit IP & risk score, live in-browser fingerprint/WebRTC/webdriver checks, and 4 expandable telemetry accordions, toggleable in `SettingsPage`.
- Verified **78 / 78** Rust release tests (`cargo fmt --check`, `cargo clippy --release --all-targets -- -D warnings` 0 warnings), real Windows ↔ Android cross-repo `.lpenv` / N0 relay / pairing URI interop, `e2e-v320-sync-updater` + `e2e-v310` + `e2e-v301` + `Test-Windows.ps1` (`Observed foreground activations: 0`), and independent `oil-ui-pro` blind review (**9 / 10 PASS**, `0 P0 / 0 P1`).

## [v3.1.0] - 2026-12-25 (Isolated Modular Personal Workbench · Video & 17-Drive Cloud Downloader)
- Added a crisp top-left dual-space switcher (**「浏览器」 | 「工作台」**) isolating the multi-profile browser manager from a dedicated Personal Workbench desktop space with multi-board support, paper/dots/grid wallpapers, layout presets, and `Ctrl+K` cross-space navigation.
- Built a highly customizable Bento Modular Desktop Canvas (`WorkbenchCanvasPage`, `BentoWidgets`, `WidgetLibraryDrawer`, `useWorkbenchCanvasStore`) supporting drag-and-drop reordering, S (`1×1`) / M (`2×1`) / L (`2×2`) / XL (`4×2`) resizing, inline title editing, 6 restrained OKLCH tone accents, atomic backend layout persistence, and 8 modular widget types (Video Downloader, Cloud Drive Hub, Unified Transfer Queue, multi-instance Sticky Notes, Custom Web/Tool Cards, local `luma-plugin.json` plugin widgets, optional Isolated Profile Launcher, and Clock & Quick Actions).
- Implemented built-in MIT flagship plugin **「视频下载」** (`src-tauri/src/plugins/media_engine.rs` + `VideoDownloaderView.tsx`): pure-Rust orchestration of external `yt-dlp.exe` (with 1-click system-proxy-aware install/update and `CREATE_NO_WINDOW`) + auto-detection of local `FFmpeg` / `Node.js`, multi-site quality/audio/subtitle presets, and RAII `TempCookieFile` zero-overwrite-and-delete bridge for isolated profile Cookies & proxies.
- Implemented built-in MIT flagship plugin **「网盘下载」** (`src-tauri/src/plugins/cloud_drive.rs` + `CloudDriveView.tsx`): automatic share-text and extraction-code recognition across 17+ cloud drives + HTTP direct links & magnets, native Rust streaming downloader with `HEAD` probing, HTTP `Range` (`206`) resume, path-traversal filename sanitization, per-hop RFC 6265 host-scoped Cookie isolation, and bound isolated-profile launch + cloud bookmarks.
- Added Unified Transfer Queue (`src-tauri/src/plugins/transfers.rs` + `TransferQueuePanel.tsx`) shared by both Video Downloader and Cloud Drive Downloader with real-time progress/speed/ETA, monotonic status guard against fast-completion event races, cancel with `.luma.part` cleanup, retry, and reveal-in-Explorer.
- Sanitized build scripts (`src-tauri/build.rs`, `scripts/Build-Windows.ps1`) and docs for public open-source release (zero hardcoded machine paths; supports `LUMA_MINGW_BIN`, `PATH`, and standard MSYS2/MinGW paths).
- Verified **41 / 41** Rust release tests (`cargo fmt --check`, `cargo clippy --release -- -D warnings` 0 warnings), `e2e-v310-workbench.mjs` (real 256 KB loopback HTTP download SHA-256 verified, dead explicit proxy strict isolation verified, 0 AntD, 0 overflow, 0 foreground activations), `e2e-v301-sysproxy-hotfix.mjs` (5/5 PASS), `Test-Windows.ps1` (PASS), and independent `oil-ui-pro` blind visual review (**9 / 10 PASS**, `0 P0 / 0 P1`).

## [v3.0.1] - 2026-12-25 (System Proxy Auto-Follow & UX Hotfix)
- Fixed Direct mode (`本机网络`) in `ProxyBridge` (`src-tauri/src/network/proxy_bridge.rs`) to automatically follow the Windows Registry system proxy (`HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings`, 2s TTL cache, full `ProxyOverride` wildcard/`<local>` bypass, anti-self-loop protection, and graceful direct fallback when the system proxy daemon is offline), while keeping explicitly bound HTTP/SOCKS5 proxy profiles **100% strictly isolated** (zero fallback or leak to system proxy).
- Removed `--disable-blink-features=AutomationControlled` when launching `Fingerprint-Chromium 148` (`is_fp == true`, kept for non-FP system Chrome/Edge), eliminating the top unsupported-flag infobar while preserving native `navigator.webdriver === false` and full 5-site anti-detect scores (Sannysoft `57/57`, CreepJS `0 lies`, IPHey `100%`, BrowserScan `100%`, Zero-Noise Pixelscan `5/5 ALL GREEN`).
- Added a friendly UTF-8 Chinese HTML 502 guidance page in `ProxyBridge` for failed plain HTTP `GET` requests (guiding single-word Ungoogled-Chromium Omnibox input to `https://<word>.com` or `chrome://settings/search` without tampering with Chromium Tracked Prefs).
- Fixed kernel badge version alignment (`resolveActualKernelMeta`) so legacy profiles with stale `browserVersion` under auto UA accurately display `FP-Cr 148`, and clarified direct-mode UI copy/tooltips across the workspace.
- Verified **30 / 30** Rust release tests, `e2e-v301-sysproxy-hotfix.mjs` (5/5 PASS), `security-v29-audit.mjs` (4/4 PASS), `e2e-v30-wave2-full.mjs` (PASS), and `Test-Windows.ps1` (PASS), all with `Observed foreground activations: 0`.

## [v3.0.0] - 2026-12-25 (Zero-AntD Flagship Architecture)
- Completely migrated all 10 pages, modals, sheets, and controls off Ant Design onto `@base-ui/react` + Tailwind CSS v4 (OKLCH) and uninstalled `antd` & `@ant-design/icons` (`0` bytes in `dist/assets/`, `0` `.ant-*` DOM nodes across 10/10 pages).
- Added native Windows 11 DWM `Mica Alt` translucent shell with 3 calibrated OKLCH themes (**Pure Light / Obsidian Dark / Warm Sand**) plus a **Reduce Transparency (Solid Surface)** toggle.
- Cut main entry bundle from `122.22 KiB` down to **`24.39 KB`** (`7.79 KB` gzip; total `dist/assets/` `1,099.09 KB`), driving cold startup P50 down to **`667 ms`**, 1,000-row virtual scroll to **`229.1 FPS`** (`4.6 ms` P95, `0` long frames, `5.9 ms` search P95), and 500-row scroll to **`240 FPS`**.
- Delivered RoxyBrowser + Microsoft Edge UX upgrades: 3-second `QuickCreateModal` with 4 scene presets (`Ctrl+N`), collapsible `系统与工具` sidebar group, streamlined 2-layer toolbar with aggregated `筛选 (N)` popover and inline `代理异常` alert chip, `简洁 / 详细` view mode + `运行置顶` toggle, persistent compact city timezone/resolution in `内核与指纹` (`1380px` & `150% HiDPI` `0px` horizontal scroll, `860×620` zero name truncation), 44px-titlebar-docked `ProfileDetailDrawer` with large tabular 2FA card, Edge 3-tab `DataPage` with accurate shared-kernel disk accounting & locked running-cache indicators, `SettingsPage` 3 visual theme cards + customizable default startup page, `ProjectsPage` error-proxy badges, and 6-slot latency sparkline tracks in `ProxiesPage`.
- Fixed a background `bootstrap` refresh race in `ProfileEditorPage` that could overwrite unsaved form edits, guarded global shortcuts against Base UI toast overlays, and raised `BatchProgressPill` clearance to `68px`.
- Passed **28 / 28** Rust release tests, `Test-Windows.ps1`, and **18 / 18** automated E2E / scale / security / 5-site anti-detect suites (**20 / 20 PASS**, `Observed foreground activations: 0` across every run), earning **9 / 10 (0 P0 / 0 P1)** from dual independent blind visual reviews.

## [v2.15.0] - 2026-12-25 (v2.x Baseline Finale)
- Added lazy-loaded Dual-Window 46-Item Fingerprint Isolation Compare Modal (`FingerprintCompareModal.tsx`, `10.45 kB`): calculates composite isolation score, flags high-risk collisions (shared proxy/IP, identical C++ seed, MAC, device name, 5-tuple cluster), filters by all/collisions/diffs, and provides one-click safe re-randomization preserving name, project, proxy, and Cookies.
- Added unified commercial empty states (`LumaEmptyState.tsx`) across Windows (initial/filtered/trash), Projects, Proxies, Accounts, and Extensions with actionable CTAs.
- Achieved 100% WCAG accessible button name coverage across all 9 pages (`256/256` visible buttons), added restrained `:focus-visible` keyboard focus rings, added global `Escape` overlay fallback + shortcut guard in `AppShell.tsx`, hardened row context menu viewport clamping, and closed v2.14.0 P2 (single unified `重置筛选` button).
- Verified **27 / 27** Rust tests and **16 / 16** full automated suites PASS (`perf-v25` `235.9 FPS` / `handleDrift: -1`, `perf-v213` `148.2 FPS`, `mainEntryKb: 122.22 KiB`, `Observed foreground activations: 0`).

## [v2.14.0] - 2026-12-25
- Added Cross-Profile Domain-Filtered Cookie Transfer (`copy_cookies_between_profiles` + lazy `CookieTransferModal.tsx`): reads live CDP cookies or offline DPAPI queue, filters by comma-separated domains/suffixes/paths, injects live via CDP or stages offline via DPAPI with strict zero-plaintext hygiene across DOM, toasts, and activity logs.
- Added Online `redb` Database Compaction (`Storage::compact_database` + `compact_database` command + `DataPage` UI): reclaims freed B-tree pages with automatic post-compact `redb` + DPAPI integrity verification (measured **`4.03 MB → 572.0 KB`**, `-86.1%` real physical shrinkage).
- Upgraded Named Saved Views in `WindowsPage` to persist all 9 filter & sort dimensions (`status`, `search`, `project`, `tag`, `kernel`, `color`, `quickFilter`, `sortField`, `sortDir`) across both `redb` and `localStorage` (`luma_saved_views_v1`).
- Aligned Local Control API, `lumactl` CLI, and MCP Server with Bearer-authenticated `GET /api/tabs` (`/api/v1/tabs`) and `GET /api/system/integrity` (`/api/v1/system/integrity`), `lumactl tabs` / `lumactl integrity`, and 2 new MCP online tools (`11` total).
- Verified **27 / 27** Rust tests and **15 / 15** automated suites PASS on first sweep (Cold Start **P50 `992 ms`**, 8-round real Chromium **`handleDrift: 0`**, Chromium 148 launch **`452–454 ms`**, 1,000-row scroll **`143.3 FPS`**, `Observed foreground activations: 0`).

## [v2.13.0] - 2026-12-25
- Scaled LumaBrowse end-to-end to **1,000 profiles + 300 DPAPI proxies + 120 DPAPI 2FA accounts (840 live DPAPI ciphertexts)** with zero `O(N²)` regressions.
- Added RAM-only `dpapi_cache` in `Storage` (reusing unchanged ciphertexts across 1,000-profile saves while keeping genuine DPAPI ciphertexts on disk) and lightweight `RawSecretsProjection` in `verify_redb_dpapi_health` (`840/840` live DPAPI decryptions in **`187 ms`**), plus `O(A)` `HashMap` indexing in `batch_save_accounts` and Rust 1,000-scale integrity unit test (`25/25` PASS).
- Extracted lazy-loaded `VirtualWindowsTable` (`React.memo` + 32-slot stateless DOM recycling): achieved **`165.2 FPS`** (`p95FrameMs: 8.5 ms`, `0` long frames, `20` DOM rows) across 1,000 rows while shrinking main entry bundle to **`117.45 KiB`** and moving `vendor-virtual` (`46.66 kB`) off cold start.
- Added `lazyPreloadable` + 1.4s post-startup idle warm-up eliminating React 19's 300ms Suspense reveal throttle, cutting 300-proxy `ProxiesPage` mount to **`88.2 ms`** and 120-TOTP `AccountsPage` mount to **`60.6 ms`** (`0` `--- ---` blank flashes via pre-warmed `totpByAccountId` & native CSS countdown bars).
- Added persistent multi-column header sorting (`default / id / name / lastUsed / created`, `localStorage`-persisted, `6.4–6.9 ms` at 1,000 rows) across both standard and virtual tables; manager footprint at 1,000 scale only **`42.45 MB` RSS / `331` Handles**; `14/14` suites PASS (`Observed foreground activations: 0`).

## [v2.12.0] - 2026-12-25
- Added `Ctrl+K` Live Cross-Window Tab Search & Power Switcher (`list_all_running_tabs` concurrent <=380ms CDP aggregation, filtering `devtools://`/`chrome-extension://`, Enter instant activation with desktop-only window focus, inline close button).
- Optimized Chromium launch pipeline with adaptive short-step CDP backoff (`20..100ms`) and real end-to-end `launchMs` telemetry surfaced in `ProfileDetailDrawer` (`569-668 ms` on real `Fingerprint-Chromium 148`).
- Added compact one-click Quick-Filter Chips (`运行中`, `无代理直连`, `代理异常`, `今日打开`, `已标星`) with live counts, dismissible active-filter pills, and one-click reset in `WindowsPage`.
- Closed v2.11.0 QA items: fixed multi-`Bearer ` cursor loop in `redact_log_field` (with unit test) and dynamic `BatchProgressPill` lift above bottom floating bulk bars (`gapPx=13`, zero overlap).
- Achieved first sub-second cold start (**P50 `915 ms`**), **14.6 ms** 504-profile optimistic click P95 (`3.4 ms` virtual star), and **228.4 FPS** virtual scroll (`4.9 ms` search P95).

## [v2.11.0] - 2026-12-25
- Fixed `BatchProgressPill` 3-state semantics (emerald success / amber partial / coral red error) with instant 100% completion bar and hover-pause auto-clear.
- Added 6-sample proxy probe latency history (`recentLatencies`) with inline micro-sparklines in `ProxiesPage`, plus default `fastest_healthy` smart proxy assignment & batch clone routing with strict all-dead pool rejection.
- Added multi-line operational handoff notes (`multiline_note`, Popover editor with 0 bootstrap reloads) and one-click sanitized clipboard copy (window summary, masked proxy egress, live CDP endpoint).
- Added one-click Data Integrity Health Check (`redb` + live Windows DPAPI decryption probe), safe self-healing auto-repair, and sanitized JSON/CSV activity log exports.
- Code-split browser preview mocks (`mockClient.ts`) and lazy-mounted table popovers: new record **119.18 KiB** main entry, **1247 ms** cold start P50, **22.8 ms** 504-profile optimistic click-to-DOM P95.

## [v2.10.0] - 2026-12-25
- Implemented 504-profile 0ms optimistic UI & incremental Zustand patching with `pendingSelfReasons` echo suppression (click-to-DOM P95 `24.9 ms`, `bootstrapFetchCallsDelta: 0`, automatic rollback).
- Added global cross-page Running Quick-Control topbar Popover, non-blocking floating `BatchProgressPill`, and zero-CLS `RouteSkeleton`.

## [v2.9.0] - 2026-12-25
- Achieved Pixelscan **5/5 ALL GREEN** (`No masking detected`), BrowserScan `100%`, IPHey `100`, Sannysoft `57/57`, CreepJS `0 lies` under UI zero-noise passthrough mode.
- Added non-destructive storage usage breakdown & safe cache pruner (100% Cookie/LocalStorage survival), proxy floating bulk bar, and full-disk + raw `redb` zero-plaintext security audit.

## [v2.8.0] - 2026-12-25
- Added smart batch clone (1->N pairwise-unique fingerprints & zero IP collision), lossless Chromium `Default/Bookmarks` sync + multi-startup-pages, proxy group pills/dedup/bound-profile reverse lookup, and trash physical disk reclamation.

## [v2.7.0] - 2026-12-24
- Hardened concurrent `open_profile` re-entry guard, corrupted `live_session.json` auto-quarantine, dead-proxy pre-open interception, instant `batch_preview_totp`, and `860x620` / 150% HiDPI responsive polish.

## [v2.6.0] - 2026-12-24
- Added 60-account single-transaction DPAPI CSV/TSV import, interactive shortcut recorder with conflict rejection, full-keyboard Windows table navigation, fingerprint conflict auto-align & preset import/export, and running-profile close guard modal.

## [v2.5.0] - 2026-12-24
- Delivered TanStack Virtual 500–3,000+ profile scrolling (`80+ FPS`), 1Hz isolated telemetry store (0 non-running row re-renders), and multi-round Chromium memory/handle leak benchmarks.

## [v2.0.0 - v2.4.0] - 2026-12-23 ~ 2026-12-24
- Complete pure-Rust Tauri v2 architecture from scratch: real external `Fingerprint-Chromium 148` + `Camoucat` C++ engines, `redb` + Windows DPAPI vault, local `ProxyBridge` with zero-restart hot-swap, persistent CDP tabs & Cookie manager, MV3 Extension Hub (Folder + CRX3 + ZipSlip defense), RFC 6238 TOTP vault, Local Control API & MCP server, Win32 DPI window layouts, crash recovery, and lossless v1.2 migration.
