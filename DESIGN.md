# LumaBrowse v3.0 设计规范（DESIGN.md）

更新：2026-12-25（Wave 2 全站 0-AntD + RoxyBrowser & Edge 交互定型）

## 方向
**RoxyBrowser 专业多窗口操作密度 × Microsoft Edge Win11 原生流畅架构**，全站 10/10 页面 100% 脱离 `antd`（`dist/` 0 字节 `antd`），全面采用 **`@base-ui/react@1.10` + `Tailwind CSS v4` + `coss ui` + Windows 11 原生 DWM `Mica Alt`**。用克制明度分层代替重线条框格、极简 2 层工作栏、`<5%` 克制主色 CTA、等宽 `tabular-nums` 数据精度，零商业推广横幅与冗余堆叠。

## 品牌资产（不动）
- 品牌标志：蓝青折翼徽标 `BrandLogo` 与品牌名 `LumaBrowse`（中文展示名 `Luma浏览器`）。
- 运行态环境链：桌面 OS 图标 + 彩虹流动波浪线 + 圆形 SVG 国旗/直连图标（异常代理右侧清晰标注红底 `异常` 微标）+ 快捷切换 `+` 按钮 `EnvChainBadge`。
- 100% 真实独立内核（`Fingerprint-Chromium` / `Chrome` / `Edge` / `Camoucat`）隔离架构与 Windows DPAPI 硬件级加密，杜绝任何 WebView2 假浏览壳与明文凭据泄漏。

## 三套旗舰 OKLCH 视觉主题 + 降低透明度实色模式
所有设计变量统一声明在 `src/theme/tokens-v3.css`（Tailwind v4 `@theme inline` + 语义 CSS 变量）并在 `html[data-theme="light|dark|warm"]` 与 `html[data-reduce-transparency="true"]` 下切换：
1. **纯净浅色 (`light`)**：半透明 Mica Alt 云母外壳（`--luma-bg-shell`，降透明实色回退）、悬浮圆角纯白画布 `#FFFFFF`（`--luma-bg-canvas`）、浅灰平涂槽（`--luma-bg-subtle`）、克制石板黛蓝主控 CTA（`oklch(0.47 0.165 262)`，告别刺眼纯黑块）。
2. **曜石深色 (`dark`)**：Win11 Edge Dark 校准——深邃曜石外壳（`#090B10` 级）与明显抬升主画布（`#121620` 级）+ 顶边折射高光棱线 + `>= 4.5:1` 弱文字对比度，实色模式下保持清晰双层阶。
3. **暖砂纸感 (`warm`)**：暖砂云母外壳、温润米瓷主画布、暖褐墨字、暖琥珀铜 CTA 与暖苔绿健康态（`oklch(0.47 0.085 142)`），全页严禁冷灰、冷蓝、冷薄荷绿漏色。

## 浮层、焦点与空间规则
- **实体不透底浮层 (`--luma-bg-modal-solid`)**：`Dialog`、`Sheet`、`CommandPalette` 全部采用不透明抬升表面 + 较深遮罩，彻底杜绝底表文字或红点徽标透底。
- **抽屉精准停靠**：`Sheet` 严格停靠在 `44px` 自定义标题栏下方（`top: 44px; bottom: 0`），绝不遮挡 Win11 原生 `- □ ×` 窗口按钮与顶栏拖拽区。
- **精准焦点**：`:focus:not(:focus-visible)` 消除鼠标点击残留焦点框，键盘 `Tab` 保留清晰 `:focus-visible` 光环；无边框搜索输入使用 `[data-no-focus-ring]` 彻底杜绝 2px 蓝色原生矩形框。
- **互斥底部浮岛**：任何 `Dialog` 弹窗打开时，底部居中悬浮批量操作岛（`Floating Dock`）通过 `useAnyDialogOpen()` 自动退隐，杜绝双底栏重叠。

## 核心工作流与页面体系（10/10 零 AntD）
- `AppShell.tsx`：Edge 可折叠侧栏（顶部 5 个高频工作区 + 底部可折叠持久化「系统与工具」），精简顶栏留出宽裕 Win11 拖拽区，单入口外观切换器含 4 主题与降低透明度开关，收起侧栏仅保留 1 枚展开按钮。
- `ProfileEditorPage.tsx`（二级配置工作区标杆）：成熟三栏设置工作区——左侧固定目录锚点栏（`常用配置` / `深度与进阶` + 状态点与扩展计数，窄屏自动降级顶部横向跳转条）+ 中央独立滚动舒展表单（平衡 3 列内核行、全宽代理与双列 46 项高级指纹）+ 右侧固定统一体检与实时环境摘要栏，全面以留白与微明度面块（`bg-subtle`）分层替代框套框。
- `SettingsPage.tsx`：双栏成熟设置工作区——左侧固定分区目录锚点 + 中央无外框清爽画布分组、3 张大型主题预览卡、降低透明度、启动默认页、关闭护栏、快捷键录制器与日志表。
- `QuickCreateModal.tsx`：`+ 创建窗口` (`Ctrl+N`) 与 `快速创建` 3 秒极速创建弹窗（无框微明度场景与出口策略卡 + 清晰单选勾点 + 底部直达完整 46 项指纹配置页）。
- `WindowsPage.tsx` & `VirtualWindowsTable.tsx`：2 层紧凑工作栏（Layer 1 状态分段 + 视图胶囊 + `简洁/详细` 切换 + `运行置顶` + 排列/列设置/虚拟滚动；Layer 2 搜索 + 项目 + 聚合 `筛选 (N)` 弹层 + 代理异常即时芯片 + 排序），分页与 1,000 窗虚拟滚动视觉 100% 统一。
- `ProfileDetailDrawer.tsx`：停靠式侧抽屉，去框降噪层次（状态微点体检清单、纯画布双列参数表、时间机器快照下沉至总览末尾），`账号与 Cookie` 顶部常驻醒目 2FA 大字号倒计时卡片与一键复制账号/密码/2FA/直开登录页。
- `FingerprintCompareModal.tsx` / `LiveAiViewerModal.tsx` / `ActivityDrawer.tsx` / `ShortcutsHelpModal.tsx` / 代理与平台账号编辑及批量弹窗：统一显式字段标签、微明度面块分组与克制中性快捷键芯片。
- `DataPage.tsx`：Edge 3 分段结构（`健康体检与瘦身` | `备份与恢复` | `迁移与导入导出`）。
- `ProjectsPage.tsx`（含每项目异常代理告警数）、`ProxiesPage.tsx`、`AccountsPage.tsx`、`ExtensionsPage.tsx`、`KernelsPage.tsx`、`ApiMcpPage.tsx`。

## 不要做
- 禁止重新引入 `antd` / `@ant-design/icons` 或任何重型 CSS-in-JS 组件库。
- 禁止使用浏览器原生 `alert()`、`confirm()` 或双层叠加窗口标题栏。
- 禁止在暖砂 (`warm`) 主题下残留任何冷蓝、冷薄荷或冷灰硬编码色值。
- 禁止将代理密码、平台账号密码、TOTP 密钥或 API Token 明文写入 DOM 属性、日志或导出文件。
- 禁止在任何主视口（`1440x900`、`1280x800`、`860x620`）出现页面级横向溢出（`scrollWidth > clientWidth`）。
