import React, { Suspense, lazy, useEffect, useMemo, useState } from 'react';
import {
  ArrowLeft,
  Bell,
  Blocks,
  Check,
  ChevronDown,
  ChevronRight,
  Cloud,
  Copy,
  Cpu,
  Database,
  Film,
  FolderKanban,
  FolderOpen,
  Globe,
  HardDrive,
  KeyRound,
  Keyboard,
  LayoutDashboard,
  LayoutGrid,
  Minus,
  Palette,
  PanelLeftClose,
  PanelLeftOpen,
  Plus,
  Puzzle,
  Radar,
  Search,
  Settings,
  ShieldCheck,
  Smartphone,
  Square,
  Terminal,
  Trash2,
  X,
} from 'lucide-react';
import { api } from '../api/client';
import type { ThemeMode } from '../api/types';
import { useAppStore, type NavPage, type WorkbenchView } from '../store/useAppStore';
import { useSyncUpdaterStore } from '../store/useSyncUpdaterStore';
import { useWorkbenchStore } from '../store/useWorkbenchStore';
import { useWorkbenchCanvasStore } from '../store/useWorkbenchCanvasStore';
import { formatDisplayPath } from '../utils/pathDisplay';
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
  'ai-quota':'AI 额度与切号',
  'phone-sync': '手机互联',
  kernels: '内核中心',
  api: 'API & AI MCP',
  data: '数据管理',
  settings: '软件设置',
};

const WORKBENCH_TITLES: Record<WorkbenchView, string> = {
  canvas: '桌面画布',
  'video-downloader': '视频下载',
  'cloud-drive': '网盘下载',
  transfers: '统一传输队列',
  plugins: '插件与模块管理',
};

const SYS_PAGES: NavPage[] = ['phone-sync','ai-quota', 'kernels', 'data', 'api', 'settings'];
const SIDEBAR_SYS_OPEN_KEY = 'luma_sidebar_sys_open_v1';

function loadSidebarSysOpen(): boolean {
  try {
    const raw = localStorage.getItem(SIDEBAR_SYS_OPEN_KEY);
    if (raw === '0') return false;
    if (raw === '1') return true;
  } catch {
    // ignore
  }
  return true;
}

interface NavItemDef {
  key: NavPage;
  label: string;
  icon: React.ReactNode;
  badge?: string | number;
  badgeTitle?: string;
  badgeRunning?: boolean;
  statusDot?: 'success' | 'accent';
  statusDotTestId?: string;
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
    accentBg: '#2563EB',
  },
  {
    mode: 'dark',
    label: '曜石深色',
    desc: '深邃曜石 + 折射高光',
    shellBg: '#090B10',
    canvasBg: '#121620',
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
    shellBg: 'linear-gradient(135deg, #ECEFF3 50%, #090B10 50%)',
    canvasBg: 'linear-gradient(135deg, #FFFFFF 50%, #121620 50%)',
    accentBg: '#64748B',
  },
];

export const AppShell: React.FC<{ children: React.ReactNode }> = ({ children }) => {
  const [quickRunOpen, setQuickRunOpen] = useState(false);
  const [appearanceOpen, setAppearanceOpen] = useState(false);
  const [sysGroupOpen, setSysGroupOpen] = useState<boolean>(loadSidebarSysOpen);
  const [creatingBoard, setCreatingBoard] = useState(false);
  const [newBoardName, setNewBoardName] = useState('');

  const space = useAppStore((s) => s.space);
  const workbenchView = useAppStore((s) => s.workbenchView);
  const page = useAppStore((s) => s.page);
  const editingProfileId = useAppStore((s) => s.editingProfileId);
  const sidebarCollapsed = useAppStore((s) => s.sidebarCollapsed);
  const windowMaximized = useAppStore((s) => s.windowMaximized);
  const resolvedTheme = useAppStore((s) => s.resolvedTheme);
  const resolvedDark = useAppStore((s) => s.resolvedDark);
  const reduceTransparency = useAppStore((s) => s.reduceTransparency);
  const themePref = useAppStore((s) => s.bootstrap?.prefs.theme ?? 'light');
  const version = useAppStore((s) => s.bootstrap?.version ?? '3.4.0');
  const syncStatus = useSyncUpdaterStore((s) => s.syncStatus);
  const hasUnskippedUpdate = useSyncUpdaterStore((s) =>
    Boolean(s.updateStatus?.hasUnskippedUpdate)
  );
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

  const setSpace = useAppStore((s) => s.setSpace);
  const setWorkbenchView = useAppStore((s) => s.setWorkbenchView);
  const setPage = useAppStore((s) => s.setPage);
  const openQuickCreate = useAppStore((s) => s.openQuickCreate);
  const setCommandPaletteOpen = useAppStore((s) => s.setCommandPaletteOpen);
  const setActivityDrawerOpen = useAppStore((s) => s.setActivityDrawerOpen);
  const setShortcutsHelpOpen = useAppStore((s) => s.setShortcutsHelpOpen);
  const setCloseGuardOpen = useAppStore((s) => s.setCloseGuardOpen);
  const setSidebarCollapsed = useAppStore((s) => s.setSidebarCollapsed);
  const setThemeMode = useAppStore((s) => s.setThemeMode);
  const setReduceTransparency = useAppStore((s) => s.setReduceTransparency);

  const wbOverview = useWorkbenchStore((s) => s.overview);
  const wbLayout = useWorkbenchCanvasStore((s) => s.layout);
  const setActiveBoard = useWorkbenchCanvasStore((s) => s.setActiveBoard);
  const createBoard = useWorkbenchCanvasStore((s) => s.createBoard);
  const deleteBoard = useWorkbenchCanvasStore((s) => s.deleteBoard);

  const activeTransfersCount = useMemo(
    () =>
      (wbOverview?.transfers ?? []).filter(
        (t) => t.status === 'running' || t.status === 'queued'
      ).length,
    [wbOverview?.transfers]
  );

  const activeBoard = useMemo(
    () => wbLayout.boards.find((b) => b.id === wbLayout.activeBoardId) ?? wbLayout.boards[0],
    [wbLayout.activeBoardId, wbLayout.boards]
  );

  const shortcuts = useMemo(() => resolveShortcuts(prefsShortcuts), [prefsShortcuts]);

  // Auto-expand "系统与工具" if user navigates to any of its 4 routes
  useEffect(() => {
    if (SYS_PAGES.includes(page) && !sysGroupOpen) {
      setSysGroupOpen(true);
    }
  }, [page, sysGroupOpen]);

  const toggleSysGroup = () => {
    setSysGroupOpen((prev) => {
      const next = !prev;
      try {
        localStorage.setItem(SIDEBAR_SYS_OPEN_KEY, next ? '1' : '0');
      } catch {
        // ignore
      }
      return next;
    });
  };

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (document.body.dataset.lumaRecordingShortcut === '1') return;
      const editable = isEditableElement(e.target);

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
      if (document.querySelector('.luma-solid-dialog') !== null) return;

      if (matchesShortcut(e, shortcuts.newProfile)) {
        e.preventDefault();
        openQuickCreate();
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
    openQuickCreate,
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

  // Edge-inspired streamlined top 5 high-frequency workspaces
  const primaryNav: NavItemDef[] = [
    {
      key: 'windows',
      label: '浏览器窗口',
      icon: <LayoutGrid size={15} strokeWidth={1.75} />,
      badge: runningCount > 0 ? `${runningCount}/${activeProfilesCount}` : activeProfilesCount,
      badgeRunning: runningCount > 0,
    },
    {
      key: 'projects',
      label: '项目管理',
      icon: <FolderKanban size={15} strokeWidth={1.75} />,
    },
    {
      key: 'proxies',
      label: '代理 IP',
      icon: <Globe size={15} strokeWidth={1.75} />,
      badge: routesCount > 0 ? routesCount : undefined,
    },
    {
      key: 'accounts',
      label: '平台账号',
      icon: <KeyRound size={15} strokeWidth={1.75} />,
      badge: accountsCount > 0 ? accountsCount : undefined,
    },
    {
      key: 'extensions',
      label: '扩展库',
      icon: <Puzzle size={15} strokeWidth={1.75} />,
      badge: extensionsCount > 0 ? extensionsCount : undefined,
    },
  ];

  // Collapsible bottom "系统与工具" group
  const firstTrustedPeer = syncStatus?.trustedPeers[0] ?? null;
  const systemNav: NavItemDef[] = [
    {
      key: 'phone-sync',
      label: '手机互联',
      icon: <Smartphone size={15} strokeWidth={1.75} />,
      badge: firstTrustedPeer
        ? '已连接'
        : syncStatus && syncStatus.syncedProfilesCount > 0
          ? syncStatus.syncedProfilesCount
          : undefined,
      badgeTitle: firstTrustedPeer ? `已配对：${firstTrustedPeer.name}` : undefined,
      badgeRunning: Boolean(firstTrustedPeer && syncStatus?.running),
      statusDot: firstTrustedPeer && syncStatus?.running ? 'success' : undefined,
      statusDotTestId: 'phone-sync-online-dot',
    },
    {
      key:'ai-quota',label:'AI 额度与切号',icon:<Radar size={15} strokeWidth={1.75}/>,
    },{
      key: 'kernels',
      label: '内核中心',
      icon: <Cpu size={15} strokeWidth={1.75} />,
    },
    {
      key: 'data',
      label: '数据管理',
      icon: <Database size={15} strokeWidth={1.75} />,
    },
    {
      key: 'api',
      label: 'API & AI MCP',
      icon: <Terminal size={15} strokeWidth={1.75} />,
      badge: controlApiRunning ? 'ON' : undefined,
      badgeRunning: controlApiRunning,
    },
    {
      key: 'settings',
      label: '软件设置',
      icon: <Settings size={15} strokeWidth={1.75} />,
      statusDot: hasUnskippedUpdate ? 'accent' : undefined,
      statusDotTestId: 'settings-update-dot',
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
            ? 'bg-canvas text-ink shadow-[0_1px_2px_rgba(0,0,0,0.06)] border border-hairline'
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
            'relative inline-flex shrink-0 items-center transition-colors',
            active ? 'text-accent' : 'text-ink-muted group-hover:text-ink-secondary'
          )}
        >
          {item.icon}
          {sidebarCollapsed && item.statusDot && (
            <span
              data-testid={item.statusDotTestId}
              className={cn(
                'absolute -top-0.5 -right-0.5 h-2 w-2 rounded-full ring-2 ring-shell',
                item.statusDot === 'success' ? 'bg-success' : 'bg-accent'
              )}
            />
          )}
        </span>
        {!sidebarCollapsed && (
          <>
            <span className="flex-1 truncate text-left">{item.label}</span>
            {item.statusDot && item.badge === undefined && (
              <span
                data-testid={item.statusDotTestId}
                aria-label={item.statusDot === 'accent' ? '发现可用更新' : '设备已在线'}
                className={cn(
                  'h-2 w-2 rounded-full shrink-0',
                  item.statusDot === 'success' ? 'bg-success' : 'bg-accent'
                )}
              />
            )}
            {item.badge !== undefined && (
              <span
                title={item.badgeTitle}
                className={cn(
                  'inline-flex items-center gap-1 tabular-nums rounded-[5px] px-1.5 py-[1px] text-[10.5px] font-semibold max-w-[82px]',
                  item.badgeRunning
                    ? 'bg-success-soft text-success'
                    : 'bg-subtle text-ink-muted'
                )}
              >
                {item.statusDot && (
                  <span
                    data-testid={item.statusDotTestId}
                    className={cn(
                      'h-1.5 w-1.5 rounded-full shrink-0',
                      item.statusDot === 'success' ? 'bg-success' : 'bg-accent'
                    )}
                  />
                )}
                <span className="truncate">{item.badge}</span>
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
    space === 'workbench'
      ? workbenchView === 'canvas'
        ? `工作台 · ${activeBoard?.name ?? '主桌面'}`
        : `工作台 · ${WORKBENCH_TITLES[workbenchView]}`
      : page === 'create'
        ? editingProfileId > 0
          ? `编辑窗口 #${editingProfileId}`
          : '创建浏览器窗口'
        : PAGE_TITLES[page];

  const wbModuleNav: Array<{
    key: WorkbenchView;
    label: string;
    icon: React.ReactNode;
    badge?: number;
    badgeActive?: boolean;
  }> = [
    {
      key: 'video-downloader',
      label: '视频下载',
      icon: <Film size={15} strokeWidth={1.75} />,
    },
    {
      key: 'cloud-drive',
      label: '网盘下载',
      icon: <Cloud size={15} strokeWidth={1.75} />,
    },
    {
      key: 'transfers',
      label: '传输队列',
      icon: <HardDrive size={15} strokeWidth={1.75} />,
      badge:
        activeTransfersCount > 0
          ? activeTransfersCount
          : (wbOverview?.transfers.length || 0) > 0
            ? wbOverview?.transfers.length
            : undefined,
      badgeActive: activeTransfersCount > 0,
    },
    {
      key: 'plugins',
      label: '插件与模块',
      icon: <Blocks size={15} strokeWidth={1.75} />,
      badge: wbOverview?.plugins.length,
    },
  ];

  const handleConfirmNewBoard = () => {
    const clean = newBoardName.trim();
    if (!clean) {
      setCreatingBoard(false);
      return;
    }
    const created = createBoard(clean);
    setWorkbenchView('canvas');
    setNewBoardName('');
    setCreatingBoard(false);
    toast.success(`已创建工作台画布「${created.name}」`);
  };

  const appearanceContent = (
    <div data-testid="appearance-popover" className="w-[264px] flex flex-col gap-3">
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
      {/* Left Mica Alt Sidebar (Edge Collapsible Hierarchy) */}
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
                data-testid="sidebar-collapse-btn"
                onClick={() => setSidebarCollapsed(true)}
                className="inline-flex h-6 w-6 items-center justify-center rounded-[6px] text-ink-muted hover:bg-hover hover:text-ink transition-colors cursor-pointer"
              >
                <PanelLeftClose size={14} />
              </button>
            </Tooltip>
          )}
        </div>

        {/* Dual-Space Isolated Switcher: Browser vs Personal Modular Workbench */}
        <div className={cn('shrink-0 pb-2 pt-0.5', sidebarCollapsed ? 'px-2' : 'px-3')}>
          {sidebarCollapsed ? (
            <Tooltip
              content={space === 'browser' ? '切换到个人工作台' : '切回浏览器空间'}
              side="right"
            >
              <button
                type="button"
                data-testid="space-switcher-collapsed"
                aria-label={space === 'browser' ? '切换到个人工作台' : '切回浏览器空间'}
                onClick={() => setSpace(space === 'browser' ? 'workbench' : 'browser')}
                className={cn(
                  'flex h-8 w-full items-center justify-center rounded-[8px] border transition-colors cursor-pointer',
                  space === 'workbench'
                    ? 'border-accent/40 bg-accent-soft text-accent'
                    : 'border-hairline bg-canvas/80 text-ink-secondary hover:text-ink'
                )}
              >
                {space === 'workbench' ? <LayoutDashboard size={15} /> : <Globe size={15} />}
              </button>
            </Tooltip>
          ) : (
            <div
              data-testid="space-switcher"
              role="tablist"
              aria-label="空间切换"
              className="grid grid-cols-2 gap-0.5 rounded-[9px] bg-subtle/90 border border-hairline p-[3px]"
            >
              <button
                type="button"
                role="tab"
                aria-selected={space === 'browser'}
                data-testid="space-browser-btn"
                onClick={() => setSpace('browser')}
                className={cn(
                  'inline-flex h-[26px] items-center justify-center gap-1.5 rounded-[6px] text-[12px] font-medium transition-all cursor-pointer select-none',
                  space === 'browser'
                    ? 'bg-canvas text-ink shadow-[0_1px_2px_rgba(0,0,0,0.06)] border border-hairline'
                    : 'text-ink-secondary hover:text-ink border border-transparent'
                )}
              >
                <Globe size={13} className={space === 'browser' ? 'text-accent' : 'text-ink-muted'} />
                <span>浏览器</span>
              </button>
              <button
                type="button"
                role="tab"
                aria-selected={space === 'workbench'}
                data-testid="space-workbench-btn"
                onClick={() => setSpace('workbench')}
                className={cn(
                  'inline-flex h-[26px] items-center justify-center gap-1.5 rounded-[6px] text-[12px] font-medium transition-all cursor-pointer select-none',
                  space === 'workbench'
                    ? 'bg-canvas text-ink shadow-[0_1px_2px_rgba(0,0,0,0.06)] border border-hairline'
                    : 'text-ink-secondary hover:text-ink border border-transparent'
                )}
              >
                <LayoutDashboard
                  size={13}
                  className={space === 'workbench' ? 'text-accent' : 'text-ink-muted'}
                />
                <span>工作台</span>
              </button>
            </div>
          )}
        </div>

        {space === 'browser' ? (
          <>
            {/* Restrained Slate Cobalt Primary CTA */}
            <div className={cn('shrink-0 pb-2.5 pt-0.5', sidebarCollapsed ? 'px-2.5' : 'px-3')}>
              <Tooltip content={sidebarCollapsed ? '创建窗口 (Ctrl+N)' : undefined} side="right">
                <button
                  type="button"
                  aria-label="创建窗口"
                  data-testid="sidebar-create-btn"
                  onClick={openQuickCreate}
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
                      <kbd className="rounded-[4px] bg-white/16 px-1 py-0 text-[10px] font-mono opacity-90">
                        {shortcuts.newProfile}
                      </kbd>
                    </>
                  )}
                </button>
              </Tooltip>
            </div>

            {/* Nav Scroll Area: Top 5 High-Frequency + Collapsible System & Tools */}
            <nav
              aria-label="浏览器主导航"
              className={cn(
                'flex-1 min-h-0 overflow-y-auto flex flex-col gap-0.5',
                sidebarCollapsed ? 'px-2' : 'px-2.5'
              )}
            >
              {primaryNav.map(renderNavItem)}

              <div className="my-2 mx-1 h-px bg-hairline" />

              {sidebarCollapsed ? (
                systemNav.map(renderNavItem)
              ) : (
                <div className="flex flex-col gap-0.5">
                  <button
                    type="button"
                    data-testid="sidebar-sys-toggle"
                    aria-expanded={sysGroupOpen}
                    onClick={toggleSysGroup}
                    className="flex w-full items-center justify-between gap-1 rounded-[7px] px-2 py-1 text-[11px] font-semibold tracking-wide text-ink-muted hover:bg-hover/60 hover:text-ink-secondary transition-colors cursor-pointer select-none"
                  >
                    <span className="inline-flex items-center gap-1.5">
                      {sysGroupOpen ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
                      <span>系统与工具</span>
                    </span>
                    <span className="inline-flex items-center gap-1.5">
                      {!sysGroupOpen && hasUnskippedUpdate && (
                        <span className="h-2 w-2 rounded-full bg-accent" />
                      )}
                      {!sysGroupOpen && controlApiRunning && (
                        <span className="rounded bg-success-soft px-1 text-[9.5px] font-semibold text-success">
                          API
                        </span>
                      )}
                    </span>
                  </button>
                  {sysGroupOpen && (
                    <div className="flex flex-col gap-0.5">{systemNav.map(renderNavItem)}</div>
                  )}
                </div>
              )}
            </nav>

            {/* Browser Sidebar Footer */}
            {!sidebarCollapsed && (
              <div className="shrink-0 py-2.5 px-2.5">
                <div className="rounded-[10px] bg-canvas/80 border border-hairline px-2.5 py-2 flex flex-col gap-1">
                  <div className="flex items-center justify-between gap-2 text-[11px]">
                    <span className="inline-flex items-center gap-1.5 font-medium text-ink-secondary">
                      <ShieldCheck size={12.5} className="text-success shrink-0" />
                      <span>DPAPI 硬件加密</span>
                    </span>
                    <span className="tabular-nums text-ink-muted font-mono text-[10.5px]">
                      v{version}
                    </span>
                  </div>
                  <div className="flex items-center gap-1.5 text-[11px] min-w-0">
                    <span className="h-1.5 w-1.5 rounded-full bg-success shrink-0" />
                    <span className="truncate text-ink-muted">{readyKernelLabel}</span>
                  </div>
                </div>
              </div>
            )}
          </>
        ) : (
          <>
            {/* Independent Personal Workbench Sidebar (single active highlight, zero duplicate primary CTA) */}
            <nav
              aria-label="工作台导航"
              className={cn(
                'flex-1 min-h-0 overflow-y-auto flex flex-col gap-0.5 pt-0.5',
                sidebarCollapsed ? 'px-2' : 'px-2.5'
              )}
            >
              {sidebarCollapsed && (
                <Tooltip content="桌面画布" side="right">
                  <button
                    type="button"
                    data-wb-nav="canvas"
                    aria-label="桌面画布"
                    onClick={() => setWorkbenchView('canvas')}
                    className={cn(
                      'flex h-9 w-full items-center justify-center rounded-[8px] transition-colors cursor-pointer',
                      workbenchView === 'canvas'
                        ? 'bg-canvas text-accent shadow-[0_1px_2px_rgba(0,0,0,0.06)] border border-hairline'
                        : 'text-ink-muted border border-transparent hover:bg-hover/70 hover:text-ink'
                    )}
                  >
                    <LayoutDashboard size={15} strokeWidth={1.75} />
                  </button>
                </Tooltip>
              )}
              {/* Multi-Board Switcher */}
              {!sidebarCollapsed && (
                <div className="flex flex-col gap-0.5 pb-1">
                  <div className="flex items-center justify-between px-2 py-1 text-[11px] font-semibold tracking-wide text-ink-muted">
                    <span>我的画布桌面</span>
                    <button
                      type="button"
                      data-testid="wb-new-board-btn"
                      aria-label="新建画布"
                      onClick={() => setCreatingBoard((v) => !v)}
                      className="inline-flex h-5 w-5 items-center justify-center rounded-[5px] text-ink-muted hover:bg-hover hover:text-ink cursor-pointer"
                    >
                      <Plus size={12.5} />
                    </button>
                  </div>

                  {creatingBoard && (
                    <div className="px-1 pb-1 flex items-center gap-1">
                      <input
                        type="text"
                        autoFocus
                        data-testid="wb-new-board-input"
                        placeholder="画布名称..."
                        value={newBoardName}
                        onChange={(e) => setNewBoardName(e.target.value)}
                        onKeyDown={(e) => {
                          if (e.key === 'Enter') handleConfirmNewBoard();
                          if (e.key === 'Escape') {
                            setCreatingBoard(false);
                            setNewBoardName('');
                          }
                        }}
                        className="h-7 flex-1 min-w-0 rounded-[7px] border border-accent bg-canvas px-2 text-[12px] text-ink outline-none"
                      />
                      <button
                        type="button"
                        onClick={handleConfirmNewBoard}
                        className="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-[7px] bg-accent text-accent-fg cursor-pointer"
                      >
                        <Check size={13} />
                      </button>
                    </div>
                  )}

                  {wbLayout.boards.map((board) => {
                    const active =
                      workbenchView === 'canvas' && wbLayout.activeBoardId === board.id;
                    return (
                      <div
                        key={board.id}
                        className={cn(
                          'group relative flex items-center gap-1 rounded-[8px] pr-1 transition-colors',
                          active
                            ? 'bg-canvas text-ink shadow-[0_1px_2px_rgba(0,0,0,0.06)] border border-hairline'
                            : 'text-ink-secondary border border-transparent hover:bg-hover/70 hover:text-ink'
                        )}
                      >
                        {active && (
                          <span
                            aria-hidden="true"
                            className="absolute left-0 top-1.5 bottom-1.5 w-[2.5px] rounded-full bg-accent"
                          />
                        )}
                        <button
                          type="button"
                          data-testid={`sidebar-board-${board.id}`}
                          onClick={() => {
                            setActiveBoard(board.id);
                            setWorkbenchView('canvas');
                          }}
                          className="flex h-8 flex-1 min-w-0 items-center gap-2 px-2.5 text-[12.5px] font-medium cursor-pointer"
                        >
                          <LayoutDashboard
                            size={14}
                            className={active ? 'text-accent shrink-0' : 'text-ink-muted shrink-0'}
                          />
                          <span className="flex-1 truncate text-left">{board.name}</span>
                          <span className="tabular-nums rounded-[5px] bg-subtle px-1.5 py-[1px] text-[10.5px] font-semibold text-ink-muted">
                            {board.widgets.length}
                          </span>
                        </button>
                        {wbLayout.boards.length > 1 && (
                          <button
                            type="button"
                            aria-label={`删除画布${board.name}`}
                            onClick={() => {
                              deleteBoard(board.id);
                              toast.info(`已删除画布「${board.name}」`);
                            }}
                            className="hidden group-hover:inline-flex h-5 w-5 items-center justify-center rounded text-ink-muted hover:bg-danger-soft hover:text-danger cursor-pointer"
                          >
                            <Trash2 size={11.5} />
                          </button>
                        )}
                      </div>
                    );
                  })}

                  <div className="my-2 mx-1 h-px bg-hairline" />
                  <div className="px-2 py-1 text-[11px] font-semibold tracking-wide text-ink-muted">
                    独立专业模块
                  </div>
                </div>
              )}

              {/* Workbench Standalone Module Links */}
              {wbModuleNav.map((item) => {
                const active = workbenchView === item.key;
                const btn = (
                  <button
                    key={item.key}
                    type="button"
                    data-wb-nav={item.key}
                    aria-label={item.label}
                    aria-current={active ? 'page' : undefined}
                    onClick={() => setWorkbenchView(item.key)}
                    className={cn(
                      'group relative flex w-full items-center gap-2.5 rounded-[8px] text-[12.5px] font-medium',
                      'transition-[background-color,color] duration-140 ease-[var(--luma-ease)] cursor-pointer select-none',
                      sidebarCollapsed ? 'h-9 justify-center px-0' : 'h-8 px-2.5',
                      active
                        ? 'bg-canvas text-ink shadow-[0_1px_2px_rgba(0,0,0,0.06)] border border-hairline'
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
                              item.badgeActive
                                ? 'bg-accent-soft text-accent'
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
              })}
            </nav>

            {/* Workbench Sidebar Footer */}
            {!sidebarCollapsed && (
              <div className="shrink-0 py-2.5 px-2.5 flex flex-col gap-1.5">
                <div className="rounded-[10px] bg-canvas/80 border border-hairline px-2.5 py-2 flex flex-col gap-1">
                  <div className="flex items-center justify-between gap-2 text-[11px]">
                    <span className="inline-flex items-center gap-1.5 font-medium text-ink-secondary">
                      <FolderOpen size={12} className="text-accent shrink-0" />
                      <span>默认保存目录</span>
                    </span>
                    <span className="tabular-nums text-ink-muted font-mono text-[10.5px]">
                      v{version}
                    </span>
                  </div>
                  <div className="truncate text-[11px] font-mono text-ink-muted">
                    {formatDisplayPath(wbOverview?.downloadDir)}
                  </div>
                </div>
                <button
                  type="button"
                  data-testid="wb-back-to-browser-btn"
                  onClick={() => setSpace('browser')}
                  className="flex h-7 w-full items-center justify-center gap-1.5 rounded-[8px] border border-hairline bg-subtle/60 text-[11.5px] font-medium text-ink-secondary hover:border-strong hover:bg-canvas hover:text-ink transition-colors cursor-pointer"
                >
                  <ArrowLeft size={12.5} />
                  <span>切回浏览器空间</span>
                </button>
              </div>
            )}
          </>
        )}
      </aside>

      {/* Right Main Column: Trimmed Edge-like Frameless Titlebar + Floating Rounded Work Canvas */}
      <div className="flex flex-1 min-w-0 min-h-0 flex-col overflow-hidden">
        <header
          data-tauri-drag-region
          onDoubleClick={() => {
            void api.windowToggleMaximize();
          }}
          className="flex h-[44px] shrink-0 items-center justify-between gap-2 pl-2 pr-0 select-none"
        >
          <div className="flex items-center gap-2 min-w-0 flex-1" data-tauri-drag-region>
            {sidebarCollapsed && (
              <Tooltip content="展开侧栏">
                <button
                  type="button"
                  data-testid="sidebar-expand-btn"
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
          </div>

          <div className="flex items-center gap-1.5 shrink-0">
            {space === 'workbench' && activeTransfersCount > 0 && (
              <button
                type="button"
                data-testid="topbar-transfers-pill"
                onClick={() => setWorkbenchView('transfers')}
                className="inline-flex h-7 items-center gap-1.5 rounded-full bg-accent-soft border border-accent/25 px-2.5 text-[11.5px] font-semibold text-accent hover:brightness-95 transition-all cursor-pointer tabular-nums"
              >
                <span className="h-1.5 w-1.5 rounded-full bg-accent animate-pulse" />
                <span>{activeTransfersCount} 下载中</span>
              </button>
            )}

            {space === 'browser' && runningCount > 0 && (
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
              className="inline-flex h-7 items-center gap-1.5 rounded-[8px] bg-canvas/85 border border-hairline px-2 text-[11.5px] text-ink-secondary hover:border-strong hover:bg-canvas hover:text-ink transition-colors cursor-pointer"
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

            {space === 'browser' && (
              <Tooltip content="前往内核中心管理 Fingerprint-Chromium 与 Camoucat">
                <button
                  type="button"
                  data-testid="topbar-kernel-pill"
                  aria-label="内核中心状态"
                  onClick={() => setPage('kernels')}
                  className="hidden lg:inline-flex h-7 items-center gap-1.5 rounded-[8px] bg-canvas/80 border border-hairline px-2 text-[11.5px] text-ink-secondary hover:border-strong hover:bg-canvas hover:text-ink transition-colors cursor-pointer"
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
            )}

            {/* Single Unified Appearance Switcher (4 Themes + Reduce Transparency) */}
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
                    'inline-flex h-7 items-center gap-1 rounded-[7px] px-2 text-[11.5px] font-medium text-ink-secondary',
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
                aria-label="关闭窗口"
                data-testid="topbar-close-btn"
                onClick={() => void handleCloseButtonClick()}
                className="inline-flex h-full w-10 items-center justify-center text-ink-secondary hover:bg-[#E81123] hover:text-white transition-colors cursor-pointer"
              >
                <X size={14} />
              </button>
            </div>
          </div>
        </header>

        {/* Rounded Elevated Work Canvas Floating inside Mica Alt Shell */}
        <main className="flex flex-1 min-h-0 min-w-0 flex-col overflow-hidden mr-2 mb-2 rounded-[12px] bg-canvas border border-[var(--luma-border-canvas)] shadow-[var(--luma-shadow-canvas)] relative">
          {children}
        </main>
      </div>
    </div>
  );
};
