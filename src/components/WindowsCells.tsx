import React from 'react';
import { Button, Space, Tag, Tooltip } from 'antd';
import {
  Globe,
  GripVertical,
  Info,
  MoreVertical,
  Play,
  Plus,
  RotateCcw,
  ShieldCheck,
  Square,
  Star,
  Trash2,
} from 'lucide-react';
import type {
  BridgeSnapshot,
  DetectedEngine,
  ProfileView,
  RouteView,
  RunningSessionView,
} from '../api/types';
import { useTelemetryStore } from '../store/useTelemetryStore';
import {
  TAG_PALETTE,
  formatBytes,
  formatProfileCode,
  formatShortTime,
  formatTimestamp,
  getProfileColorDot,
  inferCountryCode,
  resolveActualKernelMeta,
} from '../theme/tokens';
import { EnvChainBadge } from './BrandLogo';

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

function estimateTagWidth(tag: string): number {
  let w = 14;
  for (const ch of tag) w += ch.charCodeAt(0) > 255 ? 11.5 : 6.8;
  return Math.ceil(w);
}

function fitVirtualTags(tags: string[], colWidth: number): { visible: string[]; extra: number } {
  if (tags.length === 0) return { visible: [], extra: 0 };
  const avail = Math.max(48, colWidth - 20);
  const visible: string[] = [];
  let used = 0;
  for (let i = 0; i < tags.length; i++) {
    const pillW = Math.min(estimateTagWidth(tags[i]), avail);
    const gap = visible.length > 0 ? 4 : 0;
    const reserveExtra = tags.length - (i + 1) > 0 ? 30 : 0;
    if (visible.length === 0 || used + gap + pillW + reserveExtra <= avail) {
      visible.push(tags[i]);
      used += gap + pillW;
    } else {
      break;
    }
  }
  return { visible, extra: tags.length - visible.length };
}

export interface VirtualProfileRowProps {
  profile: ProfileView;
  virtualIndex: number;
  startY: number;
  height: number;
  checked: boolean;
  focused?: boolean;
  isTrash: boolean;
  resolvedDark: boolean;
  needsHorizontalScroll: boolean;
  session: RunningSessionView | undefined;
  matchedRoute: RouteView | null;
  detectedEngines: DetectedEngine[] | undefined;
  tagColors: Record<string, number> | undefined;
  colWidths: Record<string, number>;
  showKernel: boolean;
  showNote: boolean;
  showTags: boolean;
  showProject: boolean;
  showLastUsed: boolean;
  onToggleSelect: (id: number, checked: boolean) => void;
  onToggleFavorite: (p: ProfileView) => void;
  onOpenOrFocus: (p: ProfileView) => void;
  onCloseProfile: (p: ProfileView) => void;
  onRestoreProfile: (p: ProfileView) => void;
  onPurgeProfile?: (p: ProfileView) => void;
  onInspect: (profileId: number, tab: string) => void;
  onOpenProxyModal: (p: ProfileView) => void;
  onOpenContextMenu: (p: ProfileView, x: number, y: number) => void;
}

/**
 * Ultra-lightweight `React.memo` virtualized row for 500-3,000+ profile 60fps scrolling.
 * Avoids mounting per-row AntD Tooltip/Popover/Dropdown portals while keeping pixel-matched UI & 1Hz telemetry isolation.
 */
export const VirtualProfileRow: React.FC<VirtualProfileRowProps> = React.memo(
  ({
    profile: p,
    virtualIndex,
    startY,
    height,
    checked,
    focused = false,
    isTrash,
    resolvedDark,
    needsHorizontalScroll,
    session,
    matchedRoute,
    detectedEngines,
    tagColors,
    colWidths,
    showKernel,
    showNote,
    showTags,
    showProject,
    showLastUsed,
    onToggleSelect,
    onToggleFavorite,
    onOpenOrFocus,
    onCloseProfile,
    onRestoreProfile,
    onPurgeProfile,
    onInspect,
    onOpenProxyModal,
    onOpenContextMenu,
  }) => {
    const running = Boolean(session);
    const cc = inferCountryCode(p, matchedRoute);
    const healthy: 'ok' | 'warn' | 'err' | 'none' = matchedRoute
      ? matchedRoute.lastError
        ? 'err'
        : matchedRoute.lastLatencyMs && matchedRoute.lastLatencyMs > 600
          ? 'warn'
          : 'ok'
      : running
        ? 'ok'
        : 'none';
    const dotMeta = getProfileColorDot(p.color);
    const { visible: visibleTags, extra: extraTags } = fitVirtualTags(p.config.tags, colWidths.tags);
    const fp = p.config.fingerprint;

    return (
      <div
        data-row-profile-id={p.id}
        data-virtual-row-index={virtualIndex}
        data-kbd-focused={focused ? 'true' : undefined}
        className={`luma-vtable-row${checked ? ' selected' : ''}${focused ? ' kbd-focused' : ''}`}
        style={{
          height,
          transform: `translate3d(0, ${startY}px, 0)`,
        }}
        onContextMenu={(e) => {
          e.preventDefault();
          onOpenContextMenu(p, e.clientX, e.clientY);
        }}
      >
        <div className="luma-vtable-cell" style={{ width: 38, justifyContent: 'center' }}>
          <input
            type="checkbox"
            className="luma-vcheck"
            checked={checked}
            aria-label={`选择 ${p.config.name}`}
            onChange={(e) => onToggleSelect(p.id, e.target.checked)}
          />
        </div>

        <div className="luma-vtable-cell" style={{ width: colWidths.code }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: 3, overflow: 'hidden' }}>
            {!isTrash && (
              <span className="luma-drag-handle" title="拖拽排序请切回分页或右键操作">
                <GripVertical size={12} />
              </span>
            )}
            <span
              className="tabular-nums"
              style={{
                fontSize: 12,
                fontWeight: 600,
                color: running ? 'var(--luma-accent)' : 'var(--luma-text-secondary)',
                minWidth: 38,
                flexShrink: 0,
              }}
            >
              {formatProfileCode(p.id)}
            </span>
            <EnvChainBadge
              profileId={p.id}
              os={fp.os}
              osVersion={fp.osVersion}
              countryCode={cc}
              hasProxy={Boolean(p.proxyDisplay)}
              proxyLabel={p.proxyDisplay}
              running={running}
              proxyHealthy={healthy}
              lightweight
              quickProxySlot={
                <button
                  type="button"
                  className="luma-chain-node clickable"
                  title={running ? '运行中快速热切代理' : '快速分配 / 切换代理 IP'}
                  onClick={(e) => {
                    e.stopPropagation();
                    onOpenProxyModal(p);
                  }}
                  aria-label="切换代理"
                >
                  <Plus size={12} strokeWidth={2.2} />
                </button>
              }
            />
          </div>
        </div>

        <div
          className="luma-vtable-cell"
          style={{
            width: colWidths.name,
            flex: !needsHorizontalScroll ? '1 1 auto' : '0 0 auto',
          }}
        >
          <div style={{ display: 'flex', alignItems: 'center', gap: 5, minWidth: 0, width: '100%' }}>
            <button
              type="button"
              data-testid={`fav-star-btn-${p.id}`}
              data-fav={p.favorite ? '1' : '0'}
              aria-label={p.favorite ? '取消收藏' : '收藏窗口'}
              onClick={(e) => {
                e.stopPropagation();
                onToggleFavorite(p);
              }}
              style={{
                border: 'none',
                background: 'transparent',
                padding: 2,
                cursor: 'pointer',
                display: 'inline-flex',
                color: p.favorite ? '#f59e0b' : 'var(--luma-text-muted)',
                flexShrink: 0,
              }}
            >
              <Star size={14} fill={p.favorite ? '#f59e0b' : 'none'} />
            </button>
            <button
              type="button"
              data-testid={`color-dot-btn-${p.id}`}
              data-color-id={p.color || 0}
              title={`色彩标记：${dotMeta.label}（右键可快速改色）`}
              className={`luma-color-dot-trigger${p.color > 0 ? ' has-color' : ''}`}
              onClick={(e) => {
                e.stopPropagation();
                onOpenContextMenu(p, e.clientX, e.clientY);
              }}
            >
              <span
                className="luma-color-dot"
                style={{
                  background: p.color > 0 ? dotMeta.hex : 'transparent',
                  border:
                    p.color > 0
                      ? `2px solid ${dotMeta.soft}`
                      : '1.5px dashed var(--luma-text-muted)',
                }}
              />
            </button>
            <span
              title={p.config.name}
              style={{
                fontWeight: 600,
                color: 'var(--luma-text-primary)',
                overflow: 'hidden',
                textOverflow: 'ellipsis',
                whiteSpace: 'nowrap',
                cursor: 'pointer',
                fontSize: 13,
              }}
              onClick={() => onInspect(p.id, 'overview')}
            >
              {p.config.name}
            </span>
          </div>
        </div>

        <div className="luma-vtable-cell" style={{ width: colWidths.action }}>
          <MemoActionCell
            profile={p}
            isTrash={isTrash}
            isRunning={running}
            lightweight
            onOpenOrFocus={onOpenOrFocus}
            onCloseProfile={onCloseProfile}
            onRestoreProfile={onRestoreProfile}
            onPurgeProfile={onPurgeProfile}
          />
        </div>

        {showKernel && (
          <div className="luma-vtable-cell" style={{ width: colWidths.kernel }}>
            <LiveKernelTrafficCell
              profileId={p.id}
              runtime={p.config.runtime}
              browserVersion={fp.browserVersion}
              timezone={fp.timezone}
              screenWidth={fp.screenWidth}
              screenHeight={fp.screenHeight}
              isRunning={running}
              initialTabsCount={session?.tabsCount ?? 0}
              initialBridge={session?.bridge ?? null}
              detectedEngines={detectedEngines}
              onInspect={onInspect}
              lightweight
            />
          </div>
        )}

        {showNote && (
          <div className="luma-vtable-cell" style={{ width: colWidths.note }}>
            <span
              title={p.config.note || '无备注'}
              style={{
                fontSize: 12.5,
                color: p.config.note ? 'var(--luma-text-secondary)' : 'var(--luma-text-muted)',
                overflow: 'hidden',
                textOverflow: 'ellipsis',
                whiteSpace: 'nowrap',
              }}
            >
              {(p.config.note ? p.config.note.split('\n')[0] : '') || '添加备注...'}
            </span>
          </div>
        )}

        {showTags && (
          <div className="luma-vtable-cell" style={{ width: colWidths.tags }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: 4, overflow: 'hidden' }}>
              {visibleTags.map((t) => {
                const pal = TAG_PALETTE[(tagColors?.[t] ?? 1) % 7] || TAG_PALETTE[1];
                return (
                  <span
                    key={t}
                    style={{
                      display: 'inline-block',
                      flexShrink: 0,
                      maxWidth: Math.max(48, colWidths.tags - 24),
                      overflow: 'hidden',
                      textOverflow: 'ellipsis',
                      whiteSpace: 'nowrap',
                      fontSize: 11,
                      padding: '1px 5px',
                      borderRadius: 999,
                      background: resolvedDark ? pal.darkBg : pal.bg,
                      color: resolvedDark ? pal.darkText : pal.text,
                      fontWeight: 500,
                    }}
                  >
                    {t}
                  </span>
                );
              })}
              {extraTags > 0 && (
                <span
                  title={p.config.tags.join(' / ')}
                  className="tabular-nums"
                  style={{
                    fontSize: 11,
                    padding: '1px 6px',
                    borderRadius: 999,
                    background: 'var(--luma-bg-subtle)',
                    color: 'var(--luma-text-secondary)',
                    border: '1px solid var(--luma-border)',
                  }}
                >
                  +{extraTags}
                </span>
              )}
              {p.config.tags.length === 0 && (
                <span style={{ color: 'var(--luma-text-muted)', fontSize: 12 }}>+ 标签</span>
              )}
            </div>
          </div>
        )}

        {showProject && (
          <div className="luma-vtable-cell" style={{ width: colWidths.project }}>
            <span className="luma-vtag-chip" title={p.config.group || '默认项目'}>
              {p.config.group || '默认项目'}
            </span>
          </div>
        )}

        {showLastUsed && (
          <div className="luma-vtable-cell" style={{ width: colWidths.lastUsed }}>
            <span
              title={formatTimestamp(p.lastUsed)}
              className="tabular-nums"
              style={{
                fontSize: 12,
                color: 'var(--luma-text-secondary)',
                whiteSpace: 'nowrap',
              }}
            >
              {formatShortTime(p.lastUsed)}
            </span>
          </div>
        )}

        <div className="luma-vtable-cell" style={{ width: colWidths.other, gap: 2 }}>
          <button
            type="button"
            className="luma-vicon-btn"
            title="查看实时详情 / 标签页 / Cookie"
            onClick={() => onInspect(p.id, 'overview')}
          >
            <Info size={14} />
          </button>
          <button
            type="button"
            className="luma-vicon-btn"
            title="快速切换代理"
            onClick={() => onOpenProxyModal(p)}
          >
            <Globe size={14} />
          </button>
          <button
            type="button"
            className="luma-vicon-btn"
            title="更多操作"
            onClick={(e) => {
              e.stopPropagation();
              onOpenContextMenu(p, e.clientX, e.clientY);
            }}
          >
            <MoreVertical size={14} />
          </button>
        </div>
      </div>
    );
  }
);
