import React, { Suspense, lazy, useEffect, useMemo, useState } from 'react';
import {
  Bell,
  Check,
  Copy,
  Cpu,
  Database,
  FolderKanban,
  Globe,
  KeyRound,
  Keyboard,
  LayoutGrid,
  Minus,
  Moon,
  Palette,
  PanelLeftClose,
  PanelLeftOpen,
  Plus,
  Puzzle,
  Search,
  Settings,
  ShieldCheck,
  Sparkles,
  Square,
  Sun,
  Terminal,
  X,
} from 'lucide-react';
import { api } from '../api/client';
import type { ThemeMode } from '../api/types';
import { useAppStore, type NavPage } from '../store/useAppStore';
import { cn } from '../lib/cn';
import { isEditableElement, matchesShortcut, resolveShortcuts } from '../utils/shortcuts';
import { BrandLogo } from './BrandLogo';
import { Popover, Separator, Switch, Tooltip, toast } from './ui';

const RunningQuickControl = lazy(() =>
  import('./RunningQuickControl').then((m) => ({ default: m.RunningQuickControl }))
);

const PAGE_TITLES: Record<NavPage, string> = {
  windows: '浏览器窗口',
  create: '创建 / 编辑窗口',
  projects: '项目管理',
  proxies: '代理 IP',
  accounts: '平台账号',
  extensions: '扩展库',
  kernels: '内核中心',
  api: 'API & AI MCP',
  data: '数据管理',
  settings: '软件设置',
};

interface NavItemDef {
  key: NavPage;
  label: string;
  icon: React.ReactNode;
  badge?: string | number;
  badgeRunning?: boolean;
}

const THEME_SWATCHES: Array<{
  mode: ThemeMode;
  label: string;
  desc: string;
  shellBg: string;
  canvasBg: string;
  accentBg: string;
}> = [
  {
    mode: 'light',
    label: '纯净浅色',
    desc: '云母浅灰 + 纯白画布',
    shellBg: '#ECEFF3',
    canvasBg: '#FFFFFF',
    accentBg: '#1D4ED8',
  },
  {
    mode: 'dark',
    label: '曜石深色',
    desc: '深邃曜石 + 折射高光',
    shellBg: '#090B10',
    canvasBg: '#141923',
    accentBg: '#60A5FA',
  },
  {
    mode: 'warm',
    label: '暖砂纸感',
    desc: '温润米瓷 + 暖铜点缀',
    shellBg: '#EAE2D3',
    canvasBg: '#FBF8F2',
    accentBg: '#B45309',
  },
  {
    mode: 'system',
    label: '跟随系统',
    desc: '自动匹配 Windows 明暗',
    shellBg: 'linear-gradient(135deg, #ECEFF3 50%, #10131A 50%)',
    canvasBg: 'linear-gradient(135deg, #FFFFFF 50%, #1B2230 50%)',
    accentBg: '#64748B',
  },
];

export const AppShell: React.FC<{ children: React.ReactNode }> = ({ children }) => {
  const [quickRunOpen, setQuickRunOpen] = useState(false);
  const [appearanceOpen, setAppearanceOpen] = useState(false);

  const page = useAppStore((s) => s.page);
  const editingProfileId = useAppStore((s) => s.editingProfileId);
  const sidebarCollapsed = useAppStore((s) => s.sidebarCollapsed);
  const windowMaximized = useAppStore((s) => s.windowMaximized);
  const resolvedTheme = useAppStore((s) => s.resolvedTheme);
  const resolvedDark = useAppStore((s) => s.resolvedDark);
  const reduceTransparency = useAppStore((s) => s.reduceTransparency);
  const themePref = useAppStore((s) => s.bootstrap?.prefs.theme ?? 'light');
  const version = useAppStore((s) => s.bootstrap?.version ?? '3.0.0');
  const prefsShortcuts = useAppStore((s) => s.bootstrap?.prefs.shortcuts);
  const detectedEngines = useAppStore((s) => s.bootstrap?.detectedEngines);
  const controlApiRunning = useAppStore((s) => Boolean(s.bootstrap?.controlApi.running));
  const activeProfilesCount = useAppStore((s) => {
    const list = s.bootstrap?.profiles;
    if (!list) return 0;
    let cnt = 0;
    for (let i = 0; i < list.length; i++) {
      if (list[i].trashed === 0 && !list[i].archived) cnt += 1;
    }
    return cnt;
  });
  const runningCount = useAppStore((s) => s.bootstrap?.running.length ?? 0);
  const routesCount = useAppStore((s) => s.bootstrap?.routes.length ?? 0);
  const accountsCount = useAppStore((s) => s.bootstrap?.accounts.length ?? 0);
  const extensionsCount = useAppStore((s) => s.bootstrap?.extensions.length ?? 0);
  const unreadActivities = useAppStore((s) => s.bootstrap?.unreadActivities ?? 0);

  const setPage = useAppStore((s) => s.setPage);
  const openCreateProfile = useAppStore((s) => s.openCreateProfile);
  const setCommandPaletteOpen = useAppStore((s) => s.setCommandPaletteOpen);
  const setActivityDrawerOpen = useAppStore((s) => s.setActivityDrawerOpen);
  const setShortcutsHelpOpen = useAppStore((s) => s.setShortcutsHelpOpen);
  const setCloseGuardOpen = useAppStore((s) => s.setCloseGuardOpen);
  const setSidebarCollapsed = useAppStore((s) => s.setSidebarCollapsed);
  const setThemeMode = useAppStore((s) => s.setThemeMode);
  const setReduceTransparency = useAppStore((s) => s.setReduceTransparency);

  const shortcuts = useMemo(() => resolveShortcuts(prefsShortcuts), [prefsShortcuts]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (document.body.dataset.lumaRecordingShortcut === '1') return;
      const editable = isEditableElement(e.target);

      if (e.key === 'Escape') {
        const openPopup = document.querySelector(
          '.ant-select-dropdown:not(.ant-select-dropdown-hidden), .ant-dropdown:not(.ant-dropdown-hidden), .ant-popover:not(.ant-popover-hidden)'
        );
        if (openPopup) return;
        const modals = Array.from(
          document.querySelectorAll<HTMLElement>('.ant-modal-wrap')
        ).filter((m) => window.getComputedStyle(m).display !== 'none');
        if (modals.length > 0) {
          const topModal = modals[modals.length - 1];
          if (!topModal.contains(document.activeElement)) {
            const closeBtn = topModal.querySelector<HTMLButtonElement>('.ant-modal-close');
            if (closeBtn) {
              e.preventDefault();
              closeBtn.click();
            }
          }
          return;
        }
        const drawers = Array.from(document.querySelectorAll<HTMLElement>('.ant-drawer-open'));
        if (drawers.length > 0) {
          const topDrawer = drawers[drawers.length - 1];
          if (!topDrawer.contains(document.activeElement)) {
            const closeBtn = topDrawer.querySelector<HTMLButtonElement>('.ant-drawer-close');
            if (closeBtn) {
              e.preventDefault();
              closeBtn.click();
            }
          }
          return;
        }
      }

      if (matchesShortcut(e, shortcuts.commandPalette)) {
        e.preventDefault();
        setCommandPaletteOpen(true);
        return;
      }
      if (matchesShortcut(e, shortcuts.toggleTheme)) {
        e.preventDefault();
        void setThemeMode(resolvedDark ? 'light' : 'dark');
        return;
      }
      if (editable) return;
      const hasOpenOverlay =
        Array.from(document.querySelectorAll<HTMLElement>('.ant-modal-wrap')).some(
          (m) => window.getComputedStyle(m).display !== 'none'
        ) ||
        document.querySelector('.ant-drawer-open') !== null ||
        document.querySelector('[role="dialog"]') !== null;
      if (hasOpenOverlay) return;

      if (matchesShortcut(e, shortcuts.newProfile)) {
        e.preventDefault();
        openCreateProfile();
      } else if (matchesShortcut(e, shortcuts.focusSearch)) {
        e.preventDefault();
        if (page !== 'windows') setPage('windows');
        window.setTimeout(() => {
          const el = document.querySelector<HTMLInputElement>('[data-testid="windows-search-input"]');
          if (el) {
            el.focus();
            el.select();
          }
        }, 40);
      } else if (matchesShortcut(e, shortcuts.arrangeGrid)) {
        e.preventDefault();
        void api
          .arrangeWindows('grid')
          .then((moved) => {
            if (moved > 0) {
              toast.success(`已按网格排布 ${moved} 个运行中的独立窗口`);
            } else {
              toast.info('当前暂无运行中的浏览器窗口');
            }
          })
          .catch((err) => toast.error(String(err)));
      } else if (matchesShortcut(e, shortcuts.shortcutsHelp)) {
        e.preventDefault();
        setShortcutsHelpOpen(true);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    openCreateProfile,
    page,
    resolvedDark,
    setCommandPaletteOpen,
    setPage,
    setShortcutsHelpOpen,
    setThemeMode,
    shortcuts,
  ]);

  const handleCloseButtonClick = async () => {
    const boot = useAppStore.getState().bootstrap;
    const behavior = boot?.prefs.closeBehavior || 'ask';
    const runningNow = boot?.running.length ?? 0;
    if (behavior === 'tray') {
      await api.windowHideToTray();
      toast.info('主控台已收起至系统托盘，隔离窗口继续运行');
      return;
    }
    if (behavior === 'ask' && runningNow > 0) {
      setCloseGuardOpen(true);
      return;
    }
    await api.windowClose();
  };

  const detectedChromium = detectedEngines?.find((e) => e.family === 'chromium');
  const detectedCamoucat = detectedEngines?.find((e) => e.family === 'camoucat');
  const kernelReady = Boolean(detectedChromium?.available || detectedCamoucat?.available);
  const readyKernelLabel = detectedChromium?.available
    ? detectedChromium.isFingerprintPatched
      ? `FP-Chromium ${detectedChromium.version.split('.')[0] || ''}`.trim()
      : `${detectedChromium.detectedName || 'Chromium'} ${detectedChromium.version.split('.')[0] || ''}`.trim()
    : detectedCamoucat?.available
      ? `Camoucat ${detectedCamoucat.version}`
      : '未安装内核';

  const navGroup1: NavItemDef[] = [
    {
      key: 'windows',
      label: '浏览器窗口',
      icon: <LayoutGrid size={15} strokeWidth={1.7} />,
      badge: runningCount > 0 ? `${runningCount}/${activeProfilesCount}` : activeProfilesCount,
      badgeRunning: runningCount > 0,
    },
    {
      key: 'projects',
      label: '项目管理',
      icon: <FolderKanban size={15} strokeWidth={1.7} />,
    },
  ];

  const navGroup2: NavItemDef[] = [
    {
      key: 'proxies',
      label: '代理 IP',
      icon: <Globe size={15} strokeWidth={1.7} />,
      badge: routesCount > 0 ? routesCount : undefined,
    },
    {
      key: 'accounts',
      label: '平台账号',
      icon: <KeyRound size={15} strokeWidth={1.7} />,
      badge: accountsCount > 0 ? accountsCount : undefined,
    },
    {
      key: 'extensions',
      label: '扩展库',
      icon: <Puzzle size={15} strokeWidth={1.7} />,
      badge: extensionsCount > 0 ? extensionsCount : undefined,
    },
  ];

  const navGroup3: NavItemDef[] = [
    {
      key: 'kernels',
      label: '内核中心',
      icon: <Cpu size={15} strokeWidth={1.7} />,
    },
    {
      key: 'api',
      label: 'API & AI MCP',
      icon: <Terminal size={15} strokeWidth={1.7} />,
      badge: controlApiRunning ? 'ON' : undefined,
      badgeRunning: controlApiRunning,
    },
    {
      key: 'data',
      label: '数据管理',
      icon: <Database size={15} strokeWidth={1.7} />,
    },
    {
      key: 'settings',
      label: '软件设置',
      icon: <Settings size={15} strokeWidth={1.7} />,
    },
  ];

  const renderNavItem = (item: NavItemDef) => {
    const active = page === item.key;
    const btn = (
      <button
        key={item.key}
        type="button"
        data-nav={item.key}
        aria-label={item.label}
        aria-current={active ? 'page' : undefined}
        onClick={() => setPage(item.key)}
        className={cn(
          'group relative flex w-full items-center gap-2.5 rounded-[8px] text-[12.5px] font-medium',
          'transition-[background-color,color] duration-140 ease-[var(--luma-ease)] cursor-pointer select-none',
          sidebarCollapsed ? 'h-9 justify-center px-0' : 'h-8 px-2.5',
          active
            ? 'bg-canvas text-ink shadow-[0_1px_2px_rgba(0,0,0,0.05)] border border-hairline'
            : 'text-ink-secondary border border-transparent hover:bg-hover/70 hover:text-ink'
        )}
      >
        {active && !sidebarCollapsed && (
          <span
            aria-hidden="true"
            className="absolute left-0 top-1.5 bottom-1.5 w-[2.5px] rounded-full bg-accent"
          />
        )}
        <span
          className={cn(
            'inline-flex shrink-0 items-center transition-colors',
            active ? 'text-accent' : 'text-ink-muted group-hover:text-ink-secondary'
          )}
        >
          {item.icon}
        </span>
        {!sidebarCollapsed && (
          <>
            <span className="flex-1 truncate text-left">{item.label}</span>
            {item.badge !== undefined && (
              <span
                className={cn(
                  'tabular-nums rounded-[5px] px-1.5 py-[1px] text-[10.5px] font-semibold',
                  item.badgeRunning
                    ? 'bg-success-soft text-success'
                    : 'bg-subtle text-ink-muted'
                )}
              >
                {item.badge}
              </span>
            )}
          </>
        )}
      </button>
    );
    return sidebarCollapsed ? (
      <Tooltip key={item.key} content={item.label} side="right">
        {btn}
      </Tooltip>
    ) : (
      btn
    );
  };

  const pageTitle =
    page === 'create'
      ? editingProfileId > 0
        ? `编辑窗口 #${editingProfileId}`
        : '创建浏览器窗口'
      : PAGE_TITLES[page];

  const appearanceContent = (
    <div data-testid="appearance-popover" className="w-[262px] flex flex-col gap-3">
      <div>
        <div className="text-[12px] font-semibold text-ink">界面主题</div>
        <div className="text-[11px] text-ink-muted mt-0.5">
          基于 OKLCH 感知色域与 Win11 Mica Alt 云母材质
        </div>
      </div>

      <div className="grid grid-cols-2 gap-1.5">
        {THEME_SWATCHES.map((sw) => {
          const active = themePref === sw.mode;
          return (
            <button
              key={sw.mode}
              type="button"
              data-testid={`theme-opt-${sw.mode}`}
              onClick={() => void setThemeMode(sw.mode)}
              className={cn(
                'flex flex-col gap-1.5 rounded-[9px] border p-2 text-left transition-all cursor-pointer',
                active
                  ? 'border-accent bg-accent-soft/60'
                  : 'border-hairline bg-subtle/60 hover:border-strong hover:bg-hover/60'
              )}
            >
              <div className="flex items-center justify-between gap-1">
                <div
                  className="flex h-5 w-9 overflow-hidden rounded-[5px] border border-strong/40"
                  style={{ background: sw.shellBg }}
                >
                  <div className="w-2.5 h-full" />
                  <div
                    className="flex-1 mt-1 rounded-tl-[3px] relative"
                    style={{ background: sw.canvasBg }}
                  >
                    <span
                      className="absolute bottom-1 right-1 h-1.5 w-1.5 rounded-full"
                      style={{ background: sw.accentBg }}
                    />
                  </div>
                </div>
                {active && <Check className="h-3.5 w-3.5 text-accent shrink-0" />}
              </div>
              <div>
                <div className="text-[12px] font-semibold text-ink leading-tight">{sw.label}</div>
                <div className="text-[10.5px] text-ink-muted leading-tight mt-0.5 truncate">
                  {sw.desc}
                </div>
              </div>
            </button>
          );
        })}
      </div>

      <Separator />

      <div className="flex items-center justify-between gap-3">
        <div className="min-w-0">
          <div className="text-[12px] font-medium text-ink">降低透明度（实色表面）</div>
          <div className="text-[11px] text-ink-muted leading-snug mt-0.5">
            关闭 Mica Alt 透明与毛玻璃，提升低光对比度
          </div>
        </div>
        <Switch
          size="sm"
          aria-label="降低透明度"
          data-testid="toggle-reduce-transparency"
          checked={reduceTransparency}
          onCheckedChange={(v) => void setReduceTransparency(v)}
        />
      </div>
    </div>
  );

  return (
    <div
      data-testid="luma-shell"
      className="luma-shell flex h-screen w-screen overflow-hidden bg-shell text-ink"
    >
      {/* Left Mica Alt Sidebar */}
      <aside
        className={cn(
          'flex h-full shrink-0 flex-col bg-transparent overflow-hidden',
          'transition-[width] duration-180 ease-[var(--luma-ease)]',
          sidebarCollapsed ? 'w-[60px]' : 'w-[214px]'
        )}
      >
        <div
          className={cn(
            'flex h-[44px] shrink-0 items-center',
            sidebarCollapsed ? 'justify-center px-2' : 'justify-between px-3.5'
          )}
          data-tauri-drag-region
        >
          <div className="inline-flex items-center gap-2 min-w-0" data-tauri-drag-region>
            <BrandLogo size={24} />
            {!sidebarCollapsed && (
              <span className="truncate text-[14.5px] font-bold tracking-[-0.025em] text-ink">
                Luma浏览器
              </span>
            )}
          </div>
          {!sidebarCollapsed && (
            <Tooltip content="收起侧栏">
              <button
                type="button"
                aria-label="收起侧栏"
                onClick={() => setSidebarCollapsed(true)}
                className="inline-flex h-6 w-6 items-center justify-center rounded-[6px] text-ink-muted hover:bg-hover hover:text-ink transition-colors cursor-pointer"
              >
                <PanelLeftClose size={14} />
              </button>
            </Tooltip>
          )}
        </div>

        {/* Restrained Flagship Primary CTA */}
        <div className={cn('shrink-0 pb-2.5 pt-1', sidebarCollapsed ? 'px-2.5' : 'px-3')}>
          <Tooltip content={sidebarCollapsed ? '创建窗口 (Ctrl+N)' : undefined} side="right">
            <button
              type="button"
              aria-label="创建窗口"
              data-testid="sidebar-create-btn"
              onClick={openCreateProfile}
              className={cn(
                'flex w-full items-center justify-center gap-1.5 rounded-[9px] bg-cta text-cta-fg font-medium',
                'shadow-[var(--luma-inset-highlight)] transition-[background-color,transform] duration-140',
                'hover:bg-cta-hover active:scale-[0.98] cursor-pointer select-none',
                sidebarCollapsed ? 'h-8 px-0' : 'h-8 px-3 text-[12.5px]'
              )}
            >
              <Plus size={15} strokeWidth={2.3} />
              {!sidebarCollapsed && (
                <>
                  <span className="flex-1 text-left">创建窗口</span>
                  <kbd className="rounded-[4px] bg-white/12 px-1 py-0 text-[10px] font-mono opacity-80">
                    {shortcuts.newProfile}
                  </kbd>
                </>
              )}
            </button>
          </Tooltip>
        </div>

        {/* Nav Scroll Area */}
        <nav
          aria-label="主导航"
          className={cn(
            'flex-1 min-h-0 overflow-y-auto flex flex-col gap-0.5',
            sidebarCollapsed ? 'px-2' : 'px-2.5'
          )}
        >
          {navGroup1.map(renderNavItem)}
          <div className="my-2 mx-1 h-px bg-hairline" />
          {!sidebarCollapsed && (
            <div className="px-2.5 pb-1 text-[10.5px] font-semibold tracking-wider text-ink-muted uppercase">
              资产与隔离
            </div>
          )}
          {navGroup2.map(renderNavItem)}
          <div className="my-2 mx-1 h-px bg-hairline" />
          {!sidebarCollapsed && (
            <div className="px-2.5 pb-1 text-[10.5px] font-semibold tracking-wider text-ink-muted uppercase">
              内核与自动化
            </div>
          )}
          {navGroup3.map(renderNavItem)}
        </nav>

        {/* Sidebar Footer */}
        <div className={cn('shrink-0 py-2.5', sidebarCollapsed ? 'px-2' : 'px-2.5')}>
          {sidebarCollapsed ? (
            <Tooltip content="展开侧栏" side="right">
              <button
                type="button"
                aria-label="展开侧栏"
                onClick={() => setSidebarCollapsed(false)}
                className="flex h-8 w-full items-center justify-center rounded-[8px] text-ink-secondary hover:bg-hover hover:text-ink transition-colors cursor-pointer"
              >
                <PanelLeftOpen size={15} />
              </button>
            </Tooltip>
          ) : (
            <div className="rounded-[10px] bg-canvas/75 border border-hairline px-2.5 py-2 flex flex-col gap-1">
              <div className="flex items-center justify-between gap-2 text-[11px]">
                <span className="inline-flex items-center gap-1.5 font-medium text-ink-secondary">
                  <ShieldCheck size={12.5} className="text-success shrink-0" />
                  <span>DPAPI 硬件加密</span>
                </span>
                <span className="tabular-nums text-ink-muted font-mono text-[10.5px]">
                  v{version}
                </span>
              </div>
              <div className="flex items-center justify-between gap-2 text-[11px]">
                <span className="truncate text-ink-muted">{readyKernelLabel}</span>
                <span className="tabular-nums font-semibold text-ink shrink-0">
                  {runningCount} 运行
                </span>
              </div>
            </div>
          )}
        </div>
      </aside>

      {/* Right Main Column: Unified Frameless Titlebar + Floating Rounded Work Canvas */}
      <div className="flex flex-1 min-w-0 min-h-0 flex-col overflow-hidden">
        <header
          data-tauri-drag-region
          onDoubleClick={() => {
            void api.windowToggleMaximize();
          }}
          className="flex h-[44px] shrink-0 items-center justify-between gap-2 pl-2 pr-0 select-none"
        >
          <div className="flex items-center gap-2 min-w-0" data-tauri-drag-region>
            {sidebarCollapsed && (
              <Tooltip content="展开侧栏">
                <button
                  type="button"
                  aria-label="展开侧栏"
                  onClick={() => setSidebarCollapsed(false)}
                  className="inline-flex h-7 w-7 items-center justify-center rounded-[7px] text-ink-secondary hover:bg-hover hover:text-ink transition-colors cursor-pointer"
                >
                  <PanelLeftOpen size={15} />
                </button>
              </Tooltip>
            )}
            <span
              data-tauri-drag-region
              className="truncate text-[13.5px] font-semibold tracking-[-0.015em] text-ink"
            >
              {pageTitle}
            </span>
            {page === 'windows' && (
              <span
                data-tauri-drag-region
                className="hidden sm:inline-flex items-center rounded-full bg-canvas/70 border border-hairline px-2 py-0.5 text-[11px] font-medium text-ink-secondary tabular-nums whitespace-nowrap"
              >
                {activeProfilesCount} 环境 · {runningCount} 运行
              </span>
            )}
          </div>

          <div className="flex items-center gap-1.5 shrink-0">
            {runningCount > 0 && (
              <Popover
                open={quickRunOpen}
                onOpenChange={setQuickRunOpen}
                align="end"
                side="bottom"
                className="p-0 overflow-hidden"
                trigger={
                  <button
                    type="button"
                    data-testid="topbar-running-pill"
                    aria-label="运行中窗口速控"
                    className="inline-flex h-7 items-center gap-1.5 rounded-full bg-success-soft border border-success/25 px-2.5 text-[11.5px] font-semibold text-success hover:brightness-95 transition-all cursor-pointer tabular-nums"
                  >
                    <span className="h-1.5 w-1.5 rounded-full bg-success animate-pulse" />
                    <span>{runningCount} 运行中</span>
                  </button>
                }
                content={
                  <Suspense fallback={null}>
                    <RunningQuickControl onDismiss={() => setQuickRunOpen(false)} />
                  </Suspense>
                }
              />
            )}

            <button
              type="button"
              data-testid="topbar-cmd-k"
              aria-label="打开命令面板"
              onClick={() => setCommandPaletteOpen(true)}
              className="inline-flex h-7 items-center gap-1.5 rounded-[8px] bg-canvas/80 border border-hairline px-2 text-[11.5px] text-ink-secondary hover:border-strong hover:bg-canvas hover:text-ink transition-colors cursor-pointer"
            >
              <Search size={12.5} className="text-ink-muted shrink-0" />
              <span className="hidden md:inline">命令面板</span>
              <kbd
                data-testid="topbar-cmd-k-badge"
                className="tabular-nums rounded-[4px] bg-subtle border border-hairline px-1 py-0 font-mono text-[10.5px] text-ink-muted"
              >
                {shortcuts.commandPalette}
              </kbd>
            </button>

            <Tooltip content="前往内核中心管理 Fingerprint-Chromium 与 Camoucat">
              <button
                type="button"
                data-testid="topbar-kernel-pill"
                aria-label="内核中心状态"
                onClick={() => setPage('kernels')}
                className="hidden lg:inline-flex h-7 items-center gap-1.5 rounded-[8px] bg-canvas/75 border border-hairline px-2 text-[11.5px] text-ink-secondary hover:border-strong hover:bg-canvas hover:text-ink transition-colors cursor-pointer"
              >
                <span
                  className={cn(
                    'h-1.5 w-1.5 rounded-full shrink-0',
                    kernelReady ? 'bg-success' : 'bg-danger'
                  )}
                />
                <span className="max-w-[130px] truncate">{readyKernelLabel}</span>
              </button>
            </Tooltip>

            {/* 3-Theme & Reduce Transparency Appearance Switcher */}
            <Popover
              open={appearanceOpen}
              onOpenChange={setAppearanceOpen}
              align="end"
              side="bottom"
              trigger={
                <button
                  type="button"
                  data-testid="topbar-appearance-btn"
                  aria-label="外观与主题设置"
                  className={cn(
                    'inline-flex h-7 items-center gap-1 rounded-[7px] px-1.5 text-[11.5px] font-medium text-ink-secondary',
                    'hover:bg-hover hover:text-ink transition-colors cursor-pointer',
                    appearanceOpen && 'bg-hover text-ink'
                  )}
                >
                  <Palette size={14} />
                  <span className="hidden xl:inline">
                    {resolvedTheme === 'warm'
                      ? '暖砂'
                      : resolvedTheme === 'dark'
                        ? '曜石'
                        : '浅色'}
                  </span>
                </button>
              }
              content={appearanceContent}
            />

            <Tooltip content={resolvedDark ? '快速切换浅色模式' : '快速切换曜石深色'}>
              <button
                type="button"
                data-testid="topbar-theme-toggle"
                aria-label="切换明暗主题"
                onClick={() => void setThemeMode(resolvedDark ? 'light' : 'dark')}
                className="inline-flex h-7 w-7 items-center justify-center rounded-[7px] text-ink-secondary hover:bg-hover hover:text-ink transition-colors cursor-pointer"
              >
                {resolvedDark ? (
                  <Sun size={14} />
                ) : resolvedTheme === 'warm' ? (
                  <Sparkles size={14} />
                ) : (
                  <Moon size={14} />
                )}
              </button>
            </Tooltip>

            <Tooltip content={`键盘快捷键速查 (${shortcuts.shortcutsHelp})`}>
              <button
                type="button"
                data-testid="topbar-shortcuts-btn"
                aria-label="键盘快捷键速查"
                onClick={() => setShortcutsHelpOpen(true)}
                className="inline-flex h-7 w-7 items-center justify-center rounded-[7px] text-ink-secondary hover:bg-hover hover:text-ink transition-colors cursor-pointer"
              >
                <Keyboard size={14} />
              </button>
            </Tooltip>

            <Tooltip content="操作日志与运行通知">
              <button
                type="button"
                data-testid="topbar-activity-btn"
                aria-label="打开操作日志"
                onClick={() => setActivityDrawerOpen(true)}
                className="relative inline-flex h-7 w-7 items-center justify-center rounded-[7px] text-ink-secondary hover:bg-hover hover:text-ink transition-colors cursor-pointer"
              >
                <Bell size={14} />
                {unreadActivities > 0 && (
                  <span className="absolute -top-0.5 -right-0.5 inline-flex h-3.5 min-w-3.5 items-center justify-center rounded-full bg-danger px-1 text-[9.5px] font-bold text-white tabular-nums">
                    {unreadActivities > 9 ? '9+' : unreadActivities}
                  </span>
                )}
              </button>
            </Tooltip>

            {/* Native Win11 Frameless Window Controls */}
            <div className="ml-1 flex h-[44px] items-center">
              <button
                type="button"
                aria-label="最小化"
                onClick={() => void api.windowMinimize()}
                className="inline-flex h-full w-10 items-center justify-center text-ink-secondary hover:bg-hover hover:text-ink transition-colors cursor-pointer"
              >
                <Minus size={13} />
              </button>
              <button
                type="button"
                aria-label={windowMaximized ? '还原窗口' : '最大化'}
                onClick={() => void api.windowToggleMaximize()}
                className="inline-flex h-full w-10 items-center justify-center text-ink-secondary hover:bg-hover hover:text-ink transition-colors cursor-pointer"
              >
                {windowMaximized ? <Copy size={11.5} /> : <Square size={11.5} />}
              </button>
              <button
                type="button"
                data-testid="win-close-btn"
                aria-label="关闭"
                onClick={() => void handleCloseButtonClick()}
                className="inline-flex h-full w-10 items-center justify-center text-ink-secondary hover:bg-danger hover:text-white transition-colors cursor-pointer"
              >
                <X size={14} />
              </button>
            </div>
          </div>
        </header>

        {/* Elevated Floating Rounded Work Canvas */}
        <main className="flex-1 min-h-0 min-w-0 overflow-hidden rounded-tl-[12px] border-t border-l border-[var(--luma-border-canvas)] bg-canvas shadow-[var(--luma-shadow-canvas)] flex flex-col">
          {children}
        </main>
      </div>
    </div>
  );
};
