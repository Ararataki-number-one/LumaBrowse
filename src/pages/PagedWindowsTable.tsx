import React from 'react';
import { Layers, Plus, Search, Trash2 } from 'lucide-react';
import { LumaEmptyState } from '../components/LumaEmptyState';
import { TableHeader } from './windows/paged/TableHeader';
import { Pagination } from './windows/paged/Pagination';
import { PagedProfileRow } from './windows/paged/PagedProfileRow';
import type { Props } from './windows/paged/types';

function useLatestCallback<A extends unknown[], R>(fn: (...args: A) => R) {
  const ref = React.useRef(fn);
  React.useLayoutEffect(() => {
    ref.current = fn;
  });
  return React.useCallback((...args: A) => ref.current(...args), []);
}

export default function PagedWindowsTable(props: Props) {
  const {
    setInspectorProfileId,
    openCreateProfile,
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
    allTagOptions,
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
          <TableHeader model={props} />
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

      <Pagination model={props} />
    </div>
  );
}
