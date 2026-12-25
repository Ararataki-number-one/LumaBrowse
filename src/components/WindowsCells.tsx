import React from 'react';
import { Button, Space, Tag, Tooltip } from 'antd';
import {
  Play,
  RotateCcw,
  ShieldCheck,
  Square,
  Trash2,
} from 'lucide-react';
import type {
  BridgeSnapshot,
  DetectedEngine,
  ProfileView,
} from '../api/types';
import { useTelemetryStore } from '../store/useTelemetryStore';
import {
  formatBytes,
  resolveActualKernelMeta,
} from '../theme/tokens';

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
    // Subscribe to tick counter on running profiles so even 0-delta heartbeats reflect cleanly
    const liveTick = useTelemetryStore((s) =>
      isRunning ? (s.trafficTicksByProfileId[profileId] ?? 0) : 0
    );

    recordTrafficCellRender(profileId);

    const bridge = isRunning ? (liveBridge ?? initialBridge) : null;
    const tabsCount = isRunning ? (liveTabsCount ?? initialTabsCount) : 0;
    const isCamoucat = runtime === 'camoucat';
    const kmeta = resolveActualKernelMeta(runtime, detectedEngines, browserVersion);
    const badgeTone = isCamoucat ? 'purple' : kmeta.isFingerprintPatched ? 'green' : 'blue';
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
          style={{
            display: 'flex',
            flexDirection: 'column',
            gap: 2,
            cursor: 'pointer',
            minWidth: 0,
            paddingRight: 4,
          }}
          onClick={() => onInspect(profileId, isRunning ? 'tabs' : 'overview')}
        >
          <div style={{ display: 'flex', alignItems: 'center', gap: 5, minWidth: 0 }}>
            <span
              className={`luma-vkernel-badge ${badgeTone}`}
              title={`${kmeta.title} · ${kmeta.modeTag}`}
            >
              {kmeta.isFingerprintPatched && <ShieldCheck size={11} />}
              <span>{kmeta.shortBadge}</span>
            </span>
            {isRunning && (
              <span
                className="luma-live-tabs-pill tabular-nums"
                data-testid={`live-tabs-badge-${profileId}`}
              >
                <span className="luma-live-dot" />
                {tabsCount} 标签
              </span>
            )}
          </div>
          <span
            title={subTitle}
            className="tabular-nums"
            data-testid={bridge ? `live-traffic-${profileId}` : undefined}
            style={{
              fontSize: 11.5,
              color: bridge ? 'var(--luma-text-secondary)' : 'var(--luma-text-muted)',
              overflow: 'hidden',
              textOverflow: 'ellipsis',
              whiteSpace: 'nowrap',
              display: 'block',
            }}
          >
            {subText}
          </span>
        </div>
      );
    }

    return (
      <div
        data-traffic-tick={isRunning ? liveTick : undefined}
        style={{
          display: 'flex',
          flexDirection: 'column',
          gap: 2,
          cursor: 'pointer',
          minWidth: 0,
          paddingRight: 4,
        }}
        onClick={() => onInspect(profileId, isRunning ? 'tabs' : 'overview')}
      >
        <div style={{ display: 'flex', alignItems: 'center', gap: 5, minWidth: 0 }}>
          <Tooltip title={`${kmeta.title} · ${kmeta.modeTag}`}>
            <Tag
              icon={
                kmeta.isFingerprintPatched ? (
                  <ShieldCheck size={11} style={{ marginRight: 3, verticalAlign: -1 }} />
                ) : undefined
              }
              color={badgeTone}
              style={{ margin: 0, fontSize: 11, lineHeight: '18px', paddingInline: 5 }}
            >
              {kmeta.shortBadge}
            </Tag>
          </Tooltip>
          {isRunning && (
            <span
              className="luma-live-tabs-pill tabular-nums"
              data-testid={`live-tabs-badge-${profileId}`}
            >
              <span className="luma-live-dot" />
              {tabsCount} 标签
            </span>
          )}
        </div>
        <Tooltip title={subTitle}>
          <span
            className="tabular-nums"
            data-testid={bridge ? `live-traffic-${profileId}` : undefined}
            style={{
              fontSize: 11.5,
              color: bridge ? 'var(--luma-text-secondary)' : 'var(--luma-text-muted)',
              overflow: 'hidden',
              textOverflow: 'ellipsis',
              whiteSpace: 'nowrap',
              display: 'block',
            }}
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
          <div style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}>
            <button
              type="button"
              className="luma-vaction-btn"
              data-testid={`restore-profile-btn-${profile.id}`}
              onClick={() => onRestoreProfile(profile)}
            >
              <RotateCcw size={12} />
              <span>恢复</span>
            </button>
            {onPurgeProfile && (
              <button
                type="button"
                aria-label={`彻底删除 ${profile.config.name}`}
                title="彻底删除并释放磁盘缓存"
                className="luma-vaction-btn danger icon-only"
                data-testid={`purge-profile-btn-${profile.id}`}
                onClick={() => onPurgeProfile(profile)}
              >
                <Trash2 size={12} />
              </button>
            )}
          </div>
        );
      }
      return (
        <div style={{ display: 'inline-flex', alignItems: 'center', gap: 5 }}>
          <button
            type="button"
            className={`luma-vaction-btn${isRunning ? ' running' : ''}`}
            data-testid={`open-profile-btn-${profile.id}`}
            onClick={() => onOpenOrFocus(profile)}
          >
            <Play size={12} />
            <span>{isRunning ? '查看' : '打开窗口'}</span>
          </button>
          {isRunning && (
            <button
              type="button"
              aria-label={`关闭 ${profile.config.name}`}
              title="关闭该运行窗口"
              className="luma-vaction-btn danger icon-only"
              data-testid={`close-profile-btn-${profile.id}`}
              onClick={() => onCloseProfile(profile)}
            >
              <Square size={11} />
            </button>
          )}
        </div>
      );
    }
    if (isTrash) {
      return (
        <Space size={4}>
          <Button
            size="small"
            data-testid={`restore-profile-btn-${profile.id}`}
            icon={<RotateCcw size={13} />}
            onClick={() => onRestoreProfile(profile)}
          >
            恢复
          </Button>
          {onPurgeProfile && (
            <Tooltip title="彻底删除并释放磁盘缓存">
              <Button
                size="small"
                danger
                aria-label={`彻底删除 ${profile.config.name}`}
                data-testid={`purge-profile-btn-${profile.id}`}
                icon={<Trash2 size={12} />}
                onClick={() => onPurgeProfile(profile)}
              />
            </Tooltip>
          )}
        </Space>
      );
    }
    return (
      <Space size={5}>
        <Button
          size="small"
          type={isRunning ? 'primary' : 'default'}
          ghost={isRunning}
          data-testid={`open-profile-btn-${profile.id}`}
          icon={<Play size={12} />}
          style={{
            borderRadius: 7,
            fontWeight: 500,
            height: 28,
            paddingInline: 8,
            fontSize: 12.5,
          }}
          onClick={() => onOpenOrFocus(profile)}
        >
          {isRunning ? '查看' : '打开窗口'}
        </Button>
        {isRunning && (
          <Tooltip title="关闭该运行窗口">
            <Button
              size="small"
              danger
              aria-label={`关闭 ${profile.config.name}`}
              data-testid={`close-profile-btn-${profile.id}`}
              icon={<Square size={11} />}
              style={{ height: 28, width: 28, padding: 0 }}
              onClick={() => onCloseProfile(profile)}
            />
          </Tooltip>
        )}
      </Space>
    );
  }
);
