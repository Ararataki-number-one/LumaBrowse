import React, { useEffect, useRef } from 'react';
import { useVirtualizer } from '@tanstack/react-virtual';
import { Button, Empty, type TableColumnsType } from 'antd';
import {
  Globe,
  GripVertical,
  Info,
  MoreVertical,
  Plus,
  Star,
} from 'lucide-react';
import type {
  DetectedEngine,
  ProfileView,
  RouteView,
  RunningSessionView,
} from '../api/types';
import {
  TAG_PALETTE,
  formatProfileCode,
  formatShortTime,
  formatTimestamp,
  getProfileColorDot,
  inferCountryCode,
} from '../theme/tokens';
import { EnvChainBadge } from './BrandLogo';
import { LiveKernelTrafficCell, MemoActionCell } from './WindowsCells';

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

interface VirtualProfileRowProps {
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

const VirtualProfileRow: React.FC<VirtualProfileRowProps> = React.memo(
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
              aria-label={`色彩标记：${dotMeta.label}`}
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
            aria-label={`查看 ${p.config.name} 详情`}
            title="查看实时详情 / 标签页 / Cookie"
            onClick={() => onInspect(p.id, 'overview')}
          >
            <Info size={14} />
          </button>
          <button
            type="button"
            className="luma-vicon-btn"
            aria-label={`切换 ${p.config.name} 代理`}
            title="快速切换代理"
            onClick={() => onOpenProxyModal(p)}
          >
            <Globe size={14} />
          </button>
          <button
            type="button"
            className="luma-vicon-btn"
            aria-label={`更多操作 ${p.config.name}`}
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

export interface VirtualTableHandle {
  scrollToIndex: (index: number) => void;
}

export interface VirtualWindowsTableProps {
  filteredProfiles: ProfileView[];
  columns: TableColumnsType<ProfileView>;
  rowHeight: number;
  totalTableScrollX: number;
  tableWrapWidth: number;
  needsHorizontalScroll: boolean;
  isTrash: boolean;
  resolvedDark: boolean;
  selectedProfileIdsCount: number;
  selectedIdSet: Set<number>;
  focusedProfileId: number | null;
  runningMap: Map<number, RunningSessionView>;
  lookupRoute: (p: ProfileView) => RouteView | null;
  detectedEngines: DetectedEngine[] | undefined;
  tagColors: Record<string, number> | undefined;
  colWidths: Record<string, number>;
  showKernel: boolean;
  showNote: boolean;
  showTags: boolean;
  showProject: boolean;
  showLastUsed: boolean;
  scrollHandleRef: React.MutableRefObject<VirtualTableHandle | null>;
  onSelectAll: (checked: boolean) => void;
  onToggleSelect: (id: number, checked: boolean) => void;
  onToggleFavorite: (p: ProfileView) => void;
  onOpenOrFocus: (p: ProfileView) => void;
  onCloseProfile: (p: ProfileView) => void;
  onRestoreProfile: (p: ProfileView) => void;
  onPurgeProfile?: (p: ProfileView) => void;
  onInspect: (profileId: number, tab: string) => void;
  onOpenProxyModal: (p: ProfileView) => void;
  onOpenContextMenu: (p: ProfileView, x: number, y: number) => void;
  onOpenCreateProfile: () => void;
  onExitVirtualMode: () => void;
}

const SLOT_POOL = 32;

/**
 * Isolated virtualized table shell owning `useVirtualizer`.
 * Scrolling updates ONLY this compact subtree (0 re-renders of WindowsPage tabs/toolbar/filters),
 * and recycles stateless row DOM slots via modulo pool keys for sustained 120+ FPS at 1,000+ rows.
 */
export const VirtualWindowsTable: React.FC<VirtualWindowsTableProps> = React.memo(
  ({
    filteredProfiles,
    columns,
    rowHeight,
    totalTableScrollX,
    tableWrapWidth,
    needsHorizontalScroll,
    isTrash,
    resolvedDark,
    selectedProfileIdsCount,
    selectedIdSet,
    focusedProfileId,
    runningMap,
    lookupRoute,
    detectedEngines,
    tagColors,
    colWidths,
    showKernel,
    showNote,
    showTags,
    showProject,
    showLastUsed,
    scrollHandleRef,
    onSelectAll,
    onToggleSelect,
    onToggleFavorite,
    onOpenOrFocus,
    onCloseProfile,
    onRestoreProfile,
    onPurgeProfile,
    onInspect,
    onOpenProxyModal,
    onOpenContextMenu,
    onOpenCreateProfile,
    onExitVirtualMode,
  }) => {
    const scrollRef = useRef<HTMLDivElement | null>(null);
    const rowVirtualizer = useVirtualizer({
      count: filteredProfiles.length,
      getScrollElement: () => scrollRef.current,
      estimateSize: () => rowHeight,
      overscan: 4,
    });

    useEffect(() => {
      scrollHandleRef.current = {
        scrollToIndex: (idx: number) => rowVirtualizer.scrollToIndex(idx, { align: 'auto' }),
      };
      return () => {
        scrollHandleRef.current = null;
      };
    }, [rowVirtualizer, scrollHandleRef]);

    const virtualItems = rowVirtualizer.getVirtualItems();
    const useSlotPool = virtualItems.length < SLOT_POOL;

    return (
      <div className="luma-vtable-shell" data-testid="virtual-table-shell">
        {filteredProfiles.length === 0 ? (
          <div style={{ padding: 48 }}>
            <Empty
              image={Empty.PRESENTED_IMAGE_SIMPLE}
              description={isTrash ? '回收站为空' : '暂无匹配的浏览器窗口'}
            >
              {!isTrash && (
                <Button type="primary" icon={<Plus size={14} />} onClick={onOpenCreateProfile}>
                  创建第一个窗口
                </Button>
              )}
            </Empty>
          </div>
        ) : (
          <div
            ref={scrollRef}
            className="luma-vtable-scroll"
            data-testid="virtual-table-body"
            data-virtual-total={filteredProfiles.length}
          >
            <div
              className="luma-vtable-header"
              style={{ width: Math.max(totalTableScrollX, tableWrapWidth) }}
            >
              <div className="luma-vtable-hcell" style={{ width: 38, justifyContent: 'center' }}>
                <input
                  type="checkbox"
                  className="luma-vcheck"
                  data-testid="virtual-select-all"
                  checked={
                    filteredProfiles.length > 0 &&
                    selectedProfileIdsCount === filteredProfiles.length
                  }
                  onChange={(e) => onSelectAll(e.target.checked)}
                />
              </div>
              {columns.map((col) => (
                <div
                  key={String(col.key)}
                  className="luma-vtable-hcell"
                  style={{
                    width: typeof col.width === 'number' ? col.width : 100,
                    flex:
                      !needsHorizontalScroll && col.key === 'name'
                        ? '1 1 auto'
                        : '0 0 auto',
                  }}
                >
                  {typeof col.title === 'function' ? col.title({}) : col.title}
                </div>
              ))}
            </div>
            <div
              style={{
                height: rowVirtualizer.getTotalSize(),
                width: Math.max(totalTableScrollX, tableWrapWidth),
                position: 'relative',
              }}
            >
              {virtualItems.map((vRow) => {
                const record = filteredProfiles[vRow.index];
                if (!record) return null;
                return (
                  <VirtualProfileRow
                    key={useSlotPool ? `slot-${vRow.index % SLOT_POOL}` : record.id}
                    profile={record}
                    virtualIndex={vRow.index}
                    startY={vRow.start}
                    height={vRow.size}
                    checked={selectedIdSet.has(record.id)}
                    focused={focusedProfileId === record.id}
                    isTrash={isTrash}
                    resolvedDark={resolvedDark}
                    needsHorizontalScroll={needsHorizontalScroll}
                    session={runningMap.get(record.id)}
                    matchedRoute={lookupRoute(record)}
                    detectedEngines={detectedEngines}
                    tagColors={tagColors}
                    colWidths={colWidths}
                    showKernel={showKernel}
                    showNote={showNote}
                    showTags={showTags}
                    showProject={showProject}
                    showLastUsed={showLastUsed}
                    onToggleSelect={onToggleSelect}
                    onToggleFavorite={onToggleFavorite}
                    onOpenOrFocus={onOpenOrFocus}
                    onCloseProfile={onCloseProfile}
                    onRestoreProfile={onRestoreProfile}
                    onPurgeProfile={onPurgeProfile}
                    onInspect={onInspect}
                    onOpenProxyModal={onOpenProxyModal}
                    onOpenContextMenu={onOpenContextMenu}
                  />
                );
              })}
            </div>
          </div>
        )}
        <div className="luma-vtable-footer">
          <span className="tabular-nums" data-testid="virtual-table-stats">
            虚拟滚动模式 · 共 {filteredProfiles.length} 个窗口 · 当前 DOM 仅挂载{' '}
            {virtualItems.length} 行
          </span>
          <Button size="small" onClick={onExitVirtualMode}>
            切回分页 (20 条/页)
          </Button>
        </div>
      </div>
    );
  }
);
