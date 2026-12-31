import { useCallback, useMemo, useRef } from 'react';
import type { ProfileView, RouteView, RunningSessionView, SavedFilter } from '../../api/types';
import { routeIndex } from '../../store/bootstrap/selectors';

import { toast } from '../../components/ui';
import { getPerfCounters } from '../../components/WindowsCells';

import { DEFAULT_COL_WIDTHS } from './options';
import {
  PIN_RUNNING_STORAGE_KEY,
  SortDir,
  SortField,
  StatusTab,
  TableViewMode,
  VIEW_MODE_STORAGE_KEY,
  writeLocalSavedViews,
} from './preferences';
import { extractDisplayHostPort, getProfileSearchBlob } from './search';
import { useWindowState } from './useWindowState';
export function useWindowFilters({
  bootstrap,
  selectedProfileIds,
  activeProjectFilter,
  setSelectedProfileIds,
  openQuickCreate,
  setActiveProjectFilter,
  savePreferences,
  statusTab,
  setStatusTab,
  setViewMode,
  pinRunning,
  setPinRunning,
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
  setSaveFilterOpen,
  filterNameInput,
  setFilterNameInput,
  localSavedViews,
  setLocalSavedViews,
  tableWrapRef,
  setGuideLeft,
  localWidths,
  setLocalWidths,
  widthSaveTimer,
}: ReturnType<typeof useWindowState>) {
  const profiles = bootstrap?.profiles ?? [];
  const routes = bootstrap?.routes ?? [];
  const prefs = bootstrap?.prefs;
  const savedFilters = useMemo(() => {
    const map = new Map<string, SavedFilter>();
    for (const v of localSavedViews) map.set(v.name, v);
    for (const v of prefs?.filters ?? []) map.set(v.name, v);
    return Array.from(map.values());
  }, [localSavedViews, prefs?.filters]);
  const virtualAllMode = (prefs?.perPage ?? 20) === 0;

  const routeLookup = useMemo(() => routeIndex(routes), [routes]);
  const lookupRoute = useCallback(
    (p: ProfileView): RouteView | null => {
      if (!p.proxyDisplay) return null;
      const exact = routeLookup.byDisplay.get(p.proxyDisplay);
      if (exact) return exact;
      const hp = extractDisplayHostPort(p.proxyDisplay);
      return hp ? routeLookup.byHostPort.get(hp) ?? null : null;
    },
    [routeLookup]
  );

  const runningMap = useMemo(() => {
    const m = new Map<number, RunningSessionView>();
    for (const r of bootstrap?.running ?? []) m.set(r.profileId, r);
    return m;
  }, [bootstrap?.running]);

  const hiddenCols = useMemo(() => new Set(prefs?.hiddenColumns ?? []), [prefs?.hiddenColumns]);
  const colWidths = useMemo(
    () => ({ ...DEFAULT_COL_WIDTHS, ...(prefs?.columnWidths ?? {}), ...localWidths }),
    [localWidths, prefs?.columnWidths]
  );

  const handleGuideChange = useCallback((clientX: number | null) => {
    if (clientX === null || !tableWrapRef.current) {
      setGuideLeft(null);
      return;
    }
    const rect = tableWrapRef.current.getBoundingClientRect();
    setGuideLeft(Math.max(0, Math.min(rect.width, clientX - rect.left)));
  }, []);

  const handleColResize = useCallback(
    (key: string, nextWidth: number, commit: boolean) => {
      setLocalWidths((prev) => ({ ...prev, [key]: nextWidth }));
      if (widthSaveTimer.current) {
        window.clearTimeout(widthSaveTimer.current);
        widthSaveTimer.current = null;
      }
      const nextPersisted = { ...(prefs?.columnWidths ?? {}), ...localWidths, [key]: nextWidth };
      if (commit) {
        void savePreferences({ columnWidths: nextPersisted });
      } else {
        widthSaveTimer.current = window.setTimeout(() => {
          void savePreferences({ columnWidths: nextPersisted });
        }, 320);
      }
    },
    [localWidths, prefs?.columnWidths, savePreferences]
  );

  const handleColReset = useCallback(
    (key: string) => {
      window.clearTimeout(widthSaveTimer.current ?? undefined);
      widthSaveTimer.current = null;
      const defW = DEFAULT_COL_WIDTHS[key];
      if (!defW) return;
      setLocalWidths((prev) => {
        const next = { ...prev };
        delete next[key];
        return next;
      });
      const nextPersisted = { ...(prefs?.columnWidths ?? {}) };
      delete nextPersisted[key];
      void savePreferences({ columnWidths: nextPersisted });
      toast.info('已恢复该列默认宽度');
    },
    [prefs?.columnWidths, savePreferences, widthSaveTimer]
  );

  const todayStartSec = useMemo(() => {
    const d = new Date();
    d.setHours(0, 0, 0, 0);
    return Math.floor(d.getTime() / 1000);
  }, []);

  const prevTagsRef = useRef<{ key: string; list: string[] }>({ key: '', list: [] });
  const { counts, qfCounts, allTagOptions } = useMemo(() => {
    let all = 0;
    let favorite = 0;
    let running = 0;
    let trash = 0;
    let direct = 0;
    let proxyErr = 0;
    let today = 0;
    const tagSet = new Set<string>(Object.keys(prefs?.tags ?? {}));
    for (const p of profiles) {
      for (const t of p.config.tags) tagSet.add(t);
      if (p.trashed > 0) {
        trash += 1;
        continue;
      }
      if (p.archived) continue;
      all += 1;
      if (p.favorite) favorite += 1;
      if (runningMap.has(p.id)) running += 1;
      if (!p.proxyDisplay) {
        direct += 1;
      } else if (lookupRoute(p)?.lastError) {
        proxyErr += 1;
      }
      if (p.lastUsed >= todayStartSec) today += 1;
    }
    const arr = Array.from(tagSet);
    const key = arr.join('\u0001');
    let stableTags = prevTagsRef.current.list;
    if (key !== prevTagsRef.current.key) {
      prevTagsRef.current = { key, list: arr };
      stableTags = arr;
    }
    return {
      counts: { all, favorite, running, trash },
      qfCounts: { running, direct, proxy_err: proxyErr, today, favorite },
      allTagOptions: stableTags,
    };
  }, [lookupRoute, prefs?.tags, profiles, runningMap, todayStartSec]);

  const sorted = useMemo(() => {
    if (profiles.length <= 1 || sortField === 'default') return profiles;
    const mul = sortDir === 'asc' ? 1 : -1;
    const perf = getPerfCounters();
    perf.sortRuns = (perf.sortRuns ?? 0) + 1;
    return [...profiles].sort((a, b) => {
      if (sortField === 'id') return (a.id - b.id) * mul;
      if (sortField === 'lastUsed') return (a.lastUsed - b.lastUsed) * mul;
      if (sortField === 'created') return (a.created - b.created) * mul;
      const na = a.config.name;
      const nb = b.config.name;
      return (na < nb ? -1 : na > nb ? 1 : a.id - b.id) * mul;
    });
  }, [profiles, sortField, sortDir]);

  // Keep lifecycle and probe updates out of the filter pass unless they can
  // change membership or order. Pinning is a stable partition, not a re-sort.
  const live = statusTab === 'running' || quickFilter === 'running' || pinRunning ? runningMap : null;
  const failedRoute = quickFilter === 'proxy_err' ? lookupRoute : null;
  const filteredProfiles = useMemo(() => {
    const q = search.trim().toLowerCase();
    const matches = sorted.filter((p) => {
      if (statusTab === 'trash') {
        if (p.trashed === 0) return false;
      } else {
        if (p.trashed > 0 || p.archived) return false;
        if (statusTab === 'favorite' && !p.favorite) return false;
        if ((statusTab === 'running' || quickFilter === 'running') && !live?.has(p.id)) return false;
        if (quickFilter === 'direct' && Boolean(p.proxyDisplay)) return false;
        if (failedRoute && !failedRoute(p)?.lastError) return false;
        if (quickFilter === 'today' && p.lastUsed < todayStartSec) return false;
        if (quickFilter === 'favorite' && !p.favorite) return false;
      }
      if (activeProjectFilter !== null) {
        if ((p.config.group || '') !== activeProjectFilter) return false;
      }
      if (tagFilter && !p.config.tags.includes(tagFilter)) return false;
      if (kernelFilter && p.config.runtime !== kernelFilter) return false;
      if (colorFilter !== null && p.color !== colorFilter) return false;
      if (q && !getProfileSearchBlob(p).includes(q)) return false;
      return true;
    });
    if (!pinRunning || !live?.size || statusTab === 'trash') return matches;
    const pinned: ProfileView[] = [], others: ProfileView[] = [];
    for (const p of matches) (live.has(p.id) ? pinned : others).push(p);
    return pinned.concat(others);
  }, [
    sorted,
    activeProjectFilter,
    colorFilter,
    kernelFilter,
    failedRoute,
    pinRunning,
    quickFilter,
    live,
    search,
    statusTab,
    tagFilter,
    todayStartSec,
  ]);

  const pageSize = prefs?.perPage || 20;
  const maxPage = Math.max(1, Math.ceil(filteredProfiles.length / pageSize));
  const safePage = Math.min(currentPage, maxPage);
  const pagedProfiles = useMemo(
    () =>
      virtualAllMode
        ? filteredProfiles
        : filteredProfiles.slice((safePage - 1) * pageSize, safePage * pageSize),
    [filteredProfiles, pageSize, safePage, virtualAllMode]
  );

  const virtualRowHeight = prefs?.compact ? 44 : 54;
  const selectedIdSet = useMemo(() => new Set(selectedProfileIds), [selectedProfileIds]);

  const handleVirtualSelectAll = useCallback(
    (checked: boolean) => {
      setSelectedProfileIds(checked ? filteredProfiles.map((p) => p.id) : []);
    },
    [filteredProfiles, setSelectedProfileIds]
  );

  const handleExitVirtualMode = useCallback(() => {
    void savePreferences({ perPage: 20 });
  }, [savePreferences]);

  const hasSelection = selectedIdSet.size > 0;
  const profileById = useMemo(() => hasSelection ? new Map(profiles.map((p) => [p.id, p])) : null,
    [profiles, hasSelection]);
  const selectedBoundRouteIds = useMemo(() => {
    if (!profileById) return [];
    const ids = new Set<string>();
    for (const id of selectedIdSet) {
      const p = profileById.get(id);
      if (!p) continue;
      const r = lookupRoute(p);
      if (r) ids.add(r.id);
    }
    return Array.from(ids);
  }, [lookupRoute, profileById, selectedIdSet]);

  const hasActiveFilters = Boolean(
    search.trim() ||
      activeProjectFilter !== null ||
      tagFilter ||
      kernelFilter ||
      colorFilter !== null ||
      quickFilter ||
      statusTab !== 'all'
  );

  const resetAllFilters = useCallback(() => {
    setStatusTab('all');
    setSearch('');
    setActiveProjectFilter(null);
    setTagFilter('');
    setKernelFilter('');
    setColorFilter(null);
    setQuickFilter('');
    setCurrentPage(1);
  }, [setActiveProjectFilter]);

  const tagSelectOptions = useMemo(
    () => allTagOptions.map((t) => ({ value: t, label: t })),
    [allTagOptions]
  );

  const projectSelectOptions = useMemo(
    () =>
      (bootstrap?.projects ?? []).map((pr) => ({
        value: pr.name || '__default__',
        label: `${pr.favorite ? '★ ' : ''}${pr.label} (${pr.count})`,
      })),
    [bootstrap?.projects]
  );

  const handleSaveFilterView = async () => {
    const name = filterNameInput.trim();
    if (!name) {
      toast.warning('请输入筛选视图名称');
      return;
    }
    const fields: Record<string, string> = {};
    if (statusTab !== 'all') fields.status = statusTab;
    if (search.trim()) fields.search = search.trim();
    if (activeProjectFilter !== null) fields.project = activeProjectFilter;
    if (tagFilter) fields.tag = tagFilter;
    if (kernelFilter) fields.kernel = kernelFilter;
    if (colorFilter !== null) fields.color = String(colorFilter);
    if (quickFilter) fields.quickFilter = quickFilter;
    if (sortField !== 'default') {
      fields.sortField = sortField;
      fields.sortDir = sortDir;
    }
    const next: SavedFilter[] = [...savedFilters.filter((f) => f.name !== name), { name, fields }];
    setLocalSavedViews(next);
    writeLocalSavedViews(next);
    await savePreferences({ filters: next });
    setFilterNameInput('');
    setSaveFilterOpen(false);
    toast.success(`已保存筛选视图「${name}」`);
  };

  const handleApplySavedFilter = (f: SavedFilter) => {
    setStatusTab((f.fields.status as StatusTab) || 'all');
    setSearch(f.fields.search || '');
    setActiveProjectFilter(f.fields.project !== undefined ? f.fields.project : null);
    setTagFilter(f.fields.tag || '');
    setKernelFilter(f.fields.kernel || '');
    setColorFilter(f.fields.color !== undefined ? Number(f.fields.color) : null);
    setQuickFilter(
      (f.fields.quickFilter as '' | 'running' | 'direct' | 'proxy_err' | 'today' | 'favorite') || ''
    );
    const sf = f.fields.sortField as SortField | undefined;
    const sd: SortDir = f.fields.sortDir === 'desc' ? 'desc' : 'asc';
    if (sf && ['default', 'id', 'name', 'lastUsed', 'created'].includes(sf)) {
      updateSort({ field: sf, dir: sd });
    } else {
      updateSort({ field: 'default', dir: 'asc' });
    }
    setCurrentPage(1);
    toast.info(`已切换至筛选视图「${f.name}」`);
  };

  const handleDeleteSavedFilter = async (name: string) => {
    const next = savedFilters.filter((f) => f.name !== name);
    setLocalSavedViews(next);
    writeLocalSavedViews(next);
    await savePreferences({ filters: next });
  };

  const isSavedFilterActive = (f: SavedFilter): boolean => {
    const statusMatch = (f.fields.status || 'all') === statusTab;
    const searchMatch = (f.fields.search || '') === search.trim();
    const projMatch =
      (f.fields.project !== undefined ? f.fields.project : null) === activeProjectFilter;
    const tagMatch = (f.fields.tag || '') === tagFilter;
    const kernelMatch = (f.fields.kernel || '') === kernelFilter;
    const colorMatch = (f.fields.color !== undefined ? Number(f.fields.color) : null) === colorFilter;
    const qfMatch = (f.fields.quickFilter || '') === quickFilter;
    const wantSortField = (f.fields.sortField as SortField | undefined) || 'default';
    const wantSortDir: SortDir = f.fields.sortDir === 'desc' ? 'desc' : 'asc';
    const sortMatch =
      wantSortField === 'default'
        ? sortField === 'default'
        : sortField === wantSortField && sortDir === wantSortDir;
    return (
      statusMatch &&
      searchMatch &&
      projMatch &&
      tagMatch &&
      kernelMatch &&
      colorMatch &&
      qfMatch &&
      sortMatch
    );
  };

  const handleQuickCreate = () => {
    openQuickCreate();
  };

  const toggleViewMode = () => {
    setViewMode((prev) => {
      const next: TableViewMode = prev === 'detailed' ? 'compact' : 'detailed';
      try {
        localStorage.setItem(VIEW_MODE_STORAGE_KEY, next);
      } catch {
        // ignore
      }
      return next;
    });
  };

  const togglePinRunning = () => {
    setPinRunning((prev) => {
      const next = !prev;
      try {
        localStorage.setItem(PIN_RUNNING_STORAGE_KEY, next ? '1' : '0');
      } catch {
        // ignore
      }
      return next;
    });
  };

  return {
    profiles,
    routes,
    prefs,
    savedFilters,
    virtualAllMode,
    lookupRoute,
    runningMap,
    hiddenCols,
    colWidths,
    handleGuideChange,
    handleColResize,
    handleColReset,
    counts,
    qfCounts,
    allTagOptions,
    filteredProfiles,
    pageSize,
    maxPage,
    safePage,
    pagedProfiles,
    virtualRowHeight,
    selectedIdSet,
    handleVirtualSelectAll,
    handleExitVirtualMode,
    selectedBoundRouteIds,
    hasActiveFilters,
    resetAllFilters,
    tagSelectOptions,
    projectSelectOptions,
    handleSaveFilterView,
    handleApplySavedFilter,
    handleDeleteSavedFilter,
    isSavedFilterActive,
    handleQuickCreate,
    toggleViewMode,
    togglePinRunning,
  };
}
