import React, { useRef, useState } from 'react';
import {
  ArrowDownUp,
  Check,
  ChevronLeft,
  ChevronRight,
  Copy,
  CopyPlus,
  Download,
  Edit3,
  Globe,
  GripVertical,
  Info,
  Layers,
  MoreVertical,
  Plus,
  RotateCcw,
  Search,
  Send,
  Smartphone,
  Star,
  Trash2,
  Wifi,
} from 'lucide-react';
import { api } from '../api/client';

import { DropdownMenu, Select } from '../components/WindowControls';
import { cn } from '../lib/cn';

import {
  COUNTRY_NAMES,
  PROFILE_COLOR_DOTS,
  formatProfileCode,
  formatShortTime,
  formatTimestamp,
  getProfileColorDot,
  inferCountryCode,
} from '../theme/tokens';
import { CountryFlagCircle, EnvChainBadge } from '../components/BrandLogo';
import { LumaEmptyState } from '../components/LumaEmptyState';
import {
  Badge,
  Button,
  Checkbox,
  Input,
  Popover,
  Switch,
  Textarea,
  Tooltip,
  toast,
  type DropdownMenuItem,
} from '../components/ui';
import { LiveKernelTrafficCell, LivePageCountPill, MemoActionCell } from '../components/WindowsCells';

import type { WindowsPageModel } from './windows/useWindowsPageModel';
function estimateTagPillWidth(tag: string): number {
  let w = 14;
  for (const ch of tag) w += ch.charCodeAt(0) > 255 ? 11.5 : 6.8;
  return Math.ceil(w);
}

function fitVisibleTags(tags: string[], colWidth: number): { visible: string[]; extra: number } {
  if (tags.length === 0) return { visible: [], extra: 0 };
  const avail = Math.max(48, colWidth - 14);
  const visible: string[] = [];
  let used = 0;
  for (let i = 0; i < tags.length; i++) {
    const pillW = Math.min(estimateTagPillWidth(tags[i]), avail);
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

interface ResizableThProps {
  colKey: string;
  width: number;
  flexGrow?: boolean;
  onColResize: (key: string, width: number, commit: boolean) => void;
  onColReset: (key: string) => void;
  onGuideChange: (clientX: number | null) => void;
  children: React.ReactNode;
}

const ResizableTh: React.FC<ResizableThProps> = ({
  colKey,
  width,
  flexGrow,
  onColResize,
  onColReset,
  onGuideChange,
  children,
}) => {
  const startX = useRef(0);
  const startW = useRef(0);
  const [dragging, setDragging] = useState(false);

  const onMouseDown = (e: React.MouseEvent) => {
    e.preventDefault();
    e.stopPropagation();
    startX.current = e.clientX;
    startW.current = width;
    let latestW = width;
    setDragging(true);
    onGuideChange(e.clientX);
    document.body.style.cursor = 'col-resize';

    const onMove = (ev: MouseEvent) => {
      latestW = Math.round(Math.max(80, Math.min(480, startW.current + (ev.clientX - startX.current))));
      onColResize(colKey, latestW, false);
      onGuideChange(ev.clientX);
    };
    const onUp = () => {
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
      document.body.style.cursor = '';
      setDragging(false);
      onGuideChange(null);
      if (latestW !== startW.current) {
        onColResize(colKey, latestW, true);
      }
    };
    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
  };

  return (
    <th
      data-col-key={colKey}
      style={flexGrow ? undefined : { width }}
      className="relative select-none px-2 py-2 text-left text-[11.5px] font-semibold text-ink-secondary whitespace-nowrap"
    >
      {children}
      <span
        data-testid={`col-resize-${colKey}`}
        title="拖拽调整列宽，双击恢复默认宽度"
        onMouseDown={onMouseDown}
        onDoubleClick={(e) => {
          e.preventDefault();
          e.stopPropagation();
          onColReset(colKey);
        }}
        role="separator"
        aria-orientation="vertical"
        className={cn(
          'absolute top-1.5 bottom-1.5 right-0 w-1.5 cursor-col-resize rounded-full transition-colors',
          dragging ? 'bg-accent' : 'hover:bg-accent/50'
        )}
      />
    </th>
  );
};

type Props = Pick<
  WindowsPageModel,
  | 'bootstrap'
  | 'setInspectorProfileId'
  | 'openCreateProfile'
  | 'openEditProfile'
  | 'savePreferences'
  | 'refreshState'
  | 'optimisticRestoreProfiles'
  | 'statusTab'
  | 'setCurrentPage'
  | 'sortField'
  | 'colorPopoverId'
  | 'setColorPopoverId'
  | 'draggingProfileId'
  | 'setDraggingProfileId'
  | 'dragOverProfileId'
  | 'setDragOverProfileId'
  | 'focusedProfileId'
  | 'editingNameId'
  | 'setEditingNameId'
  | 'editingNameVal'
  | 'setEditingNameVal'
  | 'editingNoteId'
  | 'setEditingNoteId'
  | 'editingNoteVal'
  | 'setEditingNoteVal'
  | 'tagPopoverId'
  | 'setTagPopoverId'
  | 'newTagInput'
  | 'setNewTagInput'
  | 'quickProxyId'
  | 'setQuickProxyId'
  | 'quickProxyRouteId'
  | 'setQuickProxyRouteId'
  | 'quickProxyCustom'
  | 'setQuickProxyCustom'
  | 'quickProxySyncGeo'
  | 'setQuickProxySyncGeo'
  | 'quickProxyBusy'
  | 'setProxyModalIds'
  | 'setSelectedRouteIds'
  | 'setBatchCloneSource'
  | 'routes'
  | 'prefs'
  | 'lookupRoute'
  | 'runningMap'
  | 'colWidths'
  | 'handleGuideChange'
  | 'handleColResize'
  | 'handleColReset'
  | 'allTagOptions'
  | 'filteredProfiles'
  | 'pageSize'
  | 'maxPage'
  | 'safePage'
  | 'pagedProfiles'
  | 'selectedIdSet'
  | 'hasActiveFilters'
  | 'resetAllFilters'
  | 'handleOpenOrFocus'
  | 'handleCloseProfile'
  | 'handleRestoreSingleProfile'
  | 'handleInspectTab'
  | 'handleSaveInlineName'
  | 'handleSaveInlineNote'
  | 'handleToggleProfileTag'
  | 'handleCreateInlineTag'
  | 'handleToggleFavorite'
  | 'handleToggleRowSelect'
  | 'handleOpenContextMenuAt'
  | 'handleSetProfileColor'
  | 'handleReorderDrop'
  | 'handleQuickProxyApply'
  | 'handleTogglePhoneSync'
  | 'handleHandoffToPhone'
  | 'handleExportProfileBackup'
  | 'requestDeleteProfiles'
  | 'handlePurgeSingleProfile'
  | 'compactView'
  | 'showKernel'
  | 'showNote'
  | 'showTags'
  | 'showProject'
  | 'showLastUsed'
  | 'rawColsTotalWidth'
  | 'needsHorizontalScroll'
  | 'renderSortTitle'
  | 'allPagedSelected'
  | 'somePagedSelected'
  | 'toggleAllPaged'
  | 'getTagStyle'
>;
export default function PagedWindowsTable(props: Props) {
  const {
    bootstrap,
    setInspectorProfileId,
    openCreateProfile,
    openEditProfile,
    savePreferences,
    refreshState,
    optimisticRestoreProfiles,
    statusTab,
    setCurrentPage,
    sortField,
    colorPopoverId,
    setColorPopoverId,
    draggingProfileId,
    setDraggingProfileId,
    dragOverProfileId,
    setDragOverProfileId,
    focusedProfileId,
    editingNameId,
    setEditingNameId,
    editingNameVal,
    setEditingNameVal,
    editingNoteId,
    setEditingNoteId,
    editingNoteVal,
    setEditingNoteVal,
    tagPopoverId,
    setTagPopoverId,
    newTagInput,
    setNewTagInput,
    quickProxyId,
    setQuickProxyId,
    quickProxyRouteId,
    setQuickProxyRouteId,
    quickProxyCustom,
    setQuickProxyCustom,
    quickProxySyncGeo,
    setQuickProxySyncGeo,
    quickProxyBusy,
    setProxyModalIds,
    setSelectedRouteIds,
    setBatchCloneSource,
    routes,
    prefs,
    lookupRoute,
    runningMap,
    colWidths,
    handleGuideChange,
    handleColResize,
    handleColReset,
    allTagOptions,
    filteredProfiles,
    pageSize,
    maxPage,
    safePage,
    pagedProfiles,
    selectedIdSet,
    hasActiveFilters,
    resetAllFilters,
    handleOpenOrFocus,
    handleCloseProfile,
    handleRestoreSingleProfile,
    handleInspectTab,
    handleSaveInlineName,
    handleSaveInlineNote,
    handleToggleProfileTag,
    handleCreateInlineTag,
    handleToggleFavorite,
    handleToggleRowSelect,
    handleOpenContextMenuAt,
    handleSetProfileColor,
    handleReorderDrop,
    handleQuickProxyApply,
    handleTogglePhoneSync,
    handleHandoffToPhone,
    handleExportProfileBackup,
    requestDeleteProfiles,
    handlePurgeSingleProfile,
    compactView,
    showKernel,
    showNote,
    showTags,
    showProject,
    showLastUsed,
    rawColsTotalWidth,
    needsHorizontalScroll,
    renderSortTitle,
    allPagedSelected,
    somePagedSelected,
    toggleAllPaged,
    getTagStyle,
  } = props;
  const stableHandleSaveInlineName = useLatestCallback(handleSaveInlineName);
  const stableHandleSaveInlineNote = useLatestCallback(handleSaveInlineNote);
  const stableHandleToggleProfileTag = useLatestCallback(handleToggleProfileTag);
  const stableHandleCreateInlineTag = useLatestCallback(handleCreateInlineTag);
  const stableHandleReorderDrop = useLatestCallback(handleReorderDrop);
  const stableHandleQuickProxyApply = useLatestCallback(handleQuickProxyApply);
  return (
    <div className="flex flex-1 min-h-0 flex-col overflow-hidden rounded-[10px] border border-hairline bg-canvas">
      <div className="flex-1 min-h-0 overflow-auto">
        <table
          data-testid="windows-table"
          style={{
            width: needsHorizontalScroll ? rawColsTotalWidth : '100%',
            tableLayout: 'fixed',
          }}
          className="border-collapse text-left"
        >
          <thead className="sticky top-0 z-[5] bg-subtle border-b border-hairline">
            <tr>
              <th className="w-[38px] px-1 py-2 text-center">
                <Checkbox
                  data-testid="table-select-all"
                  aria-label="全选当前页窗口"
                  checked={allPagedSelected}
                  indeterminate={somePagedSelected}
                  onCheckedChange={toggleAllPaged}
                />
              </th>
              <ResizableTh
                colKey="code"
                width={colWidths.code}
                onColResize={handleColResize}
                onColReset={handleColReset}
                onGuideChange={handleGuideChange}
              >
                {renderSortTitle('id', '编号 / 环境链')}
              </ResizableTh>
              <ResizableTh
                colKey="name"
                width={colWidths.name}
                flexGrow={!needsHorizontalScroll}
                onColResize={handleColResize}
                onColReset={handleColReset}
                onGuideChange={handleGuideChange}
              >
                {renderSortTitle('name', '窗口名称')}
              </ResizableTh>
              <ResizableTh
                colKey="action"
                width={colWidths.action}
                onColResize={handleColResize}
                onColReset={handleColReset}
                onGuideChange={handleGuideChange}
              >
                操作
              </ResizableTh>
              {compactView && (
                <th
                  style={{ width: 276 }}
                  className="px-2 py-2 text-left text-[11.5px] font-semibold text-ink-secondary whitespace-nowrap"
                >
                  代理与地区
                </th>
              )}
              {showKernel && (
                <ResizableTh
                  colKey="kernel"
                  width={colWidths.kernel}
                  onColResize={handleColResize}
                  onColReset={handleColReset}
                  onGuideChange={handleGuideChange}
                >
                  内核与指纹
                </ResizableTh>
              )}
              {showNote && (
                <ResizableTh
                  colKey="note"
                  width={colWidths.note}
                  onColResize={handleColResize}
                  onColReset={handleColReset}
                  onGuideChange={handleGuideChange}
                >
                  备注
                </ResizableTh>
              )}
              {showTags && (
                <ResizableTh
                  colKey="tags"
                  width={colWidths.tags}
                  onColResize={handleColResize}
                  onColReset={handleColReset}
                  onGuideChange={handleGuideChange}
                >
                  标签
                </ResizableTh>
              )}
              {showProject && (
                <ResizableTh
                  colKey="project"
                  width={colWidths.project}
                  onColResize={handleColResize}
                  onColReset={handleColReset}
                  onGuideChange={handleGuideChange}
                >
                  项目
                </ResizableTh>
              )}
              {showLastUsed && (
                <ResizableTh
                  colKey="lastUsed"
                  width={colWidths.lastUsed}
                  onColResize={handleColResize}
                  onColReset={handleColReset}
                  onGuideChange={handleGuideChange}
                >
                  {renderSortTitle('lastUsed', '最后打开')}
                </ResizableTh>
              )}
              <th
                style={{ width: colWidths.other }}
                className="px-2 py-2 text-left text-[11.5px] font-semibold text-ink-secondary whitespace-nowrap"
              >
                其他
              </th>
            </tr>
          </thead>
          <tbody className="divide-y divide-hairline">
            {pagedProfiles.length === 0 ? (
              <tr>
                <td colSpan={10} className="p-0">
                  {statusTab === 'trash' ? (
                    <LumaEmptyState
                      testId="windows-empty-trash"
                      compact
                      icon={<Trash2 className="h-5 w-5" />}
                      title="回收站暂无窗口"
                      description="移入回收站的窗口可随时一键恢复，或在此彻底清理以回收磁盘缓存空间。"
                    />
                  ) : hasActiveFilters ? (
                    <LumaEmptyState
                      testId="windows-empty-filtered"
                      compact
                      icon={<Search className="h-5 w-5" />}
                      title="没有符合当前筛选条件的窗口"
                      description="尝试放宽项目、标签、快捷筛选或搜索关键词，即可查看全部隔离环境。"
                      ctaLabel="清空筛选条件"
                      ctaTestId="empty-clear-filters-btn"
                      onCta={resetAllFilters}
                    />
                  ) : (
                    <LumaEmptyState
                      testId="windows-empty-initial"
                      compact
                      icon={<Layers className="h-5 w-5" />}
                      title="创建你的第一个隔离浏览器窗口"
                      description="每个窗口拥有独立 46 项硬件指纹、专属代理桥接与 DPAPI 加密会话目录。"
                      ctaLabel="3 秒创建窗口"
                      ctaIcon={<Plus className="h-3.5 w-3.5" />}
                      onCta={openCreateProfile}
                    />
                  )}
                </td>
              </tr>
            ) : (
              pagedProfiles.map((p) => (
                <PagedProfileRow
                  key={p.id}
                  p={p}
                  checked={selectedIdSet.has(p.id)}
                  focused={focusedProfileId === p.id}
                  detectedEngines={bootstrap?.detectedEngines}
                  session={runningMap.get(p.id)}
                  setInspectorProfileId={setInspectorProfileId}
                  openEditProfile={openEditProfile}
                  refreshState={refreshState}
                  optimisticRestoreProfiles={optimisticRestoreProfiles}
                  statusTab={statusTab}
                  sortField={sortField}
                  colorPopoverId={colorPopoverId === p.id ? p.id : null}
                  setColorPopoverId={setColorPopoverId}
                  draggingProfileId={draggingProfileId}
                  setDraggingProfileId={setDraggingProfileId}
                  dragOverProfileId={dragOverProfileId === p.id ? p.id : null}
                  setDragOverProfileId={setDragOverProfileId}
                  editingNameId={editingNameId === p.id ? p.id : null}
                  setEditingNameId={setEditingNameId}
                  editingNameVal={editingNameId === p.id ? editingNameVal : ''}
                  setEditingNameVal={setEditingNameVal}
                  editingNoteId={editingNoteId === p.id ? p.id : null}
                  setEditingNoteId={setEditingNoteId}
                  editingNoteVal={editingNoteId === p.id ? editingNoteVal : ''}
                  setEditingNoteVal={setEditingNoteVal}
                  tagPopoverId={tagPopoverId === p.id ? p.id : null}
                  setTagPopoverId={setTagPopoverId}
                  newTagInput={tagPopoverId === p.id ? newTagInput : ''}
                  setNewTagInput={setNewTagInput}
                  quickProxyId={quickProxyId === p.id ? p.id : null}
                  setQuickProxyId={setQuickProxyId}
                  quickProxyRouteId={quickProxyId === p.id ? quickProxyRouteId : ''}
                  setQuickProxyRouteId={setQuickProxyRouteId}
                  quickProxyCustom={quickProxyId === p.id ? quickProxyCustom : ''}
                  setQuickProxyCustom={setQuickProxyCustom}
                  quickProxySyncGeo={quickProxyId === p.id ? quickProxySyncGeo : true}
                  setQuickProxySyncGeo={setQuickProxySyncGeo}
                  quickProxyBusy={quickProxyId === p.id ? quickProxyBusy : false}
                  setProxyModalIds={setProxyModalIds}
                  setSelectedRouteIds={setSelectedRouteIds}
                  setBatchCloneSource={setBatchCloneSource}
                  routes={routes}
                  prefs={prefs}
                  lookupRoute={lookupRoute}
                  colWidths={colWidths}
                  allTagOptions={allTagOptions}
                  handleOpenOrFocus={handleOpenOrFocus}
                  handleCloseProfile={handleCloseProfile}
                  handleRestoreSingleProfile={handleRestoreSingleProfile}
                  handleInspectTab={handleInspectTab}
                  handleSaveInlineName={stableHandleSaveInlineName}
                  handleSaveInlineNote={stableHandleSaveInlineNote}
                  handleToggleProfileTag={stableHandleToggleProfileTag}
                  handleCreateInlineTag={stableHandleCreateInlineTag}
                  handleToggleFavorite={handleToggleFavorite}
                  handleToggleRowSelect={handleToggleRowSelect}
                  handleOpenContextMenuAt={handleOpenContextMenuAt}
                  handleSetProfileColor={handleSetProfileColor}
                  handleReorderDrop={stableHandleReorderDrop}
                  handleQuickProxyApply={stableHandleQuickProxyApply}
                  handleTogglePhoneSync={handleTogglePhoneSync}
                  handleHandoffToPhone={handleHandoffToPhone}
                  handleExportProfileBackup={handleExportProfileBackup}
                  requestDeleteProfiles={requestDeleteProfiles}
                  handlePurgeSingleProfile={handlePurgeSingleProfile}
                  compactView={compactView}
                  showKernel={showKernel}
                  showNote={showNote}
                  showTags={showTags}
                  showProject={showProject}
                  showLastUsed={showLastUsed}
                  getTagStyle={getTagStyle}
                />
              ))
            )}
          </tbody>
        </table>
      </div>

      {/* Clean Compact Pagination Bar */}
      <div className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-t border-hairline bg-subtle/40 px-3 py-1.5 text-[12px] text-ink-secondary">
        <div className="flex items-center gap-2 tabular-nums">
          <span>总计 {filteredProfiles.length} 个窗口</span>
          <Select
            size="sm"
            aria-label="每页条数"
            className="w-[88px]"
            value={String(pageSize)}
            onValueChange={(v) => {
              if (!v) return;
              setCurrentPage(1);
              void savePreferences({ perPage: Number(v) });
            }}
            options={[
              { value: '10', label: '10 条/页' },
              { value: '20', label: '20 条/页' },
              { value: '50', label: '50 条/页' },
              { value: '100', label: '100 条/页' },
            ]}
          />
        </div>

        <div className="flex items-center gap-1 tabular-nums">
          <Button
            size="icon-xs"
            variant="outline"
            aria-label="上一页"
            disabled={safePage <= 1}
            onClick={() => setCurrentPage((p) => Math.max(1, p - 1))}
          >
            <ChevronLeft className="h-3.5 w-3.5" />
          </Button>
          <span className="px-2 text-[11.5px] font-medium text-ink">
            {safePage} / {maxPage}
          </span>
          <Button
            size="icon-xs"
            variant="outline"
            aria-label="下一页"
            disabled={safePage >= maxPage}
            onClick={() => setCurrentPage((p) => Math.min(maxPage, p + 1))}
          >
            <ChevronRight className="h-3.5 w-3.5" />
          </Button>
        </div>
      </div>
    </div>
  );
}

function bootstrapPerfEnabled() {
  return window.__LUMA_PERF__ !== undefined;
}
function recordPagedRow(id: number) {
  const perf = window.__LUMA_PERF__;
  if (perf) {
    const rows = (perf.pagedRows ??= {});
    rows[id] = (rows[id] ?? 0) + 1;
  }
}
function useLatestCallback<A extends unknown[], R>(fn: (...args: A) => R) {
  const ref = React.useRef(fn);
  React.useLayoutEffect(() => {
    ref.current = fn;
  });
  return React.useCallback((...args: A) => ref.current(...args), []);
}
type RowProps = Pick<
  Props,
  | 'setInspectorProfileId'
  | 'openEditProfile'
  | 'refreshState'
  | 'optimisticRestoreProfiles'
  | 'statusTab'
  | 'sortField'
  | 'colorPopoverId'
  | 'setColorPopoverId'
  | 'draggingProfileId'
  | 'setDraggingProfileId'
  | 'dragOverProfileId'
  | 'setDragOverProfileId'
  | 'editingNameId'
  | 'setEditingNameId'
  | 'editingNameVal'
  | 'setEditingNameVal'
  | 'editingNoteId'
  | 'setEditingNoteId'
  | 'editingNoteVal'
  | 'setEditingNoteVal'
  | 'tagPopoverId'
  | 'setTagPopoverId'
  | 'newTagInput'
  | 'setNewTagInput'
  | 'quickProxyId'
  | 'setQuickProxyId'
  | 'quickProxyRouteId'
  | 'setQuickProxyRouteId'
  | 'quickProxyCustom'
  | 'setQuickProxyCustom'
  | 'quickProxySyncGeo'
  | 'setQuickProxySyncGeo'
  | 'quickProxyBusy'
  | 'setProxyModalIds'
  | 'setSelectedRouteIds'
  | 'setBatchCloneSource'
  | 'routes'
  | 'prefs'
  | 'lookupRoute'
  | 'colWidths'
  | 'allTagOptions'
  | 'handleOpenOrFocus'
  | 'handleCloseProfile'
  | 'handleRestoreSingleProfile'
  | 'handleInspectTab'
  | 'handleSaveInlineName'
  | 'handleSaveInlineNote'
  | 'handleToggleProfileTag'
  | 'handleCreateInlineTag'
  | 'handleToggleFavorite'
  | 'handleToggleRowSelect'
  | 'handleOpenContextMenuAt'
  | 'handleSetProfileColor'
  | 'handleReorderDrop'
  | 'handleQuickProxyApply'
  | 'handleTogglePhoneSync'
  | 'handleHandoffToPhone'
  | 'handleExportProfileBackup'
  | 'requestDeleteProfiles'
  | 'handlePurgeSingleProfile'
  | 'compactView'
  | 'showKernel'
  | 'showNote'
  | 'showTags'
  | 'showProject'
  | 'showLastUsed'
  | 'getTagStyle'
> & {
  p: Props['pagedProfiles'][number];
  checked: boolean;
  focused: boolean;
  session: ReturnType<Props['runningMap']['get']>;
  detectedEngines?: NonNullable<Props['bootstrap']>['detectedEngines'];
};
const PagedProfileRow = React.memo(function PagedProfileRow({
  p,
  session,
  checked,
  focused,
  detectedEngines,
  setInspectorProfileId,
  openEditProfile,
  refreshState,
  optimisticRestoreProfiles,
  statusTab,
  sortField,
  colorPopoverId,
  setColorPopoverId,
  draggingProfileId,
  setDraggingProfileId,
  dragOverProfileId,
  setDragOverProfileId,
  editingNameId,
  setEditingNameId,
  editingNameVal,
  setEditingNameVal,
  editingNoteId,
  setEditingNoteId,
  editingNoteVal,
  setEditingNoteVal,
  tagPopoverId,
  setTagPopoverId,
  newTagInput,
  setNewTagInput,
  quickProxyId,
  setQuickProxyId,
  quickProxyRouteId,
  setQuickProxyRouteId,
  quickProxyCustom,
  setQuickProxyCustom,
  quickProxySyncGeo,
  setQuickProxySyncGeo,
  quickProxyBusy,
  setProxyModalIds,
  setSelectedRouteIds,
  setBatchCloneSource,
  routes,
  prefs,
  lookupRoute,
  colWidths,
  allTagOptions,
  handleOpenOrFocus,
  handleCloseProfile,
  handleRestoreSingleProfile,
  handleInspectTab,
  handleSaveInlineName,
  handleSaveInlineNote,
  handleToggleProfileTag,
  handleCreateInlineTag,
  handleToggleFavorite,
  handleToggleRowSelect,
  handleOpenContextMenuAt,
  handleSetProfileColor,
  handleReorderDrop,
  handleQuickProxyApply,
  handleTogglePhoneSync,
  handleHandoffToPhone,
  handleExportProfileBackup,
  requestDeleteProfiles,
  handlePurgeSingleProfile,
  compactView,
  showKernel,
  showNote,
  showTags,
  showProject,
  showLastUsed,
  getTagStyle,
}: RowProps) {
  if (bootstrapPerfEnabled()) recordPagedRow(p.id);
  const running = Boolean(session);
  const matchedRoute = lookupRoute(p);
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
  const fp = p.config.fingerprint;
  const isQuickProxyOpen = quickProxyId === p.id;
  const isEditingName = editingNameId === p.id;
  const isNoteOpen = editingNoteId === p.id;
  const isTagOpen = tagPopoverId === p.id;
  const noteLines = p.config.note ? p.config.note.split('\n') : [];
  const { visible: visibleTags, extra: extraTags } = fitVisibleTags(p.config.tags, colWidths.tags);

  const rowMoreItems: DropdownMenuItem[] =
    statusTab === 'trash'
      ? [
          {
            key: 'restore',
            label: '恢复窗口',
            icon: <RotateCcw size={13} />,
            onClick: async () => {
              await optimisticRestoreProfiles([p.id]);
              toast.success('已恢复窗口');
            },
          },
          {
            key: 'purge',
            danger: true,
            label: '彻底删除',
            icon: <Trash2 size={13} />,
            onClick: () => requestDeleteProfiles([p.id], true),
          },
        ]
      : [
          {
            key: 'edit',
            label: '编辑完整指纹配置',
            icon: <Edit3 size={13} />,
            onClick: () => openEditProfile(p.id),
          },
          {
            key: 'clone',
            label: '复制为新窗口',
            icon: <Copy size={13} />,
            onClick: async () => {
              const cloned = await api.cloneProfile(p.id);
              await refreshState();
              toast.success(`已复制创建「${cloned.config.name}」`);
            },
          },
          {
            key: 'batch-clone',
            label: '批量衍生克隆...',
            icon: <CopyPlus size={13} />,
            onClick: () => setBatchCloneSource(p),
          },
          {
            key: 'sync-geo',
            label: '按代理 IP 同步时区/语言',
            icon: <Globe size={13} />,
            onClick: async () => {
              try {
                await api.syncProfileGeoFromProxy(p.id);
                await refreshState();
                toast.success('已同步地理指纹');
              } catch (e) {
                toast.error(String(e));
              }
            },
          },
          {
            key: 'phone-sync-toggle',
            label: p.syncToPhone ? '取消手机同步' : '同步到手机',
            icon: <Smartphone size={13} />,
            onClick: () => void handleTogglePhoneSync(p),
          },
          {
            key: 'phone-handoff',
            label: '接力到手机',
            icon: <Send size={13} />,
            onClick: () => void handleHandoffToPhone(p),
          },
          {
            key: 'backup',
            label: '导出 DPAPI 加密备份',
            icon: <Download size={13} />,
            onClick: () => void handleExportProfileBackup(p),
          },
          { key: 'div-trash', type: 'divider' },
          {
            key: 'trash',
            danger: true,
            label: '移入回收站',
            icon: <Trash2 size={13} />,
            onClick: () => requestDeleteProfiles([p.id], false),
          },
        ];

  const quickProxyTrigger = (
    <button
      type="button"
      className="luma-chain-node clickable"
      data-testid={`quick-proxy-btn-${p.id}`}
      title={running ? '运行中快速热切代理' : '快速分配 / 切换代理 IP'}
      onClick={(e) => {
        e.stopPropagation();
        if (isQuickProxyOpen) {
          setQuickProxyId(null);
        } else {
          setQuickProxyId(p.id);
          setQuickProxyRouteId(matchedRoute ? matchedRoute.id : '');
          setQuickProxyCustom('');
        }
      }}
      aria-label="切换代理"
    >
      <Plus size={12} strokeWidth={2.2} />
    </button>
  );

  const quickProxySlot = isQuickProxyOpen ? (
    <Popover
      open
      onOpenChange={(open) => {
        if (!open) setQuickProxyId(null);
      }}
      align="start"
      trigger={quickProxyTrigger}
      content={
        <div
          data-testid={`quick-proxy-popover-${p.id}`}
          className="w-[292px] flex flex-col gap-2.5"
          onClick={(e) => e.stopPropagation()}
        >
          <div className="flex items-center justify-between gap-2">
            <span className="inline-flex items-center gap-1.5 text-[12.5px] font-semibold text-ink">
              <ArrowDownUp className="h-3.5 w-3.5 text-accent" />
              {running ? '运行中零重启热切代理' : '快捷绑定 / 切换代理'}
            </span>
            <Badge variant={running ? 'success' : 'default'}>
              {session?.bridge ? session.bridge.mode.toUpperCase() : p.proxyDisplay ? '已绑定' : '直连'}
            </Badge>
          </div>
          <Select
            size="sm"
            allowClear
            className="w-full"
            placeholder="从代理 IP 库选择线路"
            value={quickProxyRouteId || null}
            onValueChange={(v) => {
              setQuickProxyRouteId(v || '');
              if (v) setQuickProxyCustom('');
            }}
            options={routes.map((r) => ({
              value: r.id,
              label: `${r.name} · ${r.addressDisplay}${r.countryCode ? ` [${r.countryCode}]` : ''}`,
            }))}
          />
          <Input
            size="sm"
            data-testid="quick-swap-input"
            placeholder="或粘贴代理：http/socks5://ip:port"
            value={quickProxyCustom}
            onChange={(e) => {
              setQuickProxyCustom(e.target.value);
              if (e.target.value.trim()) setQuickProxyRouteId('');
            }}
            onKeyDown={(e) => {
              if (e.key === 'Enter') void handleQuickProxyApply(p, false);
            }}
          />
          {!running && (
            <div className="flex items-center justify-between text-[12px] text-ink-secondary">
              <span>按线路同步时区与语言</span>
              <Switch
                size="sm"
                aria-label="按线路同步时区与语言"
                checked={quickProxySyncGeo}
                onCheckedChange={setQuickProxySyncGeo}
              />
            </div>
          )}
          <div className="flex items-center justify-between gap-2">
            <Button
              size="xs"
              variant="outline"
              data-testid="quick-swap-direct-btn"
              loading={quickProxyBusy}
              onClick={() => void handleQuickProxyApply(p, true)}
            >
              切为直连
            </Button>
            <Button
              size="xs"
              variant="primary"
              data-testid="quick-swap-apply-btn"
              loading={quickProxyBusy}
              onClick={() => void handleQuickProxyApply(p, false)}
            >
              {running ? '立即热切' : '确认绑定'}
            </Button>
          </div>
        </div>
      }
    />
  ) : (
    quickProxyTrigger
  );

  const pyClass = prefs?.compact ? 'py-1.5' : 'py-2.5';

  return (
    <tr
      key={p.id}
      data-row-key={p.id}
      data-row-profile-id={p.id}
      data-kbd-focused={focused ? 'true' : undefined}
      onDragOver={(e) => {
        if (draggingProfileId === null || draggingProfileId === p.id) return;
        e.preventDefault();
        e.dataTransfer.dropEffect = 'move';
        if (dragOverProfileId !== p.id) setDragOverProfileId(p.id);
      }}
      onDragLeave={() => {
        if (dragOverProfileId === p.id) setDragOverProfileId(null);
      }}
      onDrop={(e) => {
        e.preventDefault();
        const raw = e.dataTransfer.getData('text/plain');
        const srcId = draggingProfileId ?? (raw ? Number(raw) : NaN);
        if (Number.isFinite(srcId)) void handleReorderDrop(srcId, p.id);
      }}
      onContextMenu={(e) => {
        e.preventDefault();
        handleOpenContextMenuAt(p, e.clientX, e.clientY);
      }}
      className={cn(
        'group transition-colors duration-100',
        checked ? 'bg-accent-soft/35' : 'hover:bg-subtle/75',
        focused && 'ring-1 ring-inset ring-accent bg-accent-soft/35',
        draggingProfileId === p.id && 'opacity-45',
        dragOverProfileId === p.id && draggingProfileId !== p.id && 'border-t-2 border-t-accent'
      )}
    >
      <td className={cn('px-1 text-center align-middle', pyClass)}>
        <Checkbox
          data-testid={`row-checkbox-${p.id}`}
          aria-label={`选择 ${p.config.name}`}
          checked={checked}
          onCheckedChange={(v) => handleToggleRowSelect(p.id, v)}
        />
      </td>

      {/* Code + EnvChain */}
      <td className={cn('px-1.5 align-middle overflow-hidden', pyClass)}>
        <div className="flex items-center gap-1 overflow-hidden">
          {statusTab !== 'trash' && (
            <Tooltip
              content={
                sortField === 'default'
                  ? '拖拽调整窗口顺序'
                  : '当前已按列排序，恢复「默认拖拽序」后可拖动'
              }
            >
              <span
                data-testid={`drag-handle-${p.id}`}
                draggable={sortField === 'default'}
                onDragStart={(e) => {
                  if (sortField !== 'default') {
                    e.preventDefault();
                    return;
                  }
                  e.stopPropagation();
                  setDraggingProfileId(p.id);
                  e.dataTransfer.effectAllowed = 'move';
                  e.dataTransfer.setData('text/plain', String(p.id));
                }}
                onDragEnd={() => {
                  setDraggingProfileId(null);
                  setDragOverProfileId(null);
                }}
                onClick={(e) => e.stopPropagation()}
                className={cn(
                  'inline-flex shrink-0 text-ink-muted/60 hover:text-ink-secondary',
                  sortField === 'default'
                    ? 'cursor-grab active:cursor-grabbing'
                    : 'opacity-35 cursor-not-allowed'
                )}
              >
                <GripVertical size={12} />
              </span>
            </Tooltip>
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
            quickProxySlot={quickProxySlot}
          />
        </div>
      </td>

      {/* Name + Favorite + Color Dot */}
      <td className={cn('px-2 align-middle overflow-hidden', pyClass)}>
        <div className="flex items-center gap-1.5 min-w-0">
          <button
            type="button"
            data-testid={`fav-star-btn-${p.id}`}
            data-fav={p.favorite ? '1' : '0'}
            aria-label={p.favorite ? '取消收藏' : '收藏窗口'}
            onClick={(e) => {
              e.stopPropagation();
              void handleToggleFavorite(p);
            }}
            className={cn(
              'inline-flex shrink-0 p-0.5 cursor-pointer transition-colors',
              p.favorite ? 'text-warning' : 'text-ink-muted/70 hover:text-warning'
            )}
          >
            <Star size={13.5} fill={p.favorite ? 'currentColor' : 'none'} />
          </button>

          <Popover
            open={colorPopoverId === p.id}
            onOpenChange={(open) => setColorPopoverId(open ? p.id : null)}
            align="start"
            className="p-2"
            trigger={
              <button
                type="button"
                data-testid={`color-dot-btn-${p.id}`}
                data-color-id={p.color || 0}
                title={`色彩标记：${dotMeta.label}（点击切换）`}
                aria-label="色彩标记"
                className={cn('luma-color-dot-trigger', p.color > 0 && 'has-color')}
                onClick={(e) => e.stopPropagation()}
              >
                <span
                  className="luma-color-dot"
                  style={{
                    background: p.color > 0 ? dotMeta.hex : 'transparent',
                    border:
                      p.color > 0 ? `2px solid ${dotMeta.soft}` : '1.5px dashed var(--luma-text-muted)',
                  }}
                />
              </button>
            }
            content={
              <div
                data-testid="color-dot-popover"
                className="flex items-center gap-1.5"
                onClick={(e) => e.stopPropagation()}
              >
                {PROFILE_COLOR_DOTS.map((c) => {
                  const active = (p.color || 0) === c.id;
                  return (
                    <button
                      key={c.id}
                      type="button"
                      title={c.label}
                      data-testid={`color-dot-opt-${c.id}`}
                      aria-label={c.label}
                      onClick={() => void handleSetProfileColor(p, c.id)}
                      className={cn(
                        'inline-flex h-6 w-6 items-center justify-center rounded-full border transition-transform hover:scale-110 cursor-pointer',
                        active ? 'border-accent bg-accent-soft' : 'border-transparent hover:bg-hover'
                      )}
                    >
                      <span
                        className="h-3 w-3 rounded-full"
                        style={{
                          background: c.id === 0 ? 'transparent' : c.hex,
                          border:
                            c.id === 0
                              ? '1.5px dashed var(--luma-text-muted)'
                              : '1.5px solid rgba(255,255,255,0.45)',
                        }}
                      />
                    </button>
                  );
                })}
              </div>
            }
          />

          {isEditingName ? (
            <Input
              size="sm"
              autoFocus
              data-testid={`inline-name-input-${p.id}`}
              value={editingNameVal}
              onChange={(e) => setEditingNameVal(e.target.value)}
              onBlur={() => void handleSaveInlineName(p)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') void handleSaveInlineName(p);
                if (e.key === 'Escape') setEditingNameId(null);
              }}
            />
          ) : (
            <div
              className="flex items-center gap-1 min-w-0 flex-1"
              onDoubleClick={() => {
                setEditingNameId(p.id);
                setEditingNameVal(p.config.name);
              }}
            >
              <Tooltip content={`${p.config.name}（双击可快速改名）`}>
                <span
                  onClick={() => setInspectorProfileId(p.id)}
                  className="truncate text-[13px] font-medium text-ink hover:text-accent cursor-pointer transition-colors"
                >
                  {p.config.name}
                </span>
              </Tooltip>
              {p.syncToPhone && (
                <Tooltip
                  content={
                    p.phoneHandoffPending
                      ? '该环境刚在手机端使用，建议先拉取最新 Cookie 与标签'
                      : '已开启同步到手机「电脑互通」'
                  }
                >
                  <span
                    data-testid={`phone-sync-badge-${p.id}`}
                    className={cn(
                      'inline-flex shrink-0 items-center',
                      p.phoneHandoffPending ? 'text-warning' : 'text-ink-muted'
                    )}
                  >
                    <Smartphone size={12.5} />
                  </span>
                </Tooltip>
              )}
              {running && (compactView || !showKernel) && (
                <LivePageCountPill
                  profileId={p.id}
                  initialTabsCount={session?.tabsCount ?? 1}
                  onClick={(e) => {
                    e.stopPropagation();
                    setInspectorProfileId(p.id, 'tabs');
                  }}
                />
              )}
              <button
                type="button"
                aria-label="行内改名"
                data-testid={`inline-name-btn-${p.id}`}
                onClick={() => {
                  setEditingNameId(p.id);
                  setEditingNameVal(p.config.name);
                }}
                className="opacity-0 group-hover:opacity-100 focus-visible:opacity-100 inline-flex h-5 w-5 shrink-0 items-center justify-center rounded-[5px] text-ink-muted hover:bg-hover hover:text-ink transition-opacity cursor-pointer"
              >
                <Edit3 size={11.5} />
              </button>
            </div>
          )}
        </div>
      </td>

      {/* Action */}
      <td className={cn('px-1.5 align-middle overflow-hidden', pyClass)}>
        <MemoActionCell
          profile={p}
          isTrash={statusTab === 'trash'}
          isRunning={running}
          launchMode={session?.launchMode}
          onOpenOrFocus={handleOpenOrFocus}
          onCloseProfile={handleCloseProfile}
          onRestoreProfile={handleRestoreSingleProfile}
          onPurgeProfile={handlePurgeSingleProfile}
        />
      </td>

      {/* Compact Mode: Proxy & Region */}
      {compactView && (
        <td className={cn('px-2 align-middle overflow-hidden', pyClass)}>
          <div className="flex items-center gap-2 min-w-0">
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
        </td>
      )}

      {/* Kernel & Live Traffic */}
      {showKernel && (
        <td className={cn('px-1.5 align-middle overflow-hidden', pyClass)}>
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
            initialTabsCount={session?.tabsCount ?? 0}
            initialBridge={session?.bridge ?? null}
            detectedEngines={detectedEngines}
            onInspect={handleInspectTab}
          />
        </td>
      )}

      {/* Multiline Note */}
      {showNote && (
        <td className={cn('px-2 align-middle overflow-hidden', pyClass)}>
          {(() => {
            const cellBody = (
              <div
                data-testid={`inline-note-cell-${p.id}`}
                title={isNoteOpen ? undefined : p.config.note || '点击添加多行备注'}
                onClick={() => {
                  if (!isNoteOpen) {
                    setEditingNoteId(p.id);
                    setEditingNoteVal(p.config.note);
                  }
                }}
                className={cn(
                  'flex items-center gap-1 text-[12px] cursor-pointer min-w-0',
                  p.config.note ? 'text-ink-secondary' : 'text-ink-muted'
                )}
              >
                <span className="truncate flex-1 min-w-0">{noteLines[0] || '添加备注...'}</span>
                {noteLines.length > 1 && (
                  <span
                    data-testid={`note-lines-badge-${p.id}`}
                    className="tabular-nums shrink-0 rounded bg-subtle border border-hairline px-1 text-[10px] text-ink-muted"
                  >
                    {noteLines.length}行
                  </span>
                )}
              </div>
            );
            if (!isNoteOpen) return cellBody;
            return (
              <Popover
                open
                onOpenChange={(open) => {
                  if (!open) setEditingNoteId(null);
                }}
                align="start"
                trigger={cellBody}
                content={
                  <div
                    data-testid="multiline-note-popover"
                    className="w-[296px] flex flex-col gap-2"
                    onClick={(e) => e.stopPropagation()}
                  >
                    <div className="flex items-center justify-between text-[11.5px]">
                      <span className="font-semibold text-ink">运营交接备注（支持多行）</span>
                      <span className="text-ink-muted">Shift+Enter 换行</span>
                    </div>
                    <Textarea
                      autoFocus
                      rows={4}
                      maxLength={400}
                      data-testid={`inline-note-input-${p.id}`}
                      value={editingNoteVal}
                      placeholder="可记录店铺 ID、养号阶段、交接人等..."
                      onChange={(e) => setEditingNoteVal(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === 'Escape') {
                          e.preventDefault();
                          setEditingNoteId(null);
                        } else if (e.key === 'Enter' && (!e.shiftKey || e.ctrlKey || e.metaKey)) {
                          e.preventDefault();
                          void handleSaveInlineNote(p);
                        }
                      }}
                    />
                    <div className="flex items-center justify-between">
                      <span className="tabular-nums text-[11px] text-ink-muted">
                        {editingNoteVal.length} / 400
                      </span>
                      <div className="flex items-center gap-1.5">
                        <Button size="xs" variant="outline" onClick={() => setEditingNoteId(null)}>
                          取消
                        </Button>
                        <Button
                          size="xs"
                          variant="primary"
                          data-testid="inline-note-save-btn"
                          onClick={() => void handleSaveInlineNote(p)}
                        >
                          保存备注
                        </Button>
                      </div>
                    </div>
                  </div>
                }
              />
            );
          })()}
        </td>
      )}

      {/* Inline Tags */}
      {showTags && (
        <td className={cn('px-1.5 align-middle overflow-hidden', pyClass)}>
          {(() => {
            const tagCell = (
              <div
                data-testid={`inline-tags-cell-${p.id}`}
                onClick={() => {
                  if (!isTagOpen) setTagPopoverId(p.id);
                }}
                title="点击快速编辑标签"
                className="flex items-center gap-1 overflow-hidden cursor-pointer min-h-[24px]"
              >
                {visibleTags.map((t) => {
                  const st = getTagStyle(t);
                  return (
                    <span
                      key={t}
                      data-testid="inline-tag-pill"
                      style={{
                        maxWidth: Math.max(48, colWidths.tags - 24),
                        background: st.bg,
                        color: st.color,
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
            );
            if (!isTagOpen) return tagCell;
            return (
              <Popover
                open
                onOpenChange={(open) => {
                  if (!open) {
                    setTagPopoverId(null);
                    setNewTagInput('');
                  }
                }}
                align="start"
                trigger={tagCell}
                content={
                  <div
                    data-testid="inline-tags-popover"
                    className="w-[238px] flex flex-col gap-2"
                    onClick={(e) => e.stopPropagation()}
                  >
                    <div className="text-[12px] font-semibold text-ink-secondary">
                      行内快速管理标签 ({p.config.tags.length}/8)
                    </div>
                    <div className="flex flex-wrap gap-1.5 max-h-[140px] overflow-y-auto">
                      {allTagOptions.length === 0 ? (
                        <span className="text-[11.5px] text-ink-muted">
                          暂无已有标签，输入新标签回车创建
                        </span>
                      ) : (
                        allTagOptions.map((t) => {
                          const has = p.config.tags.includes(t);
                          const st = getTagStyle(t);
                          return (
                            <button
                              key={t}
                              type="button"
                              data-testid={`inline-tag-opt-${t}`}
                              onClick={() => void handleToggleProfileTag(p, t)}
                              style={
                                has
                                  ? {
                                      background: st.bg,
                                      color: st.color,
                                      borderColor: st.color,
                                    }
                                  : undefined
                              }
                              className={cn(
                                'inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-[11px] font-medium cursor-pointer transition-colors',
                                !has && 'bg-subtle border-hairline text-ink-secondary hover:bg-hover'
                              )}
                            >
                              {has && <Check className="h-2.5 w-2.5" />}
                              <span>{t}</span>
                            </button>
                          );
                        })
                      )}
                    </div>
                    <Input
                      size="sm"
                      data-testid="inline-tag-create-input"
                      placeholder="输入新标签名回车创建..."
                      value={newTagInput}
                      onChange={(e) => setNewTagInput(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === 'Enter') void handleCreateInlineTag(p);
                      }}
                      trailing={
                        <button
                          type="button"
                          aria-label="添加新标签"
                          onClick={() => void handleCreateInlineTag(p)}
                          className="text-accent hover:opacity-80 cursor-pointer"
                        >
                          <Plus className="h-3.5 w-3.5" />
                        </button>
                      }
                    />
                  </div>
                }
              />
            );
          })()}
        </td>
      )}

      {/* Project */}
      {showProject && (
        <td className={cn('px-1.5 align-middle overflow-hidden', pyClass)}>
          <Tooltip content={p.config.group || '默认项目'}>
            <span className="inline-block max-w-full truncate rounded-[6px] bg-subtle border border-hairline px-1.5 py-0.5 text-[11px] text-ink-secondary align-middle">
              {p.config.group || '默认项目'}
            </span>
          </Tooltip>
        </td>
      )}

      {/* Last Used */}
      {showLastUsed && (
        <td className={cn('px-1.5 align-middle overflow-hidden', pyClass)}>
          <Tooltip content={formatTimestamp(p.lastUsed)}>
            <span className="tabular-nums whitespace-nowrap text-[11.5px] text-ink-secondary">
              {formatShortTime(p.lastUsed)}
            </span>
          </Tooltip>
        </td>
      )}

      {/* Other Actions */}
      <td className={cn('px-1.5 align-middle overflow-hidden', pyClass)}>
        <div className="inline-flex items-center gap-0.5">
          <Tooltip content="查看实时详情 / 标签页 / Cookie">
            <Button
              variant="ghost"
              size="icon-xs"
              aria-label={`查看 ${p.config.name} 详情`}
              data-testid={`inspect-profile-btn-${p.id}`}
              onClick={() => setInspectorProfileId(p.id)}
            >
              <Info className="h-3.5 w-3.5" />
            </Button>
          </Tooltip>
          <Tooltip content="快速切换代理">
            <Button
              variant="ghost"
              size="icon-xs"
              aria-label={`切换 ${p.config.name} 代理`}
              onClick={() => {
                setProxyModalIds([p.id]);
                setSelectedRouteIds(matchedRoute ? [matchedRoute.id] : []);
              }}
            >
              <Globe className="h-3.5 w-3.5" />
            </Button>
          </Tooltip>
          <DropdownMenu
            items={rowMoreItems}
            trigger={
              <Button variant="ghost" size="icon-xs" aria-label="更多操作">
                <MoreVertical className="h-3.5 w-3.5" />
              </Button>
            }
          />
        </div>
      </td>
    </tr>
  );
});
