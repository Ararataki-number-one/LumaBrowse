import type React from 'react';
import { Globe, LayoutDashboard, PanelLeftClose } from 'lucide-react';
import { cn } from '../lib/cn';
import { useAppStore } from '../store/useAppStore';
import { BrandLogo } from './BrandLogo';
import { SidebarNav } from './app-shell/SidebarNav';
import { Topbar } from './app-shell/Topbar';
import { useShellShortcuts } from './app-shell/useShellShortcuts';
import { Tooltip } from './ui';

function spaceButton(active: boolean) {
  return cn(
    'inline-flex h-[26px] items-center justify-center gap-1.5 rounded-[6px] text-[12px] font-medium transition-all cursor-pointer select-none',
    active
      ? 'bg-canvas text-ink shadow-[0_1px_2px_rgba(0,0,0,0.06)] border border-hairline'
      : 'text-ink-secondary hover:text-ink border border-transparent'
  );
}

export const AppShell: React.FC<{ children: React.ReactNode }> = ({ children }) => {
  const space = useAppStore((s) => s.space);
  const workbenchView = useAppStore((s) => s.workbenchView);
  const page = useAppStore((s) => s.page);
  const sidebarCollapsed = useAppStore((s) => s.sidebarCollapsed);
  const version = useAppStore((s) => s.bootstrap?.version ?? '5.4.0');
  const detectedEngines = useAppStore((s) => s.bootstrap?.detectedEngines);
  const runningCount = useAppStore((s) => s.bootstrap?.running.length ?? 0);
  const shortcuts = useShellShortcuts();
  const { setSidebarCollapsed, setSpace } = useAppStore.getState();

  const detectedChromium = detectedEngines?.find((e) => e.family === 'chromium');
  const detectedCamoucat = detectedEngines?.find((e) => e.family === 'camoucat');
  const detectedServo = detectedEngines?.find((e) => e.family === 'servo');
  const kernelReady = Boolean(
    detectedChromium?.available || detectedCamoucat?.available || detectedServo?.available
  );
  const readyKernelLabel = detectedChromium?.available
    ? detectedChromium.isFingerprintPatched
      ? `FP-Chromium ${detectedChromium.version.split('.')[0] || ''}`.trim()
      : `${detectedChromium.detectedName || 'Chromium'} ${
          detectedChromium.version.split('.')[0] || ''
        }`.trim()
    : detectedCamoucat?.available
      ? `Camoucat ${detectedCamoucat.version}`
      : detectedServo?.available
        ? `Servo ${detectedServo.version || 'Rust'}`.trim()
        : '未安装内核';
  const shell = {
    space, workbenchView, page, sidebarCollapsed, runningCount, shortcuts, kernelReady, readyKernelLabel,
  };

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
                lulu浏览器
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
            <Tooltip content={space === 'browser' ? '切换到个人工作台' : '切回浏览器空间'} side="right">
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
                className={spaceButton(space === 'browser')}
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
                className={spaceButton(space === 'workbench')}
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

        <SidebarNav {...shell} version={version} />
      </aside>

      {/* Right Main Column: Trimmed Edge-like Frameless Titlebar + Floating Rounded Work Canvas */}
      <div className="flex flex-1 min-w-0 min-h-0 flex-col overflow-hidden">
        <Topbar {...shell} />

        {/* Rounded Elevated Work Canvas Floating inside Mica Alt Shell */}
        <main className="flex flex-1 min-h-0 min-w-0 flex-col overflow-hidden mr-2 mb-2 rounded-[12px] bg-canvas border border-[var(--luma-border-canvas)] shadow-[var(--luma-shadow-canvas)] relative">
          {children}
        </main>
      </div>
    </div>
  );
};
