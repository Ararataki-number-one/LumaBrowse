import React, { useCallback, useEffect, useMemo, useState } from 'react';
import { Activity, Eye, Monitor, RefreshCw, Square } from 'lucide-react';
import { api } from '../api/client';
import type { LaunchMode, ProfileView, RunningSessionView } from '../api/types';
import { cn } from '../lib/cn';
import { useAppStore } from '../store/useAppStore';
import { useTelemetryStore } from '../store/useTelemetryStore';
import { formatBytes, formatProfileCode } from '../theme/tokens';
import { Badge, Button, Tooltip, toast } from './ui';

interface MemoryMonitorPopoverProps {
  onDismiss: () => void;
}

function modeMeta(mode?: LaunchMode): { label: string; variant: 'accent' | 'warning' | 'success' } {
  if (mode === 'headless') return { label: 'AI 无头', variant: 'accent' };
  if (mode === 'stealth') return { label: '隐形后台', variant: 'warning' };
  return { label: '可见', variant: 'success' };
}

export const MemoryMonitorPopover: React.FC<MemoryMonitorPopoverProps> = ({ onDismiss }) => {
  const snapshot = useTelemetryStore((s) => s.memorySnapshot);
  const setMemorySnapshot = useTelemetryStore((s) => s.setMemorySnapshot);
  const running = useAppStore((s) => s.bootstrap?.running ?? []);
  const profiles = useAppStore((s) => s.bootstrap?.profiles ?? []);
  const setObserverProfileId = useAppStore((s) => s.setObserverProfileId);
  const [refreshing, setRefreshing] = useState(false);

  const refreshNow = useCallback(async () => {
    setRefreshing(true);
    try {
      const next = await api.getMemoryTelemetry();
      if (next) setMemorySnapshot(next);
    } catch {
      // ignore transient errors
    } finally {
      setRefreshing(false);
    }
  }, [setMemorySnapshot]);

  useEffect(() => {
    void refreshNow();
  }, [refreshNow]);

  const profileMap = useMemo(() => {
    const m = new Map<number, ProfileView>();
    for (const p of profiles) m.set(p.id, p);
    return m;
  }, [profiles]);

  const sessionMap = useMemo(() => {
    const m = new Map<number, RunningSessionView>();
    for (const r of running) m.set(r.profileId, r);
    return m;
  }, [running]);

  const ranked = useMemo(() => {
    const rows = (snapshot?.profiles ?? []).map((item) => ({
      stats: item,
      session: sessionMap.get(item.profileId),
      profile: profileMap.get(item.profileId),
    }));
    rows.sort((a, b) => b.stats.privateBytes - a.stats.privateBytes);
    return rows;
  }, [profileMap, sessionMap, snapshot?.profiles]);

  const sysTotal = snapshot?.systemTotalBytes ?? 0;
  const sysUsed = sysTotal > 0 ? Math.max(0, sysTotal - (snapshot?.systemAvailBytes ?? 0)) : 0;
  const sysPct = snapshot?.systemUsedPercent ?? 0;

  return (
    <div
      data-testid="memory-monitor-popover"
      style={{ width: 404, maxWidth: '94vw' }}
      className="flex flex-col"
    >
      <div className="flex items-center justify-between gap-2 px-3.5 py-2.5 border-b border-hairline">
        <div>
          <div className="flex items-center gap-1.5 text-[13px] font-semibold text-ink">
            <Activity className="h-3.5 w-3.5 text-accent" />
            <span>实时浏览器内存监控</span>
            <Badge variant={sysPct >= 85 ? 'danger' : sysPct >= 70 ? 'warning' : 'success'}>
              系统 {sysPct}%
            </Badge>
          </div>
          <div className="text-[11px] text-ink-muted mt-0.5 tabular-nums">
            统计完整子进程树（主进程 + GPU + 渲染器 + 网络服务）
          </div>
        </div>
        <Tooltip content="立即刷新内存采样">
          <Button
            size="icon-xs"
            variant="outline"
            aria-label="刷新内存"
            data-testid="memory-refresh-btn"
            onClick={() => void refreshNow()}
          >
            <RefreshCw className={cn('h-3.5 w-3.5', refreshing && 'animate-spin')} />
          </Button>
        </Tooltip>
      </div>

      {/* Overview Metric Grid */}
      <div className="grid grid-cols-3 gap-2 p-3 border-b border-hairline bg-subtle/50">
        <div className="rounded-[8px] border border-hairline bg-canvas px-2.5 py-2">
          <div className="text-[10.5px] text-ink-muted">浏览器总占用</div>
          <div
            data-testid="memory-total-browsers"
            className="mt-0.5 text-[13.5px] font-semibold text-ink tabular-nums"
          >
            {formatBytes(snapshot?.totalBrowsersPrivateBytes ?? 0)}
          </div>
          <div className="text-[10px] text-ink-muted tabular-nums">
            {running.length} 窗 · {snapshot?.totalBrowserProcesses ?? 0} 进程
          </div>
        </div>
        <div className="rounded-[8px] border border-hairline bg-canvas px-2.5 py-2">
          <div className="text-[10.5px] text-ink-muted">主控台 + UI</div>
          <div
            data-testid="memory-manager-bytes"
            className="mt-0.5 text-[13.5px] font-semibold text-ink tabular-nums"
          >
            {formatBytes(snapshot?.managerPrivateBytes ?? 0)}
          </div>
          <div className="text-[10px] text-ink-muted tabular-nums">
            工作集 {formatBytes(snapshot?.managerWorkingSetBytes ?? 0)}
          </div>
        </div>
        <div className="rounded-[8px] border border-hairline bg-canvas px-2.5 py-2">
          <div className="text-[10.5px] text-ink-muted">系统可用内存</div>
          <div className="mt-0.5 text-[13.5px] font-semibold text-ink tabular-nums">
            {formatBytes(snapshot?.systemAvailBytes ?? 0)}
          </div>
          <div className="text-[10px] text-ink-muted tabular-nums">
            已用 {formatBytes(sysUsed)} / {formatBytes(sysTotal)}
          </div>
        </div>
      </div>

      {/* System RAM Progress Bar */}
      <div className="px-3.5 py-2 border-b border-hairline">
        <div className="h-1.5 w-full overflow-hidden rounded-full bg-subtle">
          <div
            className={cn(
              'h-full rounded-full transition-all duration-300',
              sysPct >= 85 ? 'bg-danger' : sysPct >= 70 ? 'bg-warning' : 'bg-accent'
            )}
            style={{ width: `${Math.min(100, Math.max(2, sysPct))}%` }}
          />
        </div>
      </div>

      {/* Per-Profile Process-Tree Breakdown */}
      <div style={{ maxHeight: 260 }} className="overflow-y-auto p-1.5">
        {ranked.length === 0 ? (
          <div className="px-3 py-6 text-center text-[12px] text-ink-muted">
            当前暂无运行中的浏览器窗口；启动普通、AI 无头或隐形窗口后将实时显示每个窗口的进程树内存排行。
          </div>
        ) : (
          ranked.map(({ stats, session, profile }) => {
            const name = profile?.config.name ?? `窗口 #${stats.profileId}`;
            const m = modeMeta(session?.launchMode);
            const highMem = stats.privateBytes >= 1.5 * 1024 * 1024 * 1024;
            return (
              <div
                key={stats.profileId}
                data-testid={`memory-profile-row-${stats.profileId}`}
                className="flex items-center justify-between gap-2 rounded-[8px] px-2.5 py-2 hover:bg-hover/70 transition-colors"
              >
                <div className="min-w-0 flex-1">
                  <div className="flex items-center gap-1.5 min-w-0">
                    <span className="tabular-nums text-[11px] font-semibold text-accent shrink-0">
                      {formatProfileCode(stats.profileId)}
                    </span>
                    <span className="truncate text-[12.5px] font-medium text-ink">{name}</span>
                    <Badge variant={m.variant} className="py-0 px-1.5 text-[10px] shrink-0">
                      {m.label}
                    </Badge>
                  </div>
                  <div className="mt-0.5 flex items-center gap-2 text-[11px] text-ink-muted tabular-nums">
                    <span className={cn('font-semibold', highMem ? 'text-warning' : 'text-ink-secondary')}>
                      私有 {formatBytes(stats.privateBytes)}
                    </span>
                    <span>·</span>
                    <span>物理 {formatBytes(stats.workingSetBytes)}</span>
                    <span>·</span>
                    <span>{stats.processCount} 进程</span>
                  </div>
                </div>
                <div className="flex items-center gap-0.5 shrink-0">
                  {(session?.cdpPort || session?.webdriverPort) && (
                    <Tooltip content="零重启实时观察画面">
                      <Button
                        size="icon-xs"
                        variant="ghost"
                        aria-label="实时观察"
                        onClick={() => {
                          onDismiss();
                          setObserverProfileId(stats.profileId);
                        }}
                      >
                        <Eye className="h-3.5 w-3.5 text-accent" />
                      </Button>
                    </Tooltip>
                  )}
                  {session && session.launchMode && session.launchMode !== 'visible' && (
                    <Tooltip content="切换为可见桌面窗口">
                      <Button
                        size="icon-xs"
                        variant="ghost"
                        aria-label="切为可见"
                        onClick={async () => {
                          try {
                            await api.switchProfileMode(stats.profileId, 'visible');
                            toast.success(`已将「${name}」切换为可见窗口`);
                          } catch (e) {
                            toast.error(String(e));
                          }
                        }}
                      >
                        <Monitor className="h-3.5 w-3.5" />
                      </Button>
                    </Tooltip>
                  )}
                  <Tooltip content="关闭窗口释放内存">
                    <Button
                      size="icon-xs"
                      variant="ghost"
                      aria-label="关闭释放"
                      className="text-danger hover:bg-danger-soft hover:text-danger"
                      onClick={async () => {
                        try {
                          await api.closeProfile(stats.profileId);
                          toast.success(`已关闭「${name}」并释放内存`);
                          void refreshNow();
                        } catch (e) {
                          toast.error(String(e));
                        }
                      }}
                    >
                      <Square className="h-3 w-3" />
                    </Button>
                  </Tooltip>
                </div>
              </div>
            );
          })
        )}
      </div>
    </div>
  );
};
