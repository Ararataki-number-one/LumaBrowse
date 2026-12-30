import { reportError } from '../../runtime/actions';
import { Suspense, lazy, useState } from 'react';
import { Bell, Copy, Keyboard, Minus, Palette, PanelLeftOpen, Search, Square, X } from 'lucide-react';
import { api } from '../../api/client';
import { cn } from '../../lib/cn';
import { useAppStore } from '../../store/useAppStore';
import { useWorkbenchCanvasStore } from '../../store/useWorkbenchCanvasStore';
import { useWorkbenchStore } from '../../store/useWorkbenchStore';
import { Popover, Tooltip, toast } from '../ui';
import { PAGE_TITLES, WORKBENCH_TITLES, type ShellProps } from './model';
import { TopbarMemoryPill } from './TopbarMemoryPill';

const RunningQuickControl = lazy(() =>
  import('../RunningQuickControl').then((m) => ({ default: m.RunningQuickControl }))
);
const AppearancePopover = lazy(() =>
  import('../AppearancePopover').then((m) => ({ default: m.AppearancePopover }))
);

const topbarButton =
  'inline-flex h-7 w-7 items-center justify-center rounded-[7px] text-ink-secondary hover:bg-hover hover:text-ink transition-colors cursor-pointer';

const windowButton = 'inline-flex h-full w-10 items-center justify-center text-ink-secondary hover:bg-hover hover:text-ink transition-colors cursor-pointer';

export function Topbar({
  space, workbenchView, page, sidebarCollapsed, runningCount, shortcuts, kernelReady, readyKernelLabel,
}: ShellProps) {
  const [quickRunOpen, setQuickRunOpen] = useState(false);
  const [appearanceOpen, setAppearanceOpen] = useState(false);
  const editingProfileId = useAppStore((s) => s.editingProfileId);
  const windowMaximized = useAppStore((s) => s.windowMaximized);
  const resolvedTheme = useAppStore((s) => s.resolvedTheme);
  const reduceTransparency = useAppStore((s) => s.reduceTransparency);
  const themePref = useAppStore((s) => s.bootstrap?.prefs.theme ?? 'light');
  const unreadActivities = useAppStore((s) => s.bootstrap?.unreadActivities ?? 0);
  const {
    setCloseGuardOpen, setSidebarCollapsed, setWorkbenchView, setCommandPaletteOpen,
    setPage, setThemeMode, setReduceTransparency, setShortcutsHelpOpen, setActivityDrawerOpen,
  } = useAppStore.getState();

  const activeTransfersCount = useWorkbenchStore(
    (s) =>
      s.overview?.transfers.reduce(
        (n, t) => n + Number(t.status === 'running' || t.status === 'queued'),
        0
      ) ?? 0
  );
  const activeBoardName = useWorkbenchCanvasStore(({ layout }) =>
    (layout.boards.find((board) => board.id === layout.activeBoardId) ?? layout.boards[0])?.name
  );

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

  const pageTitle =
    space === 'workbench'
      ? workbenchView === 'canvas'
        ? `工作台 · ${activeBoardName ?? '主桌面'}`
        : `工作台 · ${WORKBENCH_TITLES[workbenchView]}`
      : page === 'create'
        ? editingProfileId > 0
          ? `编辑窗口 #${editingProfileId}`
          : '创建浏览器窗口'
        : PAGE_TITLES[page];

  const appearanceContent = (
    <Suspense fallback={null}>
      <AppearancePopover
        themePref={themePref}
        reduceTransparency={reduceTransparency}
        onSelectTheme={(mode) => void setThemeMode(mode)}
        onToggleReduceTransparency={(v) => void setReduceTransparency(v)}
      />
    </Suspense>
  );

  return (
    <header
      data-tauri-drag-region
      onDoubleClick={() => {
        void api.windowToggleMaximize().catch(reportError);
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
              className={topbarButton}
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
            <span className="h-1.5 w-1.5 rounded-full bg-accent" />
            <span>{activeTransfersCount} 下载中</span>
          </button>
        )}

        {space === 'browser' && <TopbarMemoryPill runningCount={runningCount} />}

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
                <span className="h-1.5 w-1.5 rounded-full bg-success" />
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
                {resolvedTheme === 'warm' ? '暖砂' : resolvedTheme === 'dark' ? '曜石' : '浅色'}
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
            className={topbarButton}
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
              <span className="absolute -top-0.5 -right-0.5 inline-flex h-3.5 min-w-3.5 items-center justify-center rounded-full bg-danger px-1 text-[9.5px] font-bold text-accent-fg tabular-nums">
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
            onClick={() => void api.windowMinimize().catch(reportError)}
            className={windowButton}
          >
            <Minus size={13} />
          </button>
          <button
            type="button"
            aria-label={windowMaximized ? '还原窗口' : '最大化'}
            onClick={() => void api.windowToggleMaximize().catch(reportError)}
            className={windowButton}
          >
            {windowMaximized ? <Copy size={11.5} /> : <Square size={11.5} />}
          </button>
          <button
            type="button"
            aria-label="关闭窗口"
            data-testid="topbar-close-btn"
            onClick={() => void handleCloseButtonClick().catch(reportError)}
            className="inline-flex h-full w-10 items-center justify-center text-ink-secondary hover:bg-[#E81123] hover:text-white transition-colors cursor-pointer"
          >
            <X size={14} />
          </button>
        </div>
      </div>
    </header>
  );
}
