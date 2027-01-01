import React, { useRef } from 'react';
import { Globe, GripVertical, Info, MoreVertical, Plus, Smartphone, Star, Wifi } from 'lucide-react';
import type {
  DetectedEngine,
  ProfileView,
  RouteView,
  RunningSessionView,
} from '../api/types';
import { cn } from '../lib/cn';
import {
  COUNTRY_NAMES,
  formatProfileCode,
  formatShortTime,
  formatTimestamp,
  getProfileColorDot,
  inferCountryCode,
} from '../theme/tokens';
import { CountryFlagCircle, EnvChainBadge } from './BrandLogo';
import { Badge } from './ui';
import { LiveKernelTrafficCell, LivePageCountPill, MemoActionCell } from './WindowsCells';

function estimateTagWidth(tag: string): number {
  let w = 14;
  for (const ch of tag) w += ch.charCodeAt(0) > 255 ? 11.5 : 6.8;
  return Math.ceil(w);
}

function fitVirtualTags(tags: string[], colWidth: number) {
  if (tags.length < 2) return tags;
  const avail = Math.max(48, colWidth - 20);
  let used = Math.min(estimateTagWidth(tags[0]), avail);
  for (let i = 1; i < tags.length; i++) {
    used += 4 + Math.min(estimateTagWidth(tags[i]), avail);
    if (used + (i + 1 < tags.length ? 30 : 0) > avail) return tags.slice(0, i);
  }
  return tags;
}

function countLines(note: string, newline: number) {
  let lines = 1;
  for (let i = newline; i >= 0; i = note.indexOf('\n', i + 1)) lines++;
  return lines;
}

export interface VirtualRowOptions {
  isTrash: boolean;
  compactView: boolean;
  getTagStyle: (name: string) => { bg: string; color: string };
  needsHorizontalScroll: boolean;
  detectedEngines: DetectedEngine[] | undefined;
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

interface VirtualProfileRowProps {
  profile: ProfileView;
  virtualIndex: number;
  startY: number;
  height: number;
  checked: boolean;
  focused?: boolean;
  options: VirtualRowOptions;
  session: RunningSessionView | undefined;
  matchedRoute: RouteView | null;
}

// Keep the stateless row at each virtual index mounted across filters and sorts.
// Reuse immutable glyphs so updating a slot skips their SVG subtrees.
const gripIcon = <GripVertical size={12} />;
const proxyIcon = <Plus size={12} strokeWidth={2.2} />;
const infoIcon = <Info size={13.5} />;
const globeIcon = <Globe size={13.5} />;
const moreIcon = <MoreVertical size={13.5} />;
const favoriteIcon = <Star size={13.5} fill="currentColor" />;
const starIcon = <Star size={13.5} fill="none" />;

export const VirtualProfileRow: React.FC<VirtualProfileRowProps> = React.memo(
  ({
    profile: p,
    virtualIndex,
    startY,
    height,
    checked,
    focused = false,
    session,
    matchedRoute,
    options: {
      isTrash, compactView, getTagStyle, needsHorizontalScroll,
      detectedEngines, colWidths, showKernel, showNote,
      showTags, showProject, showLastUsed, onToggleSelect,
      onToggleFavorite, onOpenOrFocus, onCloseProfile, onRestoreProfile,
      onPurgeProfile, onInspect, onOpenProxyModal, onOpenContextMenu,
    },
  }) => {
    // A keyboard action must never follow a recycled DOM button to a different
    // profile when the viewport moves or the filter changes.
    const row = useRef<HTMLDivElement>(null);
    React.useLayoutEffect(() => {
      const node = row.current;
      return () => {
        const active = document.activeElement;
        if (active instanceof HTMLElement && node?.contains(active)) active.blur();
      };
    }, [p.id]);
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
    const tags = p.config.tags;
    const visibleTags = showTags && !compactView ? fitVirtualTags(tags, colWidths.tags) : tags;
    const extraTags = tags.length - visibleTags.length;
    const note = p.config.note;
    const newline = showNote && !compactView ? note.indexOf('\n') : -1;
    const fp = p.config.fingerprint;

    return (
      <div
        ref={row}
        data-row-profile-id={p.id}
        data-virtual-row-index={virtualIndex}
        data-kbd-focused={focused ? 'true' : undefined}
        style={{
          height,
          transform: `translate3d(0, ${startY}px, 0)`,
          contain: 'layout style paint',
        }}
        onContextMenu={(e) => {
          e.preventDefault();
          onOpenContextMenu(p, e.clientX, e.clientY);
        }}
        className={cn(
          'luma-vtable-row absolute top-0 left-0 right-0 flex items-center border-b border-hairline bg-canvas will-change-transform',
          'hover:bg-subtle/75 transition-colors duration-75',
          checked && 'bg-accent-soft/35',
          focused && 'ring-1 ring-inset ring-accent bg-accent-soft/35'
        )}
      >
        <div className="flex shrink-0 items-center justify-center px-1" style={{ width: 38 }}>
          <input
            type="checkbox"
            className="h-3.5 w-3.5 rounded accent-[var(--luma-accent)] cursor-pointer"
            checked={checked}
            aria-label={`选择 ${p.config.name}`}
            onChange={(e) => onToggleSelect(p.id, e.target.checked)}
          />
        </div>

        <div className="flex shrink-0 items-center px-2 overflow-hidden" style={{ width: colWidths.code }}>
          <div className="flex items-center gap-1 overflow-hidden">
            {!isTrash && (
              <span className="text-ink-muted/60 shrink-0" title="拖拽排序请切回分页或右键操作">
                {gripIcon}
              </span>
            )}
            <span
              className={cn(
                'tabular-nums text-[11.5px] font-semibold min-w-[38px] shrink-0',
                running ? 'text-accent' : 'text-ink-secondary'
              )}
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
                  {proxyIcon}
                </button>
              }
            />
          </div>
        </div>

        <div
          className="flex items-center px-2 overflow-hidden min-w-0"
          style={{
            width: colWidths.name,
            flex: !needsHorizontalScroll ? '1 1 auto' : '0 0 auto',
          }}
        >
          <div className="flex items-center gap-1.5 min-w-0 w-full">
            <button
              type="button"
              data-testid={`fav-star-btn-${p.id}`}
              data-fav={p.favorite ? '1' : '0'}
              aria-label={p.favorite ? '取消收藏' : '收藏窗口'}
              onClick={(e) => {
                e.stopPropagation();
                onToggleFavorite(p);
              }}
              className={cn(
                'inline-flex shrink-0 p-0.5 cursor-pointer transition-colors',
                p.favorite ? 'text-warning' : 'text-ink-muted hover:text-warning'
              )}
            >
              {p.favorite ? favoriteIcon : starIcon}
            </button>
            <button
              type="button"
              data-testid={`color-dot-btn-${p.id}`}
              data-color-id={p.color || 0}
              aria-label={`色彩标记：${dotMeta.label}`}
              title={`色彩标记：${dotMeta.label}（右键可快速改色）`}
              className={cn('luma-color-dot-trigger', p.color > 0 && 'has-color')}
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
              data-preload="drawer"
              onClick={() => onInspect(p.id, 'overview')}
              className="truncate text-[13px] font-medium text-ink hover:text-accent cursor-pointer transition-colors"
            >
              {p.config.name}
            </span>
            {p.syncToPhone && (
              <span
                data-testid={`phone-sync-badge-${p.id}`}
                title={
                  p.phoneHandoffPending
                    ? '该环境刚在手机端使用，建议先拉取最新 Cookie 与标签'
                    : '已开启同步到手机「电脑互通」'
                }
                className={cn(
                  'inline-flex shrink-0 items-center',
                  p.phoneHandoffPending ? 'text-warning' : 'text-ink-muted'
                )}
              >
                <Smartphone size={12.5} />
              </span>
            )}
            {running && (compactView || !showKernel) && (
              <LivePageCountPill
                profileId={p.id}
                initialTabsCount={session?.tabsCount ?? 1}
                onClick={(e) => {
                  e.stopPropagation();
                  onInspect(p.id, 'tabs');
                }}
              />
            )}
          </div>
        </div>

        <div className="flex shrink-0 items-center px-2" style={{ width: colWidths.action }}>
          <MemoActionCell
            profile={p}
            isTrash={isTrash}
            isRunning={running}
            launchMode={session?.launchMode}
            lightweight
            onOpenOrFocus={onOpenOrFocus}
            onCloseProfile={onCloseProfile}
            onRestoreProfile={onRestoreProfile}
            onPurgeProfile={onPurgeProfile}
          />
        </div>

        {compactView ? (
          <div className="flex shrink-0 items-center gap-2 px-2 overflow-hidden" style={{ width: 276 }}>
            {p.proxyDisplay ? (
              <>
                {cc ? (
                  <CountryFlagCircle code={cc} size={14} />
                ) : (
                  <Globe className="h-3.5 w-3.5 text-ink-muted shrink-0" />
                )}
                <span className="truncate text-[12px] text-ink-secondary">
                  {matchedRoute?.name || p.proxyDisplay}
                  {cc ? ` · ${COUNTRY_NAMES[cc] || cc}` : ''}
                </span>
                {matchedRoute?.lastError ? (
                  <Badge variant="danger" className="py-0 text-[10px] shrink-0">
                    异常
                  </Badge>
                ) : matchedRoute?.lastLatencyMs ? (
                  <span className="tabular-nums text-[11px] text-success shrink-0">
                    {matchedRoute.lastLatencyMs}ms
                  </span>
                ) : null}
              </>
            ) : (
              <span
                title="未绑定独立代理：自动跟随 Windows 系统代理（若已开启），否则直连本机网络"
                className="inline-flex items-center gap-1.5 text-[12px] text-ink-muted"
              >
                <Wifi className="h-3.5 w-3.5 shrink-0" />
                <span>本机网络</span>
              </span>
            )}
          </div>
        ) : (
          <>
            {showKernel && (
              <div className="flex shrink-0 items-center px-2 overflow-hidden" style={{ width: colWidths.kernel }}>
                <LiveKernelTrafficCell
                  profileId={p.id}
                  runtime={p.config.runtime}
                  browserVersion={fp.browserVersion}
                  userAgentMode={fp.userAgentMode}
                  timezone={fp.timezone}
                  screenWidth={fp.screenWidth}
                  screenHeight={fp.screenHeight}
                  isRunning={running}
                  launchMode={session?.launchMode}
                  initialTabsCount={session?.tabsCount ?? 1}
                  initialBridge={session?.bridge ?? null}
                  detectedEngines={detectedEngines}
                  onInspect={onInspect}
                  lightweight
                />
              </div>
            )}

            {showNote && (
              <div className="flex shrink-0 items-center gap-1 px-2 overflow-hidden" style={{ width: colWidths.note }}>
                <span
                  title={p.config.note || '无备注'}
                  className={cn(
                    'truncate flex-1 min-w-0 text-[12px]',
                    p.config.note ? 'text-ink-secondary' : 'text-ink-muted'
                  )}
                >
                  {(newline < 0 ? note : note.slice(0, newline)) || '添加备注...'}
                </span>
                {newline >= 0 && (
                  <span className="tabular-nums shrink-0 rounded bg-subtle border border-hairline px-1 text-[10px] text-ink-muted">
                    {countLines(note, newline)}行
                  </span>
                )}
              </div>
            )}

            {showTags && (
              <div className="flex shrink-0 items-center px-2 overflow-hidden" style={{ width: colWidths.tags }}>
                <div className="flex items-center gap-1 overflow-hidden">
                  {visibleTags.map((t) => {
                    const { bg, color } = getTagStyle(t);
                    return (
                      <span
                        key={t}
                        style={{
                          maxWidth: Math.max(48, colWidths.tags - 24),
                          background: bg,
                          color,
                        }}
                        className="inline-block shrink-0 truncate rounded-full px-1.5 py-[1px] text-[10.5px] font-medium"
                      >
                        {t}
                      </span>
                    );
                  })}
                  {extraTags > 0 && (
                    <span
                      title={p.config.tags.join(' / ')}
                      className="tabular-nums rounded-full bg-subtle border border-hairline px-1.5 py-[1px] text-[10.5px] text-ink-secondary"
                    >
                      +{extraTags}
                    </span>
                  )}
                  {p.config.tags.length === 0 && (
                    <span className="text-[11.5px] text-ink-muted">+ 标签</span>
                  )}
                </div>
              </div>
            )}

            {showProject && (
              <div className="flex shrink-0 items-center px-2 overflow-hidden" style={{ width: colWidths.project }}>
                <span
                  title={p.config.group || '默认项目'}
                  className="truncate rounded-[6px] bg-subtle border border-hairline px-1.5 py-0.5 text-[11px] text-ink-secondary"
                >
                  {p.config.group || '默认项目'}
                </span>
              </div>
            )}

            {showLastUsed && (
              <div className="flex shrink-0 items-center px-2 overflow-hidden" style={{ width: colWidths.lastUsed }}>
                <span
                  title={formatTimestamp(p.lastUsed)}
                  className="tabular-nums whitespace-nowrap text-[11.5px] text-ink-secondary"
                >
                  {formatShortTime(p.lastUsed)}
                </span>
              </div>
            )}
          </>
        )}

        <div className="flex shrink-0 items-center gap-0.5 px-2" style={{ width: colWidths.other }}>
          <button
            type="button"
            aria-label={`查看 ${p.config.name} 详情`}
            title="查看实时详情 / 标签页 / Cookie"
            onClick={() => onInspect(p.id, 'overview')}
            className="inline-flex h-6 w-6 items-center justify-center rounded-[6px] text-ink-muted hover:bg-hover hover:text-ink transition-colors cursor-pointer"
          >
            {infoIcon}
          </button>
          <button
            type="button"
            aria-label={`切换 ${p.config.name} 代理`}
            title="快速切换代理"
            onClick={() => onOpenProxyModal(p)}
            className="inline-flex h-6 w-6 items-center justify-center rounded-[6px] text-ink-muted hover:bg-hover hover:text-ink transition-colors cursor-pointer"
          >
            {globeIcon}
          </button>
          <button
            type="button"
            aria-label={`更多操作 ${p.config.name}`}
            title="更多操作"
            onClick={(e) => {
              e.stopPropagation();
              onOpenContextMenu(p, e.clientX, e.clientY);
            }}
            className="inline-flex h-6 w-6 items-center justify-center rounded-[6px] text-ink-muted hover:bg-hover hover:text-ink transition-colors cursor-pointer"
          >
            {moreIcon}
          </button>
        </div>
      </div>
    );
  }
);
