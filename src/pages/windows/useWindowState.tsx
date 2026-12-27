import React, { useCallback, useEffect, useRef, useState } from 'react';
import type { ProfileView, SavedFilter } from '../../api/types';
import { useFields } from '../../store/bootstrap/selectors';
import { useAppStore } from '../../store/useAppStore';

import { useAnyDialogOpen } from '../../components/ui';
import type { VirtualTableHandle } from '../../components/VirtualWindowsTable';
import { getPerfCounters } from '../../components/WindowsCells';

import { ContextMenuState } from './options';
import {
  SORT_STORAGE_KEY,
  SortDir,
  SortField,
  StatusTab,
  TableViewMode,
  loadInitialSort,
  loadLocalSavedViews,
  loadPinRunning,
  loadTableViewMode,
} from './preferences';
export function useWindowState() {
  getPerfCounters().tableRenders += 1;

  const bootstrap = useFields(
    'profiles',
    'routes',
    'prefs',
    'running',
    'projects',
    'recovery',
    'detectedEngines'
  );
  const resolvedTheme = useAppStore((s) => s.resolvedTheme);
  const resolvedDark = useAppStore((s) => s.resolvedDark);
  const sidebarCollapsed = useAppStore((s) => s.sidebarCollapsed);
  const selectedProfileIds = useAppStore((s) => s.selectedProfileIds);
  const activeProjectFilter = useAppStore((s) => s.activeProjectFilter);
  const setSelectedProfileIds = useAppStore((s) => s.setSelectedProfileIds);
  const setInspectorProfileId = useAppStore((s) => s.setInspectorProfileId);
  const openCreateProfile = useAppStore((s) => s.openCreateProfile);
  const openQuickCreate = useAppStore((s) => s.openQuickCreate);
  const openEditProfile = useAppStore((s) => s.openEditProfile);
  const setPage = useAppStore((s) => s.setPage);
  const setActiveProjectFilter = useAppStore((s) => s.setActiveProjectFilter);
  const savePreferences = useAppStore((s) => s.savePreferences);
  const refreshState = useAppStore((s) => s.refreshState);
  const refreshProfiles = useAppStore((s) => s.refreshProfiles);
  const optimisticInlineUpdate = useAppStore((s) => s.optimisticInlineUpdate);
  const optimisticReorderProfiles = useAppStore((s) => s.optimisticReorderProfiles);
  const optimisticTrashProfiles = useAppStore((s) => s.optimisticTrashProfiles);
  const optimisticRestoreProfiles = useAppStore((s) => s.optimisticRestoreProfiles);
  const anyDialogOpen = useAnyDialogOpen();

  const isWarm = resolvedTheme === 'warm';

  const [statusTab, setStatusTab] = useState<StatusTab>('all');
  const [viewMode, setViewMode] = useState<TableViewMode>(loadTableViewMode);
  const [pinRunning, setPinRunning] = useState<boolean>(loadPinRunning);
  const [filterPopoverOpen, setFilterPopoverOpen] = useState(false);
  const [currentPage, setCurrentPage] = useState<number>(1);
  const [search, setSearch] = useState('');
  const [tagFilter, setTagFilter] = useState<string>('');
  const [kernelFilter, setKernelFilter] = useState<string>('');
  const [colorFilter, setColorFilter] = useState<number | null>(null);
  const [quickFilter, setQuickFilter] = useState<
    '' | 'running' | 'direct' | 'proxy_err' | 'today' | 'favorite'
  >('');
  const [sortState, setSortState] = useState<{ field: SortField; dir: SortDir }>(loadInitialSort);
  const { field: sortField, dir: sortDir } = sortState;

  const updateSort = useCallback((next: { field: SortField; dir: SortDir }) => {
    setSortState(next);
    setCurrentPage(1);
    try {
      localStorage.setItem(SORT_STORAGE_KEY, JSON.stringify(next));
    } catch {
      // ignore
    }
  }, []);

  const toggleColumnSort = useCallback((field: Exclude<SortField, 'default'>) => {
    setSortState((cur) => {
      let next: { field: SortField; dir: SortDir };
      if (cur.field !== field) {
        next = { field, dir: field === 'lastUsed' || field === 'created' ? 'desc' : 'asc' };
      } else if (cur.dir === 'asc') {
        next = { field, dir: 'desc' };
      } else if (field === 'lastUsed' || field === 'created') {
        next = cur.dir === 'desc' ? { field, dir: 'asc' } : { field: 'default', dir: 'asc' };
      } else {
        next = { field: 'default', dir: 'asc' };
      }
      try {
        localStorage.setItem(SORT_STORAGE_KEY, JSON.stringify(next));
      } catch {
        // ignore
      }
      return next;
    });
    setCurrentPage(1);
  }, []);

  const [colorPopoverId, setColorPopoverId] = useState<number | null>(null);
  const [draggingProfileId, setDraggingProfileId] = useState<number | null>(null);
  const [dragOverProfileId, setDragOverProfileId] = useState<number | null>(null);
  const [focusedProfileId, setFocusedProfileId] = useState<number | null>(null);
  const [bulkProbeBusy, setBulkProbeBusy] = useState(false);

  const [saveFilterOpen, setSaveFilterOpen] = useState(false);
  const [filterNameInput, setFilterNameInput] = useState('');
  const [localSavedViews, setLocalSavedViews] = useState<SavedFilter[]>(loadLocalSavedViews);
  const [colSettingsOpen, setColSettingsOpen] = useState(false);

  const [editingNameId, setEditingNameId] = useState<number | null>(null);
  const [editingNameVal, setEditingNameVal] = useState('');
  const [editingNoteId, setEditingNoteId] = useState<number | null>(null);
  const [editingNoteVal, setEditingNoteVal] = useState('');
  const [tagPopoverId, setTagPopoverId] = useState<number | null>(null);
  const [newTagInput, setNewTagInput] = useState('');

  const [quickProxyId, setQuickProxyId] = useState<number | null>(null);
  const [quickProxyRouteId, setQuickProxyRouteId] = useState<string>('');
  const [quickProxyCustom, setQuickProxyCustom] = useState<string>('');
  const [quickProxySyncGeo, setQuickProxySyncGeo] = useState<boolean>(true);
  const [quickProxyBusy, setQuickProxyBusy] = useState<boolean>(false);

  const [ctxMenu, setCtxMenu] = useState<ContextMenuState | null>(null);
  const [ctxActiveIdx, setCtxActiveIdx] = useState<number>(0);

  const [proxyModalIds, setProxyModalIds] = useState<number[] | null>(null);
  const [selectedRouteIds, setSelectedRouteIds] = useState<string[]>([]);
  const [batchModalOpen, setBatchModalOpen] = useState(false);
  const [batchCloneSource, setBatchCloneSource] = useState<ProfileView | null>(null);
  const [cookieTransferProfile, setCookieTransferProfile] = useState<ProfileView | null>(null);
  const [comparePair, setComparePair] = useState<[number, number] | null>(null);
  const [bulkBookmarksOpen, setBulkBookmarksOpen] = useState(false);
  const [emptyTrashOpen, setEmptyTrashOpen] = useState(false);
  const [emptyTrashBusy, setEmptyTrashBusy] = useState(false);
  const [deleteConfirm, setDeleteConfirm] = useState<{
    ids: number[];
    permanent: boolean;
  } | null>(null);
  const [deleteConfirmBusy, setDeleteConfirmBusy] = useState(false);

  const tableWrapRef = useRef<HTMLDivElement | null>(null);
  const virtualTableHandleRef = useRef<VirtualTableHandle | null>(null);
  const [tableWrapWidth, setTableWrapWidth] = useState<number>(1132);
  const [guideLeft, setGuideLeft] = useState<number | null>(null);
  const [localWidths, setLocalWidths] = useState<Record<string, number>>({});
  const widthSaveTimer = useRef<number | null>(null);

  useEffect(() => {
    const el = tableWrapRef.current;
    if (!el || typeof ResizeObserver === 'undefined') return;
    const update = () => {
      const w = el.clientWidth;
      if (w > 200) setTableWrapWidth(w);
    };
    update();
    const ro = new ResizeObserver(update);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  React.useLayoutEffect(() => {
    if (
      !document.querySelector('[data-row-profile-id]') ||
      !document.querySelector('[data-testid=windows-search-input]') ||
      performance.getEntriesByName('table-dom').length
    )
      return;
    performance.mark('table-dom');
    requestAnimationFrame(() => performance.mark('table-frame'));
  }, []);
  return {
    bootstrap,
    resolvedTheme,
    resolvedDark,
    sidebarCollapsed,
    selectedProfileIds,
    activeProjectFilter,
    setSelectedProfileIds,
    setInspectorProfileId,
    openCreateProfile,
    openQuickCreate,
    openEditProfile,
    setPage,
    setActiveProjectFilter,
    savePreferences,
    refreshState,
    refreshProfiles,
    optimisticInlineUpdate,
    optimisticReorderProfiles,
    optimisticTrashProfiles,
    optimisticRestoreProfiles,
    anyDialogOpen,
    isWarm,
    statusTab,
    setStatusTab,
    viewMode,
    setViewMode,
    pinRunning,
    setPinRunning,
    filterPopoverOpen,
    setFilterPopoverOpen,
    currentPage,
    setCurrentPage,
    search,
    setSearch,
    tagFilter,
    setTagFilter,
    kernelFilter,
    setKernelFilter,
    colorFilter,
    setColorFilter,
    quickFilter,
    setQuickFilter,
    sortField,
    sortDir,
    updateSort,
    toggleColumnSort,
    colorPopoverId,
    setColorPopoverId,
    draggingProfileId,
    setDraggingProfileId,
    dragOverProfileId,
    setDragOverProfileId,
    focusedProfileId,
    setFocusedProfileId,
    bulkProbeBusy,
    setBulkProbeBusy,
    saveFilterOpen,
    setSaveFilterOpen,
    filterNameInput,
    setFilterNameInput,
    localSavedViews,
    setLocalSavedViews,
    colSettingsOpen,
    setColSettingsOpen,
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
    setQuickProxyBusy,
    ctxMenu,
    setCtxMenu,
    ctxActiveIdx,
    setCtxActiveIdx,
    proxyModalIds,
    setProxyModalIds,
    selectedRouteIds,
    setSelectedRouteIds,
    batchModalOpen,
    setBatchModalOpen,
    batchCloneSource,
    setBatchCloneSource,
    cookieTransferProfile,
    setCookieTransferProfile,
    comparePair,
    setComparePair,
    bulkBookmarksOpen,
    setBulkBookmarksOpen,
    emptyTrashOpen,
    setEmptyTrashOpen,
    emptyTrashBusy,
    setEmptyTrashBusy,
    deleteConfirm,
    setDeleteConfirm,
    deleteConfirmBusy,
    setDeleteConfirmBusy,
    tableWrapRef,
    virtualTableHandleRef,
    tableWrapWidth,
    guideLeft,
    setGuideLeft,
    localWidths,
    setLocalWidths,
    widthSaveTimer,
  };
}
