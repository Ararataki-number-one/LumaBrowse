# LumaBrowse v3.0 设计规范（DESIGN.md）

更新：2026-12-25

## 方向
**Linear / Raycast / Arc 现代极简桌面旗舰工作台**，全面采用 **`shadcn/ui` + `@base-ui/react@1.10` + `Tailwind CSS v4` + `coss ui` + Windows 11 原生 DWM `Mica Alt`** 架构（用户拍板确认）。用明度面块分层代替硬线条框格，保持高呼吸感、低视觉噪点、`<5%` 克制主色 CTA、等宽 `tabular-nums` 数据精度，零商业推广横幅与冗余堆叠。

## 品牌资产（不动）
- 品牌标志：蓝青折翼徽标 `BrandLogo` 与品牌名 `LumaBrowse`（中文展示名 `Luma浏览器`）。
- 运行态环境链：桌面 OS 图标 + 彩虹流动波浪线 + 圆形 SVG 国旗/直连图标 + 快捷切换 `+` 按钮 `EnvChainBadge`。
- 100% 真实独立内核（`Fingerprint-Chromium 148` / `Chrome` / `Edge` / `Camoucat`）隔离架构与 Windows DPAPI 硬件级加密，杜绝任何 WebView2 假浏览壳与明文凭据泄漏。

## 三套旗舰 OKLCH 视觉主题 + 降低透明度实色模式
所有设计变量统一声明在 `src/theme/tokens-v3.css`（Tailwind v4 `@theme inline` + 语义 CSS 变量）并在 `html[data-theme="light|dark|warm"]` 与 `html[data-reduce-transparency="true"]` 下切换：
1. **纯净浅色 (`light`)**：半透明 Mica Alt 云母外壳（`--luma-bg-shell`，降透明实色回退 `#F3F4F6`）、悬浮圆角纯白画布 `#FFFFFF`（`--luma-bg-canvas`）配 `1px` 极细边框 `rgba(15,23,42,0.08)`、浅灰平涂槽 `#F4F5F7`（`--luma-bg-subtle`）、深石板钴主色 `#1D4ED8` / 深墨 CTA `#111827`（告别塑料亮蓝）。
2. **曜石深色 (`dark`)**：深邃曜石云母外壳 `#090B10`、悬浮主画布 `#10131A`、浮层 `#161B26` 带 `inset 0 1px 0 rgba(255,255,255,0.07)` 顶部折射高光棱线、高对比 `#F1F5F9` 主字与精调电钴强调色 `#60A5FA`。
3. **暖砂纸感 (`warm`)**：暖砂云母外壳 `#EFE9DD`、温润米瓷主画布 `#FBF8F2`、浅暖平涂槽 `#F2ECE0`、暖褐墨字 `#241E18` / 次文字 `#6B5D4F`、暖铜/暖钴高对比 WCAG AA+ 强调色 `#B45309`（全页严禁任何冷灰/冷蓝漏色）。

## 语义角色与物理手感
- `--luma-bg-shell` / `--luma-bg-canvas` / `--luma-bg-subtle` / `--luma-bg-elevated` / `--luma-bg-hover`
- `--luma-border` / `--luma-border-strong`
- `--luma-text-primary` / `--luma-text-secondary` / `--luma-text-muted`
- `--luma-accent` / `--luma-accent-fg` / `--luma-accent-soft`
- `--luma-success` / `--luma-warning` / `--luma-danger`
- 动效与微交互：统一 `cubic-bezier(0.22, 1, 0.36, 1)`，Base UI `data-[starting-style]` / `data-[ending-style]` 弹簧缩放与淡出、主操作按钮 `active:scale-[0.98]` 触感回弹、清晰键盘 `:focus-visible` 光环。
- 字体与数字：`"Segoe UI Variable Text", "Microsoft YaHei UI", "PingFang SC", sans-serif`；编号、IP、延迟、端口、流量、TOTP 强制 `tabular-nums`。

## 可用组件（`src/components/ui/*` Base UI + coss ui 原语）
- `src/components/ui/button.tsx`、`input.tsx`、`textarea.tsx`、`badge.tsx`、`checkbox.tsx`、`switch.tsx`、`separator.tsx`
- `src/components/ui/dialog.tsx`、`sheet.tsx`、`popover.tsx`、`menu.tsx`、`select.tsx`、`tabs.tsx`、`tooltip.tsx`、`toast.tsx`
- `src/components/AppShell.tsx`：Mica Alt 云母侧栏与一体化无边框顶栏 + 右下圆角浮岛工作区 + 三主题与降低透明度快速切换器。
- `src/components/BrandLogo.tsx`、`LumaEmptyState.tsx`、`ProfileDetailDrawer.tsx`、`CommandPalette.tsx`、`ActivityDrawer.tsx`、`BatchProgressPill.tsx`、`FingerprintCompareModal.tsx`、`CookieTransferModal.tsx`。

## 样板页面
- `src/pages/WindowsPage.tsx`：2 层精炼工作栏（Layer 1 滑动分段 Tab + 命名视图胶囊 + 工具图标组；Layer 2 浅灰平涂搜索 + 紧凑筛选 + 快捷筛选微胶囊 + 排序）、1,000 窗虚拟滚动表格与居中毛玻璃悬浮批量操作岛（Floating Dock）。
- `src/pages/ProfileEditorPage.tsx`：3 秒快捷创建 + 46 项指纹实时预览。

## 不要做
- 禁止使用浏览器原生 `alert()`、`confirm()` 或双层叠加窗口标题栏。
- 禁止在暖砂 (`warm`) 主题下残留任何冷蓝或冷灰硬编码色值。
- 禁止将代理密码、平台账号密码、TOTP 密钥或 API Token 明文写入 DOM 属性、输入框值、日志或导出文件。
- 禁止在任何主视口（`1440x900`、`1280x800`、`860x620`）出现页面级横向溢出（`scrollWidth > clientWidth`）。
