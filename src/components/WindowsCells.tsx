import React from 'react';
import { Play, RotateCcw, ShieldCheck, Square, Trash2 } from 'lucide-react';
import type { BridgeSnapshot, DetectedEngine, ProfileView } from '../api/types';
import { cn } from '../lib/cn';
import { useTelemetryStore } from '../store/useTelemetryStore';
import { formatBytes, resolveActualKernelMeta } from '../theme/tokens';
import { Badge, Button, Tooltip } from './ui';

export interface LumaPerfCounters {
  tableRenders: number;
  rowCellRenders: Record<number, number>;
  trafficCellRenders: Record<number, number>;
  bootstrapFetchCalls: number;
  optimisticRollbacks: number;
}

declare global {
  interface Window {
    __LUMA_PERF__?: LumaPerfCounters;
  }
}

export function getPerfCounters(): LumaPerfCounters {
  if (typeof window === 'undefined') {
    return {
      tableRenders: 0,
      rowCellRenders: {},
      trafficCellRenders: {},
      bootstrapFetchCalls: 0,
      optimisticRollbacks: 0,
    };
  }
  if (!window.__LUMA_PERF__) {
    window.__LUMA_PERF__ = {
      tableRenders: 0,
      rowCellRenders: {},
      trafficCellRenders: {},
      bootstrapFetchCalls: 0,
      optimisticRollbacks: 0,
    };
  }
  return window.__LUMA_PERF__;
}

export function recordRowCellRender(profileId: number) {
  const perf = getPerfCounters();
  perf.rowCellRenders[profileId] = (perf.rowCellRenders[profileId] ?? 0) + 1;
}

export function recordTrafficCellRender(profileId: number) {
  const perf = getPerfCounters();
  perf.trafficCellRenders[profileId] = (perf.trafficCellRenders[profileId] ?? 0) + 1;
}

interface LiveKernelTrafficCellProps {
  profileId: number;
  runtime: string;
  browserVersion: string;
  timezone: string;
  screenWidth: number;
  screenHeight: number;
  isRunning: boolean;
  initialTabsCount: number;
  initialBridge: BridgeSnapshot | null;
  detectedEngines: DetectedEngine[] | undefined;
  onInspect: (profileId: number, tab: string) => void;
  lightweight?: boolean;
}

/**
 * Isolated telemetry cell subscribed exclusively to `useTelemetryStore` for its own `profileId`.
 * Non-running rows select constant `undefined` and incur strictly 0 re-renders on 1 Hz `proxy-traffic` ticks.
 */
export const LiveKernelTrafficCell: React.FC<LiveKernelTrafficCellProps> = React.memo(
  ({
    profileId,
    runtime,
    browserVersion,
    timezone,
    screenWidth,
    screenHeight,
    isRunning,
    initialTabsCount,
    initialBridge,
    detectedEngines,
    onInspect,
    lightweight = false,
  }) => {
    const liveBridge = useTelemetryStore((s) =>
      isRunning ? s.trafficByProfileId[profileId] : undefined
    );
    const liveTabsCount = useTelemetryStore((s) =>
      isRunning ? s.tabsCountByProfileId[profileId] : undefined
    );
    const liveTick = useTelemetryStore((s) =>
      isRunning ? (s.trafficTicksByProfileId[profileId] ?? 0) : 0
    );

    recordTrafficCellRender(profileId);

    const bridge = isRunning ? (liveBridge ?? initialBridge) : null;
    const tabsCount = isRunning ? (liveTabsCount ?? initialTabsCount) : 0;
    const isCamoucat = runtime === 'camoucat';
    const kmeta = resolveActualKernelMeta(runtime, detectedEngines, browserVersion);
    const badgeVariant = isCamoucat
      ? 'warning'
      : kmeta.isFingerprintPatched
        ? 'success'
        : 'accent';
    const subTitle = bridge
      ? `本地桥接 127.0.0.1:${bridge.port} · ${bridge.mode.toUpperCase()} · 连接 ${bridge.connections}`
      : `${kmeta.title} (${kmeta.modeTag}) · ${timezone} · ${screenWidth}×${screenHeight}`;
    const subText = bridge
      ? `${bridge.mode === 'direct' ? '直连' : bridge.mode.toUpperCase()} · 出 ${formatBytes(bridge.bytesUp)} / 入 ${formatBytes(bridge.bytesDown)}`
      : `${timezone || '自动时区'} · ${screenWidth}×${screenHeight}`;

    if (lightweight) {
      return (
        <div
          data-traffic-tick={isRunning ? liveTick : undefined}
          onClick={() => onInspect(profileId, isRunning ? 'tabs' : 'overview')}
          className="flex flex-col gap-0.5 cursor-pointer min-w-0 pr-1"
        >
          <div className="flex items-center gap-1.5 min-w-0">
            <Badge
              variant={badgeVariant}
              title={`${kmeta.title} · ${kmeta.modeTag}`}
              className="py-0 px-1.5 text-[10.5px]"
            >
              {kmeta.isFingerprintPatched && <ShieldCheck className="h-2.5 w-2.5 shrink-0" />}
              <span>{kmeta.shortBadge}</span>
            </Badge>
            {isRunning && (
              <span
                data-testid={`live-tabs-badge-${profileId}`}
                className="inline-flex items-center gap-1 rounded-full bg-success-soft border border-success/25 px-1.5 py-0 text-[10.5px] font-semibold text-success tabular-nums shrink-0"
              >
                <span className="h-1.5 w-1.5 rounded-full bg-success" />
                {tabsCount} 标签
              </span>
            )}
          </div>
          <span
            title={subTitle}
            data-testid={bridge ? `live-traffic-${profileId}` : undefined}
            className={cn(
              'tabular-nums truncate text-[11px] block',
              bridge ? 'text-ink-secondary' : 'text-ink-muted'
            )}
          >
            {subText}
          </span>
        </div>
      );
    }

    return (
      <div
        data-traffic-tick={isRunning ? liveTick : undefined}
        onClick={() => onInspect(profileId, isRunning ? 'tabs' : 'overview')}
        className="flex flex-col gap-0.5 cursor-pointer min-w-0 pr-1"
      >
        <div className="flex items-center gap-1.5 min-w-0">
          <Tooltip content={`${kmeta.title} · ${kmeta.modeTag}`}>
            <Badge variant={badgeVariant} className="py-0 px-1.5 text-[10.5px]">
              {kmeta.isFingerprintPatched && <ShieldCheck className="h-2.5 w-2.5 shrink-0" />}
              <span>{kmeta.shortBadge}</span>
            </Badge>
          </Tooltip>
          {isRunning && (
            <span
              data-testid={`live-tabs-badge-${profileId}`}
              className="inline-flex items-center gap-1 rounded-full bg-success-soft border border-success/25 px-1.5 py-0 text-[10.5px] font-semibold text-success tabular-nums shrink-0"
            >
              <span className="h-1.5 w-1.5 rounded-full bg-success" />
              {tabsCount} 标签
            </span>
          )}
        </div>
        <Tooltip content={subTitle}>
          <span
            data-testid={bridge ? `live-traffic-${profileId}` : undefined}
            className={cn(
              'tabular-nums truncate text-[11px] block',
              bridge ? 'text-ink-secondary' : 'text-ink-muted'
            )}
          >
            {subText}
          </span>
        </Tooltip>
      </div>
    );
  }
);

interface MemoActionCellProps {
  profile: ProfileView;
  isTrash: boolean;
  isRunning: boolean;
  onOpenOrFocus: (p: ProfileView) => void;
  onCloseProfile: (p: ProfileView) => void;
  onRestoreProfile: (p: ProfileView) => void;
  onPurgeProfile?: (p: ProfileView) => void;
  lightweight?: boolean;
}

export const MemoActionCell: React.FC<MemoActionCellProps> = React.memo(
  ({
    profile,
    isTrash,
    isRunning,
    onOpenOrFocus,
    onCloseProfile,
    onRestoreProfile,
    onPurgeProfile,
    lightweight = false,
  }) => {
    recordRowCellRender(profile.id);

    if (lightweight) {
      if (isTrash) {
        return (
          <div className="inline-flex items-center gap-1">
            <button
              type="button"
              data-testid={`restore-profile-btn-${profile.id}`}
              onClick={() => onRestoreProfile(profile)}
              className="inline-flex h-7 items-center gap-1 rounded-[7px] border border-strong bg-canvas px-2 text-[11.5px] font-medium text-ink hover:bg-subtle transition-colors cursor-pointer"
            >
              <RotateCcw className="h-3 w-3" />
              <span>恢复</span>
            </button>
            {onPurgeProfile && (
              <button
                type="button"
                aria-label={`彻底删除 ${profile.config.name}`}
                title="彻底删除并释放磁盘缓存"
                data-testid={`purge-profile-btn-${profile.id}`}
                onClick={() => onPurgeProfile(profile)}
                className="inline-flex h-7 w-7 items-center justify-center rounded-[7px] border border-danger/30 text-danger hover:bg-danger-soft transition-colors cursor-pointer"
              >
                <Trash2 className="h-3 w-3" />
              </button>
            )}
          </div>
        );
      }
      return (
        <div className="inline-flex items-center gap-1">
          <button
            type="button"
            data-testid={`open-profile-btn-${profile.id}`}
            onClick={() => onOpenOrFocus(profile)}
            className={cn(
              'inline-flex h-7 items-center gap-1 rounded-[7px] px-2 text-[11.5px] font-medium border transition-colors cursor-pointer whitespace-nowrap',
              isRunning
                ? 'bg-accent-soft border-accent/35 text-accent hover:bg-accent/15'
                : 'bg-canvas border-strong text-ink hover:bg-subtle'
            )}
          >
            <Play className="h-3 w-3" />
            <span>{isRunning ? '查看' : '打开'}</span>
          </button>
          {isRunning && (
            <button
              type="button"
              aria-label={`关闭 ${profile.config.name}`}
              title="关闭该运行窗口"
              data-testid={`close-profile-btn-${profile.id}`}
              onClick={() => onCloseProfile(profile)}
              className="inline-flex h-7 w-7 items-center justify-center rounded-[7px] border border-danger/30 text-danger hover:bg-danger-soft transition-colors cursor-pointer"
            >
              <Square className="h-2.5 w-2.5" />
            </button>
          )}
        </div>
      );
    }

    if (isTrash) {
      return (
        <div className="inline-flex items-center gap-1">
          <Button
            size="sm"
            variant="outline"
            data-testid={`restore-profile-btn-${profile.id}`}
            onClick={() => onRestoreProfile(profile)}
          >
            <RotateCcw className="h-3 w-3" />
            <span>恢复</span>
          </Button>
          {onPurgeProfile && (
            <Tooltip content="彻底删除并释放磁盘缓存">
              <Button
                size="icon-sm"
                variant="danger-outline"
                aria-label={`彻底删除 ${profile.config.name}`}
                data-testid={`purge-profile-btn-${profile.id}`}
                onClick={() => onPurgeProfile(profile)}
              >
                <Trash2 className="h-3 w-3" />
              </Button>
            </Tooltip>
          )}
        </div>
      );
    }

    return (
      <div className="inline-flex items-center gap-1">
        <Button
          size="sm"
          variant={isRunning ? 'secondary' : 'outline'}
          data-testid={`open-profile-btn-${profile.id}`}
          onClick={() => onOpenOrFocus(profile)}
          className={cn(
            isRunning && 'bg-accent-soft border-accent/35 text-accent hover:bg-accent/15'
          )}
        >
          <Play className="h-3 w-3" />
          <span>{isRunning ? '查看' : '打开窗口'}</span>
        </Button>
        {isRunning && (
          <Tooltip content="安全关闭该浏览器窗口">
            <Button
              size="icon-sm"
              variant="danger-outline"
              aria-label={`关闭 ${profile.config.name}`}
              data-testid={`close-profile-btn-${profile.id}`}
              onClick={() => onCloseProfile(profile)}
            >
              <Square className="h-2.5 w-2.5" />
            </Button>
          </Tooltip>
        )}
      </div>
    );
  }
);
