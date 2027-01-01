import { guardAction } from '../runtime/actions';
import { observe } from '../runtime/lifecycle';
import { visibleInterval } from '../runtime/visibleInterval';
import React, { useCallback, useEffect, useMemo, useState } from 'react';
import { Activity, Eye, Monitor, Moon, Play, RefreshCw, Square, Trash2, Zap } from 'lucide-react';
import { api } from '../api/client';
import { flagshipApi, type HibernatedProfile } from '../api/flagshipClient';
import type { LaunchMode, ProfileView, RunningSessionView } from '../api/types';
import { cn } from '../lib/cn';
import { useAppStore } from '../store/useAppStore';
import { useTelemetryStore } from '../store/useTelemetryStore';
import { formatBytes, formatProfileCode } from '../theme/tokens';
import { IdleTabFreezeControls } from './IdleTabFreezeControls';
import { Badge, Button, Select, Switch, Tooltip, toast } from './ui';

const EMPTY_RUNNING: RunningSessionView[] = [];
const EMPTY_PROFILES: ProfileView[] = [];

interface MemoryMonitorPopoverProps {
  onDismiss: () => void;
}

function modeMeta(mode?: LaunchMode): { label: string; variant: 'accent' | 'warning' | 'success' } {
  if (mode === 'headless') return { label: 'AI 无头', variant: 'accent' };
  if (mode === 'stealth') return { label: '隐形后台', variant: 'warning' };
  return { label: '可见', variant: 'success' };
}

function CacheCleanup() {
  const [bytes, setBytes] = useState<number>();
  const [cleaning, setCleaning] = useState(false);
  const scanning = React.useRef(false);
  const generation = React.useRef(0);
  const mb = (n: number) => (n / 1048576).toFixed(2) + ' MB';

  const scan = async () => {
    if (scanning.current || cleaning) return;
    scanning.current = true;
    const id = generation.current;
    try {
      const report = await api.scanBrowserCaches();
      if (id === generation.current) setBytes(report.totalReclaimableBytes);
    } catch {
      if (id === generation.current) setBytes(undefined);
    } finally {
      scanning.current = false;
    }
  };

  const clean = async () => {
    generation.current++;
    setCleaning(true);
    try {
      const report = await api.cleanBrowserCaches();
      setBytes(undefined);
      toast.success(
        `已清理 ${report.filesRemoved} 个文件，释放 ${mb(report.reclaimedBytes)}，跳过 ${report.runningSkipped} 个运行窗口`
      );
    } catch (e) {
      toast.error(String(e));
    } finally {
      setCleaning(false);
    }
  };

  return (
    <div className="flex items-center justify-between gap-2" onMouseEnter={scan} onFocus={scan}>
      <span className="text-[11px] text-ink-muted tabular-nums">
        {bytes === undefined ? '仅清理已关闭窗口，保留登录数据' : `可清理 ${mb(bytes)} · 保留登录数据`}
      </span>
      <Button size="xs" variant="outline" loading={cleaning} onClick={clean} data-testid="memory-clean-cache-btn">
        <Trash2 className="h-3 w-3" />
        清理过期缓存
      </Button>
    </div>
  );
}

export const MemoryMonitorPopover: React.FC<MemoryMonitorPopoverProps> = ({ onDismiss }) => {
  const snapshot = useTelemetryStore((s) => s.memorySnapshot);
  const { setMemorySnapshot } = useTelemetryStore.getState();
  const running = useAppStore((s) => s.bootstrap?.running) ?? EMPTY_RUNNING;
  const profiles = useAppStore((s) => s.bootstrap?.profiles) ?? EMPTY_PROFILES;
  const [background, setBackground] = useState(false);
  const prefs = useAppStore((s) => s.bootstrap?.prefs);
  const { savePreferences, refreshState, setObserverProfileId } = useAppStore.getState();
  const [refreshing, setRefreshing] = useState(false);
  const [optimizing, setOptimizing] = useState(false);
  const [hibernated, setHibernated] = useState<HibernatedProfile[]>([]);
  const refreshId = React.useRef(0);
  const mounted = React.useRef(false);
  const sampling = React.useRef(false);
  const hibernationVersion = React.useRef(0);

  const refreshNow = useCallback(async (mode: 'open' | 'poll' | 'manual' = 'manual') => {
    const poll = mode === 'poll';
    if (!mounted.current || (poll && (sampling.current || document.hidden))) return;
    sampling.current = true;
    const id = ++refreshId.current;
    const version = hibernationVersion.current;
    const initial = useTelemetryStore.getState().memorySnapshot;
    if (!poll) setRefreshing(true);
    try {
      const [next, hibs] = await Promise.all([
        api.getMemoryTelemetry(mode === 'manual'),
        poll ? undefined : flagshipApi.listHibernated().catch(() => []),
      ]);
      if (id !== refreshId.current || (poll && document.hidden)) return;
      if (next && useTelemetryStore.getState().memorySnapshot === initial) setMemorySnapshot(next);
      if (!poll && version === hibernationVersion.current) setHibernated(hibs || []);
    } catch {
      // ignore transient errors
    } finally {
      if (id === refreshId.current) {
        sampling.current = false;
        if (!poll) setRefreshing(false);
      }
    }
  }, [setMemorySnapshot]);

  useEffect(() => {
    mounted.current = true;
    void refreshNow('open');
    const stopVisibility = observe(api.onManagerBackground, setBackground);
    const stop = observe(flagshipApi.onHibernatedUpdated, (list) => {
      hibernationVersion.current++;
      setHibernated(list || []);
    });
    return () => {
      mounted.current = false;
      refreshId.current++;
      stopVisibility();
      stop();
    };
  }, [refreshNow]);

  const poll = running.length > 0 && !background;
  useEffect(() => {
    if (poll) return visibleInterval(() => void refreshNow('poll'), 2000);
  }, [poll, refreshNow]);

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
    rows.sort(
      (a, b) =>
        (b.stats.privateWorkingSetBytes || b.stats.workingSetBytes || b.stats.privateBytes) -
        (a.stats.privateWorkingSetBytes || a.stats.workingSetBytes || a.stats.privateBytes)
    );
    return rows;
  }, [profileMap, sessionMap, snapshot?.profiles]);

  const sysTotal = snapshot?.systemTotalBytes ?? 0;
  const sysUsed = sysTotal > 0 ? Math.max(0, sysTotal - (snapshot?.systemAvailBytes ?? 0)) : 0;
  const sysPct = snapshot?.systemUsedPercent ?? 0;

  return (
    <div
      data-testid="memory-monitor-popover"
      style={{ width: 404, maxWidth: '94vw', maxHeight: 'calc(100vh - 84px)', overflowY: 'auto' }}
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
            任务管理器专用工作集 · 包含子进程
          </div>
        </div>
        <div className="flex items-center gap-1.5">
          <Tooltip content="保留主标签，冻结后台标签并回收 V8 与 Blink 内存">
            <Button
              size="xs"
              variant="outline"
              data-testid="memory-optimize-btn"
              loading={optimizing}
              onClick={async () => {
                setOptimizing(true);
                try {
                  const rep = await flagshipApi.optimizeMemory(undefined, true);
                  await refreshNow();
                  toast.success(
                    `活体瘦身完成：释放物理内存 ${formatBytes(rep.reclaimedWorkingSetBytes)}（瘦身 ${
                      rep.trimmedProcesses
                    } 个进程 · GC ${rep.cdpPurgedTargets} 页）`
                  );
                } catch (e) {
                  toast.error(String(e));
                } finally {
                  setOptimizing(false);
                }
              }}
            >
              <Zap className="h-3 w-3 text-accent" />
              <span>一键瘦身</span>
            </Button>
          </Tooltip>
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
      </div>

      {/* Overview Metric Grid */}
      <div className="grid grid-cols-3 gap-2 p-3 border-b border-hairline bg-subtle/50">
        <div className="rounded-[8px] border border-hairline bg-canvas px-2.5 py-2">
          <div className="text-[10.5px] text-ink-muted">浏览器实际内存</div>
          <div
            data-testid="memory-total-browsers"
            className="mt-0.5 text-[13.5px] font-semibold text-ink tabular-nums"
          >
            {formatBytes(
              snapshot?.totalBrowsersPrivateWorkingSetBytes ||
                snapshot?.totalBrowsersWorkingSetBytes ||
                snapshot?.totalBrowsersPrivateBytes ||
                0
            )}
          </div>
          <div className="text-[10px] text-ink-muted tabular-nums">
            {running.length} 窗 · {snapshot?.totalBrowserProcesses ?? 0} 进程
            <span className="block">提交 {formatBytes(snapshot?.totalBrowsersPrivateBytes ?? 0)}</span>
          </div>
        </div>
        <div className="rounded-[8px] border border-hairline bg-canvas px-2.5 py-2">
          <div className="text-[10.5px] text-ink-muted">主控台 + UI</div>
          <div
            data-testid="memory-manager-bytes"
            className="mt-0.5 text-[13.5px] font-semibold text-ink tabular-nums"
          >
            {formatBytes(
              snapshot?.managerPrivateWorkingSetBytes ||
                snapshot?.managerWorkingSetBytes ||
                snapshot?.managerPrivateBytes ||
                0
            )}
          </div>
          <div className="text-[10px] text-ink-muted tabular-nums">
            {snapshot?.managerProcessCount ?? 0} 进程
            <span className="block">提交 {formatBytes(snapshot?.managerPrivateBytes ?? 0)}</span>
          </div>
        </div>
        <div className="rounded-[8px] border border-hairline bg-canvas px-2.5 py-2">
          <div className="text-[10.5px] text-ink-muted">系统可用内存</div>
          <div className="mt-0.5 text-[13.5px] font-semibold text-ink tabular-nums">
            {formatBytes(snapshot?.systemAvailBytes ?? 0)}
          </div>
          <div className="text-[10px] text-ink-muted tabular-nums">
            已用 {formatBytes(sysUsed)}
            <span className="block">总计 {formatBytes(sysTotal)}</span>
          </div>
        </div>
      </div>

      {/* System RAM Progress Bar + Auto-Hibernation Toggle Switch */}
      <div className="px-3.5 py-2.5 border-b border-hairline flex flex-col gap-2">
        <div className="h-1.5 w-full overflow-hidden rounded-full bg-subtle">
          <div
            className={cn(
              'h-full rounded-full transition-all duration-300',
              sysPct >= 85 ? 'bg-danger' : sysPct >= 70 ? 'bg-warning' : 'bg-accent'
            )}
            style={{ width: `${Math.min(100, Math.max(2, sysPct))}%` }}
          />
        </div>
        <div className="flex items-center justify-between gap-2">
          <span className="text-[11.5px] font-medium text-ink">内核省内存与流畅度模式</span>
          <div style={{ width: 158 }}>
            <Select
              size="sm"
              aria-label="浏览器内存与流畅度模式"
              data-testid="memory-perf-mode-select"
              className="w-full"
              value={prefs?.browserPerformanceMode ?? 'eco'}
              onValueChange={(v) => {
                const mode = v as 'balanced' | 'eco' | 'ultra';
                void savePreferences({ browserPerformanceMode: mode });
                toast.success(
                  mode === 'ultra'
                    ? '已切至「极致低内存」模式（3 进程同站共享 + 无头禁用 GPU + 后台 EcoQoS，新开窗口生效）'
                    : mode === 'balanced'
                      ? '已切至「原版满血」模式（不限制进程数与缓存，新开窗口生效）'
                      : '已切至「流畅省内存」模式（V8 JIT、D3D11 硬件加速与原生内存节省器，新开窗口生效）'
                );
              }}
              options={[
                { value: 'eco', label: '流畅省内存 (推荐)' },
                { value: 'ultra', label: '极致低内存 (超省)' },
                { value: 'balanced', label: '原版满血 (不限)' },
              ]}
            />
          </div>
        </div>
        <div className="flex flex-wrap items-center justify-between gap-2">
          <label className="flex items-center gap-1.5 text-[11.5px] font-medium text-ink cursor-pointer">
            <Switch
              size="sm"
              aria-label="开启智能内存自动休眠"
              data-testid="auto-hibernate-switch"
              checked={Boolean(prefs?.autoHibernateEnabled)}
              onCheckedChange={(v) => {
                void savePreferences({ autoHibernateEnabled: v });
                toast.info(v ? '已开启智能内存自动休眠保护' : '已关闭智能内存自动休眠');
              }}
            />
            <Moon className="h-3 w-3 text-accent" />
            <span>高内存自动休眠</span>
          </label>
          {prefs?.autoHibernateEnabled && (
            <div className="flex items-center gap-1">
              <div style={{ width: 76 }}>
                <Select
                  size="sm"
                  aria-label="触发休眠内存阈值"
                  className="w-full"
                  value={String(prefs.autoHibernateRamPercent ?? 80)}
                  onValueChange={(v) => {
                    const n = Number(v);
                    if (n >= 50) void savePreferences({ autoHibernateRamPercent: n });
                  }}
                  options={[
                    { value: '75', label: '> 75%' },
                    { value: '80', label: '> 80%' },
                    { value: '85', label: '> 85%' },
                    { value: '90', label: '> 90%' },
                  ]}
                />
              </div>
              <div style={{ width: 84 }}>
                <Select
                  size="sm"
                  aria-label="空闲休眠分钟数"
                  className="w-full"
                  value={String(prefs.autoHibernateIdleMins ?? 30)}
                  onValueChange={(v) => {
                    const n = Number(v);
                    if (n >= 5) void savePreferences({ autoHibernateIdleMins: n });
                  }}
                  options={[
                    { value: '15', label: '闲 15m' },
                    { value: '30', label: '闲 30m' },
                    { value: '60', label: '闲 60m' },
                  ]}
                />
              </div>
            </div>
          )}
        </div>
        <IdleTabFreezeControls scope="memory" />
        <CacheCleanup />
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
            const realBytes =
              stats.privateWorkingSetBytes || stats.workingSetBytes || stats.privateBytes;
            const highMem = realBytes >= 1.2 * 1024 * 1024 * 1024;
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
                      内存 {formatBytes(realBytes)}
                    </span>
                    <span>·</span>
                    <span>提交 {formatBytes(stats.privateBytes)}</span>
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
                  <Tooltip content="一键休眠（保存全部标签并释放 100% 内存）">
                    <Button
                      size="icon-xs"
                      variant="ghost"
                      aria-label="休眠释放"
                      data-testid={`memory-hibernate-btn-${stats.profileId}`}
                      onClick={async () => {
                        try {
                          const res = await flagshipApi.hibernateProfile(stats.profileId, 'manual');
                          await refreshState();
                          toast.success(
                            `已休眠「${name}」（保存 ${res.urls.length} 个标签，释放 ${formatBytes(
                              res.freedMemoryBytes
                            )}）`
                          );
                          void refreshNow();
                        } catch (e) {
                          toast.error(String(e));
                        }
                      }}
                    >
                      <Moon className="h-3.5 w-3.5 text-accent" />
                    </Button>
                  </Tooltip>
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
      {/* Hibernated Profiles Quick-Wake Strip */}
      {hibernated.length > 0 && (
        <div
          data-testid="hibernated-profiles-strip"
          className="border-t border-hairline bg-subtle/50 p-2.5 flex flex-col gap-1.5"
        >
          <div className="flex items-center justify-between text-[11.5px] font-semibold text-ink">
            <span className="inline-flex items-center gap-1.5">
              <Moon className="h-3 w-3 text-accent" />
              <span>已休眠待唤醒 ({hibernated.length})</span>
            </span>
          </div>
          {hibernated.slice(0, 5).map((h) => (
            <div
              key={h.profileId}
              data-testid={`hibernated-row-${h.profileId}`}
              className="flex items-center justify-between gap-2 rounded-[8px] border border-hairline bg-canvas px-2.5 py-1.5"
            >
              <div className="min-w-0 flex-1">
                <div className="truncate text-[12px] font-medium text-ink">
                  {formatProfileCode(h.profileId)} {h.profileName}
                </div>
                <div className="text-[10.5px] text-ink-muted tabular-nums">
                  保留 {h.urls.length} 标签 · 已释放 {formatBytes(h.freedMemoryBytes)}
                </div>
              </div>
              <div className="flex items-center gap-1 shrink-0">
                <Button
                  size="xs"
                  variant="primary"
                  data-testid={`memory-wake-btn-${h.profileId}`}
                  onClick={async () => {
                    try {
                      await flagshipApi.wakeHibernated(h.profileId);
                      await refreshState();
                      toast.success(`已秒恢复「${h.profileName}」与全部标签页`);
                      void refreshNow();
                    } catch (e) {
                      toast.error(String(e));
                    }
                  }}
                >
                  <Play className="h-3 w-3" />
                  <span>秒恢复</span>
                </Button>
                <Button
                  size="icon-xs"
                  variant="ghost"
                  aria-label="丢弃休眠记录"
                  onClick={guardAction(async () => {
                    await flagshipApi.discardHibernated(h.profileId);
                    void refreshNow();
                  })}
                >
                  <Trash2 className="h-3 w-3" />
                </Button>
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
};
