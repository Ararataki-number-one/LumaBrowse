import { Suspense, lazy, useEffect, useMemo, useState } from 'react';
import {
  Activity, ChevronDown, ChevronRight, Cpu, Database, FolderKanban, Globe, KeyRound,
  LayoutGrid, Plus, Puzzle, Radar, Settings, ShieldCheck, Smartphone, Terminal, type LucideIcon,
} from 'lucide-react';
import { cn } from '../../lib/cn';
import { useAppStore, type NavPage } from '../../store/useAppStore';
import { useSyncUpdaterStore } from '../../store/useSyncUpdaterStore';
import { Tooltip } from '../ui';
import { PAGE_TITLES, type ShellProps } from './model';

const WorkbenchSidebar = lazy(() =>
  import('../WorkbenchSidebar').then((m) => ({ default: m.WorkbenchSidebar }))
);

const SYS_PAGES: NavPage[] = ['phone-sync', 'roll-call', 'ai-quota', 'kernels', 'data', 'api', 'settings'];
const SIDEBAR_SYS_OPEN_KEY = 'luma_sidebar_sys_open_v1';

function loadSidebarSysOpen(): boolean {
  try {
    return localStorage.getItem(SIDEBAR_SYS_OPEN_KEY) !== '0';
  } catch {
    return true;
  }
}

interface NavItemDef {
  key: NavPage;
  label?: string;
  icon: LucideIcon;
  badge?: string | number;
  badgeTitle?: string;
  badgeRunning?: boolean;
  statusDot?: 'success' | 'accent';
  statusDotTestId?: string;
}

export function SidebarNav({
  space, workbenchView, page, sidebarCollapsed, runningCount, shortcuts, version, readyKernelLabel,
}: ShellProps & { version: string }) {
  const [sysGroupOpen, setSysGroupOpen] = useState<boolean>(loadSidebarSysOpen);
  const syncStatus = useSyncUpdaterStore((s) => s.syncStatus);
  const hasUnskippedUpdate = useSyncUpdaterStore((s) => Boolean(s.updateStatus?.hasUnskippedUpdate));
  const controlApiRunning = useAppStore((s) => Boolean(s.bootstrap?.controlApi.running));
  const list = useAppStore((s) => s.bootstrap?.profiles);
  const activeProfilesCount = useMemo(() => {
    if (!list) return 0;
    let cnt = 0;
    for (let i = 0; i < list.length; i++) {
      if (list[i].trashed === 0 && !list[i].archived) cnt += 1;
    }
    return cnt;
  }, [list]);
  const routesCount = useAppStore((s) => s.bootstrap?.routes.length ?? 0);
  const accountsCount = useAppStore((s) => s.bootstrap?.accounts.length ?? 0);
  const extensionsCount = useAppStore((s) => s.bootstrap?.extensions.length ?? 0);
  const { setPage, setWorkbenchView, setSpace, openQuickCreate } = useAppStore.getState();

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

  if (space === 'workbench') {
    return (
      <Suspense fallback={null}>
        <WorkbenchSidebar
          sidebarCollapsed={sidebarCollapsed}
          workbenchView={workbenchView}
          version={version}
          setWorkbenchView={setWorkbenchView}
          setSpace={setSpace}
        />
      </Suspense>
    );
  }

  const primaryNav: NavItemDef[] = [
    {
      key: 'windows',
      icon: LayoutGrid,
      badge: runningCount > 0 ? `${runningCount}/${activeProfilesCount}` : activeProfilesCount,
      badgeRunning: runningCount > 0,
    },
    {
      key: 'control-hub',
      label: '群控与监控墙',
      icon: Activity,
      badge: runningCount > 0 ? `${runningCount} 运行` : undefined,
      badgeRunning: runningCount > 0,
    },
    { key: 'projects', icon: FolderKanban },
    {
      key: 'proxies',
      icon: Globe,
      badge: routesCount > 0 ? routesCount : undefined,
    },
    {
      key: 'accounts',
      icon: KeyRound,
      badge: accountsCount > 0 ? accountsCount : undefined,
    },
    {
      key: 'extensions',
      icon: Puzzle,
      badge: extensionsCount > 0 ? extensionsCount : undefined,
    },
  ];

  const firstTrustedPeer = syncStatus?.trustedPeers[0] ?? null;
  const systemNav: NavItemDef[] = [
    {
      key: 'phone-sync',
      icon: Smartphone,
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
    { key: 'roll-call', icon: ShieldCheck },
    { key: 'ai-quota', icon: Radar },
    { key: 'kernels', icon: Cpu },
    { key: 'data', icon: Database },
    {
      key: 'api',
      icon: Terminal,
      badge: controlApiRunning ? 'ON' : undefined,
      badgeRunning: controlApiRunning,
    },
    {
      key: 'settings',
      icon: Settings,
      statusDot: hasUnskippedUpdate ? 'accent' : undefined,
      statusDotTestId: 'settings-update-dot',
    },
  ];

  const renderNavItem = (item: NavItemDef) => {
    const active = page === item.key;
    const label = item.label ?? PAGE_TITLES[item.key];
    const Icon = item.icon;
    const btn = (
      <button
        key={item.key}
        type="button"
        data-nav={item.key}
        aria-label={label}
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
          <Icon size={15} strokeWidth={1.75} />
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
            <span className="flex-1 truncate text-left">{label}</span>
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
                  item.badgeRunning ? 'bg-success-soft text-success' : 'bg-subtle text-ink-muted'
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
      <Tooltip key={item.key} content={label} side="right">
        {btn}
      </Tooltip>
    ) : (
      btn
    );
  };

  return (
    <>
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
                <kbd className="rounded-[4px] border border-hairline px-1 py-0 text-[10px] font-mono">
                  {shortcuts.newProfile}
                </kbd>
              </>
            )}
          </button>
        </Tooltip>
      </div>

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
  );
}
