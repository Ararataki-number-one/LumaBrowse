# Changelog

All notable local releases of **LumaBrowse v2.x** (Tauri v2 pure Rust + React 19 + Ant Design v5 + redb + Windows DPAPI) are documented here.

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
