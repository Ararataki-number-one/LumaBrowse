import React, { useEffect, useRef } from 'react';
import { useVirtualizer } from '@tanstack/react-virtual';
import { Layers, Plus } from 'lucide-react';
import type { ProfileView, RouteView, RunningSessionView } from '../api/types';
import { LumaEmptyState } from './LumaEmptyState';
import { Button } from './ui';
import { VirtualProfileRow, type VirtualRowOptions } from './VirtualProfileRow';

export interface VirtualColumnDef {
  key: string;
  title: React.ReactNode;
  width: number;
}

export interface VirtualTableHandle {
  scrollToIndex: (index: number) => void;
}

interface VirtualWindowsTableProps extends VirtualRowOptions {
  filteredProfiles: ProfileView[];
  columns: VirtualColumnDef[];
  rowHeight: number;
  totalTableScrollX: number;
  tableWrapWidth: number;
  allSelected: boolean;
  selectedIdSet: Set<number>;
  focusedProfileId: number | null;
  runningMap: Map<number, RunningSessionView>;
  lookupRoute: (p: ProfileView) => RouteView | null;
  scrollHandleRef: React.MutableRefObject<VirtualTableHandle | null>;
  onSelectAll: (checked: boolean) => void;
  onOpenCreateProfile: () => void;
  onExitVirtualMode: () => void;
}

export const VirtualWindowsTable: React.FC<VirtualWindowsTableProps> = React.memo(
  ({
    filteredProfiles,
    columns,
    rowHeight,
    totalTableScrollX,
    tableWrapWidth,
    needsHorizontalScroll,
    isTrash,
    compactView,
    getTagStyle,
    allSelected,
    selectedIdSet,
    focusedProfileId,
    runningMap,
    lookupRoute,
    detectedEngines,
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
      // The sticky header consumes 36 px at the top of the scrolling viewport.
      scrollPaddingEnd: 36,
      overscan: 4,
    });

    // Changing the estimate alone does not invalidate cached offsets on density changes.
    const density = useRef(rowHeight);
    React.useLayoutEffect(() => {
      if (density.current !== rowHeight) {
        density.current = rowHeight;
        rowVirtualizer.measure();
      }
    }, [rowVirtualizer, rowHeight]);

    useEffect(() => {
      scrollHandleRef.current = {
        scrollToIndex: (idx: number) => rowVirtualizer.scrollToIndex(idx, { align: 'auto' }),
      };
      return () => {
        scrollHandleRef.current = null;
      };
    }, [rowVirtualizer, scrollHandleRef]);

    // Keep a fixed slot count for both whole-row and fractional scroll offsets.
    // The virtualizer can include one more partially visible row. In that case
    // give it one of the four trailing overscan slots, keeping three spare.
    const items = rowVirtualizer.getVirtualItems();
    const viewport = rowVirtualizer.scrollRect?.height;
    const slots = viewport ? Math.ceil(viewport / rowHeight) + 8 : items.length;
    // Share layout and handlers across all slots and scroll updates.
    const options = React.useMemo<VirtualRowOptions>(() => ({
      isTrash, compactView, getTagStyle, needsHorizontalScroll,
      detectedEngines, colWidths, showKernel, showNote,
      showTags, showProject, showLastUsed, onToggleSelect,
      onToggleFavorite, onOpenOrFocus, onCloseProfile, onRestoreProfile,
      onPurgeProfile, onInspect, onOpenProxyModal, onOpenContextMenu,
    }), [
      isTrash, compactView, getTagStyle, needsHorizontalScroll,
      detectedEngines, colWidths, showKernel, showNote,
      showTags, showProject, showLastUsed, onToggleSelect,
      onToggleFavorite, onOpenOrFocus, onCloseProfile, onRestoreProfile,
      onPurgeProfile, onInspect, onOpenProxyModal, onOpenContextMenu,
    ]);
    const rows = React.useMemo(() => {
      const result = [];
      for (let i = 0; i < items.length && i < slots; i++) {
        const vRow = items[i];
        const record = filteredProfiles[vRow.index];
        if (!record) continue;
        result.push(
          <VirtualProfileRow
            key={vRow.index % slots}
            options={options}
            profile={record}
            virtualIndex={vRow.index}
            startY={vRow.start}
            height={vRow.size}
            checked={selectedIdSet.has(record.id)}
            focused={focusedProfileId === record.id}
            session={runningMap.get(record.id)}
            matchedRoute={lookupRoute(record)}
          />
        );
      }
      return result;
    }, [items, slots, filteredProfiles, options, selectedIdSet, focusedProfileId, runningMap, lookupRoute]);

    const headerCells = React.useMemo(() => columns.map((col) => (
      <div
        key={col.key}
        style={{
          width: col.width,
          flex: !needsHorizontalScroll && col.key === 'name' ? '1 1 auto' : '0 0 auto',
        }}
        className="flex items-center px-2 overflow-hidden whitespace-nowrap"
      >
        {col.title}
      </div>
    )), [columns, needsHorizontalScroll]);

    return (
      <div
        data-testid="virtual-table-shell"
        className="flex flex-1 min-h-0 flex-col overflow-hidden rounded-[10px] border border-hairline bg-canvas"
      >
        {filteredProfiles.length === 0 ? (
          <div className="flex flex-1 items-center justify-center p-8">
            <LumaEmptyState
              compact
              icon={<Layers className="h-5 w-5" />}
              title={isTrash ? '回收站为空' : '暂无匹配的浏览器窗口'}
              description={
                isTrash
                  ? '移入回收站的窗口会暂存于此。'
                  : '创建隔离浏览器环境或放宽筛选条件查看列表。'
              }
              ctaLabel={!isTrash ? '创建第一个窗口' : undefined}
              ctaIcon={!isTrash ? <Plus className="h-3.5 w-3.5" /> : undefined}
              onCta={!isTrash ? onOpenCreateProfile : undefined}
            />
          </div>
        ) : (
          <div
            ref={scrollRef}
            data-testid="virtual-table-body"
            data-virtual-total={filteredProfiles.length}
            className="flex-1 min-h-0 overflow-auto relative"
          >
            <div
              style={{ width: Math.max(totalTableScrollX, tableWrapWidth) }}
              className="sticky top-0 z-[5] flex h-9 items-center border-b border-hairline bg-subtle text-[11.5px] font-semibold text-ink-secondary"
            >
              <div className="flex shrink-0 items-center justify-center px-1" style={{ width: 38 }}>
                <input
                  type="checkbox"
                  className="h-3.5 w-3.5 rounded accent-[var(--luma-accent)] cursor-pointer"
                  data-testid="virtual-select-all"
                  aria-label="全选窗口"
                  checked={allSelected}
                  onChange={(e) => onSelectAll(e.target.checked)}
                />
              </div>
              {headerCells}
            </div>
            <div
              style={{
                height: rowVirtualizer.getTotalSize(),
                width: Math.max(totalTableScrollX, tableWrapWidth),
                position: 'relative',
              }}
            >
              {rows}
            </div>
          </div>
        )}
        <div className="flex shrink-0 items-center justify-between gap-2 border-t border-hairline bg-subtle/50 px-3 py-1.5 text-[11.5px] text-ink-secondary">
          <span
            className="tabular-nums"
            data-testid="virtual-table-stats"
            data-mounted-rows={rows.length}
          >
            连续滚动 · 共 {filteredProfiles.length} 个窗口
          </span>
          <Button size="xs" variant="outline" onClick={onExitVirtualMode}>
            切回分页 (20 条/页)
          </Button>
        </div>
      </div>
    );
  }
);
