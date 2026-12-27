import React, { Suspense } from 'react';

import { PagedWindowsTable, VirtualWindowsTable } from '../../runtime/tableViews';
import { type WindowsPageModel } from './useWindowsPageModel';

export function Table({ model }: { model: WindowsPageModel }) {
  const {
    bootstrap,
    resolvedTheme,
    selectedProfileIds,
    openCreateProfile,
    statusTab,
    focusedProfileId,
    tableWrapRef,
    virtualTableHandleRef,
    tableWrapWidth,
    guideLeft,
    prefs,
    virtualAllMode,
    lookupRoute,
    runningMap,
    colWidths,
    filteredProfiles,
    virtualRowHeight,
    selectedIdSet,
    handleVirtualSelectAll,
    handleExitVirtualMode,
    handleOpenOrFocus,
    handleCloseProfile,
    handleRestoreSingleProfile,
    handleInspectTab,
    handleToggleFavorite,
    handleToggleRowSelect,
    handleOpenProxyModalForProfile,
    handleOpenContextMenuAt,
    handlePurgeSingleProfile,
    compactView,
    showKernel,
    showNote,
    showTags,
    showProject,
    showLastUsed,
    rawColsTotalWidth,
    needsHorizontalScroll,
    virtualColumns,
  } = model;
  return (
    <>
      {/* Main Data Surface: Virtualized Table OR Clean Semantic Pagination Table */}
      <div
        ref={tableWrapRef}
        className="luma-table-wrap relative flex flex-1 min-h-0 flex-col overflow-hidden"
      >
        {guideLeft !== null && (
          <div
            style={{ left: guideLeft }}
            className="pointer-events-none absolute top-0 bottom-0 z-30 w-px bg-accent"
          />
        )}

        {virtualAllMode ? (
          <Suspense
            fallback={<div className="flex-1 rounded-[10px] border border-hairline bg-subtle/30" />}
          >
            <VirtualWindowsTable
              filteredProfiles={filteredProfiles}
              columns={virtualColumns}
              rowHeight={virtualRowHeight}
              totalTableScrollX={rawColsTotalWidth}
              tableWrapWidth={tableWrapWidth}
              needsHorizontalScroll={needsHorizontalScroll}
              isTrash={statusTab === 'trash'}
              compactView={compactView}
              resolvedTheme={resolvedTheme}
              selectedProfileIdsCount={selectedProfileIds.length}
              selectedIdSet={selectedIdSet}
              focusedProfileId={focusedProfileId}
              runningMap={runningMap}
              lookupRoute={lookupRoute}
              detectedEngines={bootstrap?.detectedEngines}
              tagColors={prefs?.tags}
              colWidths={colWidths}
              showKernel={showKernel}
              showNote={showNote}
              showTags={showTags}
              showProject={showProject}
              showLastUsed={showLastUsed}
              scrollHandleRef={virtualTableHandleRef}
              onSelectAll={handleVirtualSelectAll}
              onToggleSelect={handleToggleRowSelect}
              onToggleFavorite={handleToggleFavorite}
              onOpenOrFocus={handleOpenOrFocus}
              onCloseProfile={handleCloseProfile}
              onRestoreProfile={handleRestoreSingleProfile}
              onPurgeProfile={handlePurgeSingleProfile}
              onInspect={handleInspectTab}
              onOpenProxyModal={handleOpenProxyModalForProfile}
              onOpenContextMenu={handleOpenContextMenuAt}
              onOpenCreateProfile={openCreateProfile}
              onExitVirtualMode={handleExitVirtualMode}
            />
          </Suspense>
        ) : (
          <React.Suspense fallback={null}>
            <PagedWindowsTable {...model} />
          </React.Suspense>
        )}
      </div>
    </>
  );
}
