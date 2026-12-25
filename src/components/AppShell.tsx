import React, { Suspense, lazy, useEffect, useMemo, useState } from 'react';
import { App as AntApp, Badge, Button, Popover, Tooltip } from 'antd';
import {
  Bell,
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
  PanelLeftClose,
  PanelLeftOpen,
  Plus,
  Puzzle,
  Search,
  Settings,
  ShieldCheck,
  Square,
  Sun,
  Terminal,
  X,
} from 'lucide-react';
import { api } from '../api/client';
import { useAppStore, type NavPage } from '../store/useAppStore';
import { isEditableElement, matchesShortcut, resolveShortcuts } from '../utils/shortcuts';
import { BrandLogo } from './BrandLogo';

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

export const AppShell: React.FC<{ children: React.ReactNode }> = ({ children }) => {
  const { message } = AntApp.useApp();
  const [quickRunOpen, setQuickRunOpen] = useState(false);

  // Granular primitive/slice selectors so single-profile optimistic mutations NEVER re-render AppShell!
  const page = useAppStore((s) => s.page);
  const editingProfileId = useAppStore((s) => s.editingProfileId);
  const sidebarCollapsed = useAppStore((s) => s.sidebarCollapsed);
  const windowMaximized = useAppStore((s) => s.windowMaximized);
  const resolvedDark = useAppStore((s) => s.resolvedDark);
  const version = useAppStore((s) => s.bootstrap?.version ?? '2.10.0');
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
        ) || document.querySelector('.ant-drawer-open') !== null;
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
              message.success(`已按网格排布 ${moved} 个运行中的独立窗口`);
            } else {
              message.info('当前暂无运行中的浏览器窗口');
            }
          })
          .catch((err) => message.error(String(err)));
      } else if (matchesShortcut(e, shortcuts.shortcutsHelp)) {
        e.preventDefault();
        setShortcutsHelpOpen(true);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    message,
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
      message.info('主控台已收起至系统托盘，隔离窗口继续运行');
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
  const readyKernelLabel = detectedChromium?.available
    ? detectedChromium.isFingerprintPatched
      ? `FP-Chromium ${detectedChromium.version.split('.')[0] || ''}`.trim()
      : `${detectedChromium.detectedName || 'Chromium'} ${detectedChromium.version.split('.')[0] || ''}`.trim()
    : detectedCamoucat?.available
      ? `Camoucat ${detectedCamoucat.version}`
      : '未安装真实内核';

  const navGroup1: NavItemDef[] = [
    {
      key: 'windows',
      label: '浏览器窗口',
      icon: <LayoutGrid size={16} strokeWidth={1.8} />,
      badge: runningCount > 0 ? `${runningCount}/${activeProfilesCount}` : activeProfilesCount,
      badgeRunning: runningCount > 0,
    },
    {
      key: 'projects',
      label: '项目管理',
      icon: <FolderKanban size={16} strokeWidth={1.8} />,
    },
  ];

  const navGroup2: NavItemDef[] = [
    {
      key: 'proxies',
      label: '代理 IP',
      icon: <Globe size={16} strokeWidth={1.8} />,
      badge: routesCount > 0 ? routesCount : undefined,
    },
    {
      key: 'accounts',
      label: '平台账号',
      icon: <KeyRound size={16} strokeWidth={1.8} />,
      badge: accountsCount > 0 ? accountsCount : undefined,
    },
    {
      key: 'extensions',
      label: '扩展库',
      icon: <Puzzle size={16} strokeWidth={1.8} />,
      badge: extensionsCount > 0 ? extensionsCount : undefined,
    },
  ];

  const navGroup3: NavItemDef[] = [
    {
      key: 'kernels',
      label: '内核中心',
      icon: <Cpu size={16} strokeWidth={1.8} />,
    },
    {
      key: 'api',
      label: 'API & AI MCP',
      icon: <Terminal size={16} strokeWidth={1.8} />,
      badge: controlApiRunning ? 'ON' : undefined,
      badgeRunning: controlApiRunning,
    },
    {
      key: 'data',
      label: '数据管理',
      icon: <Database size={16} strokeWidth={1.8} />,
    },
    {
      key: 'settings',
      label: '软件设置',
      icon: <Settings size={16} strokeWidth={1.8} />,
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
        className={`luma-nav-item${active ? ' active' : ''}`}
        onClick={() => setPage(item.key)}
      >
        {item.icon}
        {!sidebarCollapsed && (
          <>
            <span className="luma-nav-item-label">{item.label}</span>
            {item.badge !== undefined && (
              <span
                className={`luma-nav-badge tabular-nums${item.badgeRunning ? ' running' : ''}`}
              >
                {item.badge}
              </span>
            )}
          </>
        )}
      </button>
    );
    return sidebarCollapsed ? (
      <Tooltip key={item.key} title={item.label} placement="right">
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

  return (
    <div className="luma-shell">
      <aside className={`luma-sidebar${sidebarCollapsed ? ' collapsed' : ''}`}>
        <div className="luma-sidebar-brand" data-tauri-drag-region>
          <div className="luma-brand-mark" data-tauri-drag-region>
            <BrandLogo size={26} />
            {!sidebarCollapsed && <span className="luma-brand-title">Luma浏览器</span>}
          </div>
          {!sidebarCollapsed && (
            <Tooltip title="收起侧栏">
              <button
                type="button"
                className="luma-top-icon-btn"
                onClick={() => setSidebarCollapsed(true)}
                aria-label="收起侧栏"
              >
                <PanelLeftClose size={15} />
              </button>
            </Tooltip>
          )}
        </div>

        <div className="luma-sidebar-cta">
          <Tooltip title={sidebarCollapsed ? '创建窗口 (Ctrl+N)' : ''} placement="right">
            <Button
              type="primary"
              className="luma-cta-btn"
              aria-label="创建窗口"
              data-testid="sidebar-create-btn"
              onClick={openCreateProfile}
            >
              <Plus size={16} strokeWidth={2.4} />
              {!sidebarCollapsed && <span>创建窗口</span>}
            </Button>
          </Tooltip>
        </div>

        <nav className="luma-nav-scroll" aria-label="主导航">
          {navGroup1.map(renderNavItem)}
          <div className="luma-nav-divider" />
          {!sidebarCollapsed && <div className="luma-nav-group-label">资产与隔离</div>}
          {navGroup2.map(renderNavItem)}
          <div className="luma-nav-divider" />
          {!sidebarCollapsed && <div className="luma-nav-group-label">内核与自动化</div>}
          {navGroup3.map(renderNavItem)}
        </nav>

        <div className="luma-sidebar-footer">
          {sidebarCollapsed ? (
            <Tooltip title="展开侧栏" placement="right">
              <button
                type="button"
                className="luma-top-icon-btn"
                style={{ width: '100%' }}
                onClick={() => setSidebarCollapsed(false)}
                aria-label="展开侧栏"
              >
                <PanelLeftOpen size={16} />
              </button>
            </Tooltip>
          ) : (
            <div className="luma-sidebar-foot-card">
              <div className="luma-sidebar-foot-row">
                <span style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}>
                  <ShieldCheck size={13} color="var(--luma-success)" />
                  <span>DPAPI 硬件级加密</span>
                </span>
                <span className="tabular-nums" style={{ color: 'var(--luma-text-muted)' }}>
                  v{version}
                </span>
              </div>
              <div className="luma-sidebar-foot-row">
                <span
                  style={{
                    overflow: 'hidden',
                    textOverflow: 'ellipsis',
                    whiteSpace: 'nowrap',
                    color: 'var(--luma-text-muted)',
                  }}
                >
                  {readyKernelLabel}
                </span>
                <span className="tabular-nums" style={{ fontWeight: 600 }}>
                  {runningCount} 运行
                </span>
              </div>
            </div>
          )}
        </div>
      </aside>

      <div className="luma-main-col">
        <header
          className="luma-topbar"
          data-tauri-drag-region
          onDoubleClick={() => {
            void api.windowToggleMaximize();
          }}
        >
          <div className="luma-topbar-left" data-tauri-drag-region>
            {sidebarCollapsed && (
              <Tooltip title="展开侧栏">
                <button
                  type="button"
                  className="luma-top-icon-btn"
                  onClick={() => setSidebarCollapsed(false)}
                  aria-label="展开侧栏"
                >
                  <PanelLeftOpen size={16} />
                </button>
              </Tooltip>
            )}
            <span className="luma-topbar-title" data-tauri-drag-region>
              {pageTitle}
            </span>
            {page === 'windows' && (
              <span className="luma-topbar-meta tabular-nums" data-tauri-drag-region>
                共 {activeProfilesCount} 个环境 · {runningCount} 运行中
              </span>
            )}
          </div>

          <div className="luma-topbar-right">
            {runningCount > 0 && (
              <Popover
                open={quickRunOpen}
                onOpenChange={setQuickRunOpen}
                trigger="click"
                placement="bottomRight"
                destroyOnHidden
                transitionName=""
                content={
                  <Suspense fallback={null}>
                    <RunningQuickControl onDismiss={() => setQuickRunOpen(false)} />
                  </Suspense>
                }
              >
                <button
                  type="button"
                  className="luma-top-pill luma-running-pill"
                  data-testid="topbar-running-pill"
                  aria-label="运行中窗口速控"
                >
                  <span className="luma-live-dot" />
                  <span className="tabular-nums">{runningCount} 运行中</span>
                </button>
              </Popover>
            )}

            <button
              type="button"
              className="luma-top-pill"
              data-testid="topbar-cmd-k"
              onClick={() => setCommandPaletteOpen(true)}
            >
              <Search size={13} />
              <span>快速搜索</span>
              <span
                className="tabular-nums"
                data-testid="topbar-cmd-k-badge"
                style={{
                  fontSize: 11,
                  padding: '0 5px',
                  borderRadius: 4,
                  background: 'var(--luma-bg-canvas)',
                  border: '1px solid var(--luma-border)',
                  color: 'var(--luma-text-muted)',
                }}
              >
                {shortcuts.commandPalette}
              </span>
            </button>

            <Tooltip title="点击前往内核中心管理 Fingerprint-Chromium 与 Camoucat 真实独立内核">
              <button
                type="button"
                className="luma-top-pill"
                data-testid="topbar-kernel-pill"
                onClick={() => setPage('kernels')}
              >
                <span
                  className={`luma-status-dot ${
                    detectedChromium?.available || detectedCamoucat?.available
                      ? 'online'
                      : 'offline'
                  }`}
                />
                <span>{readyKernelLabel}</span>
              </button>
            </Tooltip>

            <Tooltip title={`键盘快捷键速查 (${shortcuts.shortcutsHelp})`}>
              <button
                type="button"
                className="luma-top-icon-btn"
                data-testid="topbar-shortcuts-btn"
                onClick={() => setShortcutsHelpOpen(true)}
                aria-label="键盘快捷键速查"
              >
                <Keyboard size={15} />
              </button>
            </Tooltip>

            <Tooltip title={resolvedDark ? '切换到浅色模式' : '切换到深色模式'}>
              <button
                type="button"
                className="luma-top-icon-btn"
                data-testid="topbar-theme-toggle"
                onClick={() => void setThemeMode(resolvedDark ? 'light' : 'dark')}
                aria-label="切换明暗主题"
              >
                {resolvedDark ? <Sun size={15} /> : <Moon size={15} />}
              </button>
            </Tooltip>

            <Tooltip title="操作日志与通知">
              <button
                type="button"
                className="luma-top-icon-btn"
                data-testid="topbar-activity-btn"
                onClick={() => setActivityDrawerOpen(true)}
                aria-label="打开操作日志"
              >
                <Badge count={unreadActivities} size="small" offset={[2, -2]}>
                  <Bell size={15} style={{ color: 'var(--luma-text-secondary)' }} />
                </Badge>
              </button>
            </Tooltip>

            <div className="luma-win-controls">
              <button
                type="button"
                className="luma-win-btn"
                aria-label="最小化"
                onClick={() => void api.windowMinimize()}
              >
                <Minus size={14} />
              </button>
              <button
                type="button"
                className="luma-win-btn"
                aria-label={windowMaximized ? '还原窗口' : '最大化'}
                onClick={() => void api.windowToggleMaximize()}
              >
                {windowMaximized ? <Copy size={12} /> : <Square size={12} />}
              </button>
              <button
                type="button"
                className="luma-win-btn close"
                data-testid="win-close-btn"
                aria-label="关闭"
                onClick={() => void handleCloseButtonClick()}
              >
                <X size={15} />
              </button>
            </div>
          </div>
        </header>

        <main className="luma-content">{children}</main>
      </div>
    </div>
  );
};
