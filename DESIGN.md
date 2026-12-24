# LumaBrowse v2 设计规范

更新：2026-12-25

## 方向
以 RoxyBrowser 4.1.6 浅色通透商业桌面工作台为视觉骨架，结合 Windows 11 无边框桌面质感与 Ant Design v5 工程规范；零商业广告横幅，全量聚焦真实独立内核指纹隔离与多窗口高频管理（用户确认）。

## 品牌资产（不动）
- 品牌标志：蓝青折翼徽标 `BrandLogo` 与品牌名 `LumaBrowse`（中文展示名 `Luma浏览器`）（用户确认）。
- 品牌主色：Luma 晴空蓝 `#1684ff`（仅用于创建窗口主 CTA、当前导航高亮、开关选中态与主操作按钮）（用户确认）。
- 左侧导航空气感底色：浅色主题 `#f4f8ff` 至 `#f6f5ff` 微熏衣草蓝竖向渐变；深色主题 `#0f131c` 至 `#121726` 深岩蓝渐变（用户确认）。
- 运行态环境链：桌面 OS 图标 + 彩虹流动波浪线 + 圆形 SVG 国旗/直连图标 + 快捷切换 `+` 按钮（用户确认）。

## 语义角色
设计变量统一定义在 `src/theme/tokens.ts` 与 `src/theme/global.css`，各页面只消费语义变量与 Ant Design v5 Token，不硬编码散落色值。
- `--luma-bg-canvas`：主工作区纯白/深岩底色，保持大留白与高明度统一（Agent 推断）。
- `--luma-bg-sidebar`：左侧固定导航渐变表面（浅色 212px，窄视口自动收折为 64px）（用户确认）。
- `--luma-bg-subtle`：工具栏输入框、表头与微明度次级面块平涂底色（Agent 推断）。
- `--luma-bg-elevated`：浮层抽屉、命令面板、底部批量操作磨砂条与弹窗表面（Agent 推断）。
- `--luma-border` / `--luma-border-strong`：1px 极淡分隔线与悬浮态边界，禁止重边框框住每个区域（Agent 推断）。
- `--luma-text-primary` / `--luma-text-secondary` / `--luma-text-muted`：正文、次级元数据、弱提示三级可读层级（Agent 推断）。
- `--luma-accent` / `--luma-accent-soft`：主操作按钮、激活导航与焦点高亮（主色面积严格克制在 `<5%`）（Agent 推断）。
- `--luma-success` / `--luma-warning` / `--luma-danger`：运行态绿点与延迟优、中延迟警告、失效或高危删除语义色（Agent 推断）。
- 字体与数字：中文无衬线系统栈 `"Segoe UI Variable Text", "Microsoft YaHei UI", "PingFang SC", sans-serif`；编号、IP、延迟、端口、流量与 TOTP 验证码强制 `tabular-nums` 等宽数字（Agent 推断）。
- 形状与阴影：按钮/输入框圆角 `8px`，卡片与面板圆角 `10px`，弹窗圆角 `12px`；阴影仅用于悬浮批量条、Popover、Drawer 与 Modal（Agent 推断）。
- 动效：`--luma-ease` 与 `150ms–200ms` 轻量过渡，禁止整页重入场动画（Agent 推断）。

## 可用组件
- 基础体系：Ant Design v5（`antd` + `ConfigProvider` 明暗算法）+ `lucide-react` 统一 1.75px 线宽图标 + `@tanstack/react-table` / `Table` 列宽拖拽。
- `src/components/AppShell.tsx`：单层一体化无边框顶栏（左页标、右 `Ctrl+K` / 内核状态 / 明暗切换 / 活动通知 / Win11 `— □ ×`）+ 可折叠侧栏。
- `src/components/BrandLogo.tsx`：品牌 SVG 图标、OS 图标、12 国圆形 SVG 国旗与运行态彩虹波浪环境链 `EnvChainBadge`。
- `src/components/ProfileDetailDrawer.tsx`：窗口右侧实时详情抽屉（46 项指纹摘要、实时流量与热切代理、CDP 实时标签页管理、DPAPI 平台账号与 TOTP、Cookie 管理）。
- `src/components/CommandPalette.tsx`：`Ctrl+K` 全局命令面板。
- `src/components/ActivityDrawer.tsx`：操作日志与告警通知抽屉。

## 样板页面
- `src/pages/WindowsPage.tsx`：商业级主列表页（恢复横幅、状态 Tab、单行工具栏、可拖拽列宽表格、行内改名与备注、底部磨砂批量浮条）。
- `src/pages/ProfileEditorPage.tsx`：3 秒快捷创建 + 折叠 46 项高级指纹 + 右侧固定无裁切实时预览卡 + 底部固定保存栏。

## 用户取舍
- 2026-12-24：完全保留 RoxyBrowser 4.1.6 浅色清爽商业桌面骨架与运行态彩虹波浪环境链（用户确认）。
- 2026-12-24：移除云手机环境、窗口同步器（群控）、团队计费/充值账单及任何商业推广横幅（用户确认）。
- 2026-12-25：顶栏必须为单层一体化无边框标题栏，严禁叠放双层灰条标题栏；Toast 固定于顶部居中，严禁遮挡底部保存按钮（用户确认）。
- 2026-12-25：彻底杜绝 WebView2 假浏览壳展示，全面以真实独立内核（Fingerprint-Chromium / Chrome / Edge / Camoucat）呈现状态与能力（用户确认）。

## 不要做
- 禁止使用浏览器原生 `<select>`、`alert()`、`confirm()` 或双层叠加窗口标题栏。
- 禁止在表格单元格内产生 `A... + 1` 式难看截断；长文本、标签与备注必须完整 Tooltip 并支持无裁切布局。
- 禁止将代理密码、平台账号密码、TOTP 密钥或 API Token 明文写入 DOM 属性、输入框值、日志或导出文件。
- 禁止在任何主视口（`1440x900`、`1280x800`、`960x680`）出现页面级横向溢出（`scrollWidth > clientWidth`）。
