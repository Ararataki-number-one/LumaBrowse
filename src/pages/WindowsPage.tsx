import React, {
  Suspense,
  lazy,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import {
  Alert,
  App as AntApp,
  Button,
  Checkbox,
  Divider,
  Dropdown,
  Input,
  Modal,
  Popover,
  Select,
  Space,
  Switch,
  Table,
  Tabs,
  Tag,
  Tooltip,
  type MenuProps,
  type TableColumnsType,
} from 'antd';
import {
  Activity,
  ArrowDownUp,
  ArrowRightLeft,
  Bookmark,
  Check,
  Columns3,
  Copy,
  CopyPlus,
  Download,
  Edit3,
  GitCompareArrows,
  Globe,
  GripVertical,
  Info,
  Layers,
  LayoutGrid,
  MoreVertical,
  Play,
  Plus,
  RefreshCw,
  RotateCcw,
  Search,
  SlidersHorizontal,
  Square,
  Star,
  Tag as TagIcon,
  Trash2,
  X,
  Zap,
} from 'lucide-react';
import { api, isTauriRuntime } from '../api/client';
import type {
  LayoutMode,
  ProfileView,
  RouteView,
  RunningSessionView,
  SavedFilter,
} from '../api/types';
import { useAppStore } from '../store/useAppStore';
import { useBatchTaskStore } from '../store/useBatchTaskStore';
import {
  PROFILE_COLOR_DOTS,
  TAG_PALETTE,
  formatProfileCode,
  formatShortTime,
  formatTimestamp,
  getProfileColorDot,
  inferCountryCode,
} from '../theme/tokens';
import { EnvChainBadge } from '../components/BrandLogo';
import { LumaEmptyState } from '../components/LumaEmptyState';
import {
  LiveKernelTrafficCell,
  MemoActionCell,
  getPerfCounters,
} from '../components/WindowsCells';
import type { VirtualTableHandle } from '../components/VirtualWindowsTable';
import { isEditableElement } from '../utils/shortcuts';

const VirtualWindowsTable = lazy(() =>
  import('../components/VirtualWindowsTable').then((m) => ({ default: m.VirtualWindowsTable }))
);
const FingerprintCompareModal = lazy(() =>
  import('../components/FingerprintCompareModal').then((m) => ({
    default: m.FingerprintCompareModal,
  }))
);

const BatchCloneModal = lazy(() =>
  import('../components/BatchCloneModal').then((m) => ({ default: m.BatchCloneModal }))
);
const BulkBookmarksModal = lazy(() =>
  import('../components/BulkBookmarksModal').then((m) => ({ default: m.BulkBookmarksModal }))
);
const CookieTransferModal = lazy(() =>
  import('../components/CookieTransferModal').then((m) => ({ default: m.CookieTransferModal }))
);
const AssignProxyModal = lazy(() =>
  import('../components/WindowsBatchModals').then((m) => ({ default: m.AssignProxyModal }))
);
const BatchEditModal = lazy(() =>
  import('../components/WindowsBatchModals').then((m) => ({ default: m.BatchEditModal }))
);

function formatFreedBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

// Per-object WeakMap search blob cache: 503/504 profiles hit cache in O(1) on single-row optimistic updates
const PROFILE_SEARCH_BLOB_CACHE = new WeakMap<ProfileView, string>();

function getProfileSearchBlob(p: ProfileView): string {
  let cached = PROFILE_SEARCH_BLOB_CACHE.get(p);
  if (cached === undefined) {
    cached = [
      formatProfileCode(p.id),
      p.config.name,
      p.config.note,
      p.config.group || '默认项目',
      p.proxyDisplay,
      ...p.config.tags,
    ]
      .join(' ')
      .toLowerCase();
    PROFILE_SEARCH_BLOB_CACHE.set(p, cached);
  }
  return cached;
}

function extractDisplayHostPort(display: string): string {
  if (!display) return '';
  const dotIdx = display.indexOf('·');
  const rest = dotIdx >= 0 ? display.slice(dotIdx + 1).trim() : display.trim();
  const spIdx = rest.indexOf(' ');
  return (spIdx >= 0 ? rest.slice(0, spIdx) : rest).toLowerCase();
}

type SortField = 'default' | 'id' | 'name' | 'lastUsed' | 'created';
type SortDir = 'asc' | 'desc';

const SORT_STORAGE_KEY = 'luma_windows_sort_v1';
const SAVED_VIEWS_STORAGE_KEY = 'luma_saved_views_v1';
const SORT_LABELS: Record<SortField, string> = {
  default: '默认拖拽序',
  id: '编号',
  name: '窗口名称',
  lastUsed: '最后打开',
  created: '创建时间',
};

function loadLocalSavedViews(): SavedFilter[] {
  try {
    const raw = localStorage.getItem(SAVED_VIEWS_STORAGE_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed)
      ? parsed.filter((x) => x && typeof x.name === 'string' && x.fields && typeof x.fields === 'object')
      : [];
  } catch {
    return [];
  }
}

function writeLocalSavedViews(views: SavedFilter[]) {
  try {
    localStorage.setItem(SAVED_VIEWS_STORAGE_KEY, JSON.stringify(views));
  } catch {
    // ignore storage quota
  }
}

function loadInitialSort(): { field: SortField; dir: SortDir } {
  try {
    const raw = localStorage.getItem(SORT_STORAGE_KEY);
    if (!raw) return { field: 'default', dir: 'asc' };
    const parsed = JSON.parse(raw) as { field?: string; dir?: string };
    const validFields: SortField[] = ['default', 'id', 'name', 'lastUsed', 'created'];
    const field = validFields.includes(parsed.field as SortField)
      ? (parsed.field as SortField)
      : 'default';
    const dir: SortDir = parsed.dir === 'desc' ? 'desc' : 'asc';
    return { field, dir };
  } catch {
    return { field: 'default', dir: 'asc' };
  }
}

type StatusTab = 'all' | 'favorite' | 'running' | 'trash';

const DEFAULT_COL_WIDTHS: Record<string, number> = {
  code: 166,
  name: 156,
  action: 108,
  kernel: 148,
  note: 94,
  tags: 118,
  project: 86,
  lastUsed: 84,
  other: 92,
};

const KERNEL_SELECT_OPTIONS = [
  { value: 'chromium', label: 'Chromium' },
  { value: 'camoucat', label: 'Camoucat' },
];

const COLOR_SELECT_OPTIONS = PROFILE_COLOR_DOTS.filter((c) => c.id > 0).map((c) => ({
  value: c.id,
  label: (
    <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
      <span className="luma-color-dot" style={{ background: c.hex }} />
      <span>{c.label}</span>
    </span>
  ),
}));

function estimateTagPillWidth(tag: string): number {
  let w = 14; // horizontal padding (5px * 2) + slight buffer
  for (const ch of tag) {
    w += ch.charCodeAt(0) > 255 ? 11.5 : 6.8;
  }
  return Math.ceil(w);
}

function fitVisibleTags(tags: string[], colWidth: number): { visible: string[]; extra: number } {
  if (tags.length === 0) return { visible: [], extra: 0 };
  const avail = Math.max(48, colWidth - 20);
  const visible: string[] = [];
  let used = 0;
  for (let i = 0; i < tags.length; i++) {
    const pillW = Math.min(estimateTagPillWidth(tags[i]), avail);
    const gap = visible.length > 0 ? 4 : 0;
    const remainingAfter = tags.length - (i + 1);
    const reserveExtra = remainingAfter > 0 ? 30 : 0;
    if (visible.length === 0 || used + gap + pillW + reserveExtra <= avail) {
      visible.push(tags[i]);
      used += gap + pillW;
    } else {
      break;
    }
  }
  return { visible, extra: tags.length - visible.length };
}

interface ResizableThProps extends React.ThHTMLAttributes<HTMLTableCellElement> {
  colKey?: string;
  width?: number;
  onColResize?: (key: string, width: number, commit: boolean) => void;
  onColReset?: (key: string) => void;
  onGuideChange?: (clientX: number | null) => void;
}

const ResizableHeaderCell: React.FC<ResizableThProps> = ({
  colKey,
  width,
  onColResize,
  onColReset,
  onGuideChange,
  children,
  ...rest
}) => {
  const startX = useRef(0);
  const startW = useRef(0);
  const [dragging, setDragging] = useState(false);

  if (!colKey || !width || !onColResize) {
    return <th {...rest}>{children}</th>;
  }

  const onMouseDown = (e: React.MouseEvent) => {
    e.preventDefault();
    e.stopPropagation();
    startX.current = e.clientX;
    startW.current = width;
    let latestW = width;
    setDragging(true);
    onGuideChange?.(e.clientX);
    document.body.style.cursor = 'col-resize';

    const onMove = (ev: MouseEvent) => {
      latestW = Math.round(Math.max(84, Math.min(480, startW.current + (ev.clientX - startX.current))));
      onColResize(colKey, latestW, false);
      onGuideChange?.(ev.clientX);
    };
    const onUp = () => {
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
      document.body.style.cursor = '';
      setDragging(false);
      onGuideChange?.(null);
      if (latestW !== startW.current) {
        onColResize(colKey, latestW, true);
      }
    };
    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
  };

  return (
    <th
      {...rest}
      data-col-key={colKey}
      className={`${rest.className || ''} luma-resizable-th`}
    >
      {children}
      <span
        className={`luma-col-resize-handle${dragging ? ' dragging' : ''}`}
        data-testid={`col-resize-${colKey}`}
        title="拖拽调整列宽，双击恢复默认宽度"
        onMouseDown={onMouseDown}
        onDoubleClick={(e) => {
          e.preventDefault();
          e.stopPropagation();
          onColReset?.(colKey);
        }}
        role="separator"
        aria-orientation="vertical"
      />
    </th>
  );
};

interface ContextMenuState {
  profile: ProfileView;
  x: number;
  y: number;
}

interface ContextActionItem {
  key: string;
  label: string;
  icon: React.ReactNode;
  danger?: boolean;
  dividerBefore?: boolean;
  run: () => void | Promise<void>;
}

export const WindowsPage: React.FC = () => {
  getPerfCounters().tableRenders += 1;
  const { message, modal } = AntApp.useApp();
  const {
    bootstrap,
    resolvedDark,
    selectedProfileIds,
    activeProjectFilter,
    setSelectedProfileIds,
    setInspectorProfileId,
    openCreateProfile,
    openEditProfile,
    setActiveProjectFilter,
    savePreferences,
    refreshState,
    optimisticInlineUpdate,
    optimisticReorderProfiles,
    optimisticTrashProfiles,
    optimisticRestoreProfiles,
  } = useAppStore();

  const [statusTab, setStatusTab] = useState<StatusTab>('all');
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
      // ignore storage quota
    }
  }, []);

  const toggleColumnSort = useCallback(
    (field: Exclude<SortField, 'default'>) => {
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
    },
    []
  );

  // Color dot inline popover & row drag-and-drop reordering
  const [colorPopoverId, setColorPopoverId] = useState<number | null>(null);
  const [draggingProfileId, setDraggingProfileId] = useState<number | null>(null);
  const [dragOverProfileId, setDragOverProfileId] = useState<number | null>(null);
  const [focusedProfileId, setFocusedProfileId] = useState<number | null>(null);
  const [bulkProbeBusy, setBulkProbeBusy] = useState(false);

  // Saved filters popover & localStorage mirror
  const [saveFilterOpen, setSaveFilterOpen] = useState(false);
  const [filterNameInput, setFilterNameInput] = useState('');
  const [localSavedViews, setLocalSavedViews] = useState<SavedFilter[]>(loadLocalSavedViews);

  // Inline editing state
  const [editingNameId, setEditingNameId] = useState<number | null>(null);
  const [editingNameVal, setEditingNameVal] = useState('');
  const [editingNoteId, setEditingNoteId] = useState<number | null>(null);
  const [editingNoteVal, setEditingNoteVal] = useState('');
  const [tagPopoverId, setTagPopoverId] = useState<number | null>(null);
  const [newTagInput, setNewTagInput] = useState('');

  // Inline `+` Quick Proxy / Hot-Swap Popover
  const [quickProxyId, setQuickProxyId] = useState<number | null>(null);
  const [quickProxyRouteId, setQuickProxyRouteId] = useState<string>('');
  const [quickProxyCustom, setQuickProxyCustom] = useState<string>('');
  const [quickProxySyncGeo, setQuickProxySyncGeo] = useState<boolean>(true);
  const [quickProxyBusy, setQuickProxyBusy] = useState<boolean>(false);

  // Right-click Context Menu
  const [ctxMenu, setCtxMenu] = useState<ContextMenuState | null>(null);
  const [ctxActiveIdx, setCtxActiveIdx] = useState<number>(0);

  // Batch / Modal Proxy Assign & Batch Edit (lazy-loaded in WindowsBatchModals)
  const [proxyModalIds, setProxyModalIds] = useState<number[] | null>(null);
  const [selectedRouteIds, setSelectedRouteIds] = useState<string[]>([]);
  const [batchModalOpen, setBatchModalOpen] = useState(false);

  // v2.8.0: Batch Clone, Bulk Bookmarks, Empty Trash, v2.14.0 Cookie Transfer & v2.15.0 FP Compare
  const [batchCloneSource, setBatchCloneSource] = useState<ProfileView | null>(null);
  const [cookieTransferProfile, setCookieTransferProfile] = useState<ProfileView | null>(null);
  const [comparePair, setComparePair] = useState<[number, number] | null>(null);
  const [bulkBookmarksOpen, setBulkBookmarksOpen] = useState(false);
  const [emptyTrashOpen, setEmptyTrashOpen] = useState(false);
  const [emptyTrashBusy, setEmptyTrashBusy] = useState(false);

  // Column widths, container width observer & vertical drag guide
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

  // Strict O(1) route lookup index (eliminates O(1000 * 300) scans at enterprise scale)
  const routeLookup = useMemo(() => {
    const byDisplay = new Map<string, RouteView>();
    const byHostPort = new Map<string, RouteView>();
    for (const r of routes) {
      if (r.addressDisplay) byDisplay.set(r.addressDisplay, r);
      if (r.hostPort) byHostPort.set(r.hostPort.toLowerCase(), r);
    }
    return { byDisplay, byHostPort };
  }, [routes]);

  const lookupRoute = useCallback(
    (p: ProfileView): RouteView | null => {
      if (!p.proxyDisplay) return null;
      const exact = routeLookup.byDisplay.get(p.proxyDisplay);
      if (exact) return exact;
      const hp = extractDisplayHostPort(p.proxyDisplay);
      return hp ? (routeLookup.byHostPort.get(hp) ?? null) : null;
    },
    [routeLookup]
  );

  const runningMap = useMemo(() => {
    const m = new Map<number, RunningSessionView>();
    for (const r of bootstrap?.running ?? []) {
      m.set(r.profileId, r);
    }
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
      message.info('已恢复该列默认宽度');
    },
    [message, prefs?.columnWidths, savePreferences]
  );

  const todayStartSec = useMemo(() => {
    const d = new Date();
    d.setHours(0, 0, 0, 0);
    return Math.floor(d.getTime() / 1000);
  }, []);

  // Single-pass O(N) aggregation for status tabs, quick-filter counts & stable tag options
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

  const filteredProfiles = useMemo(() => {
    const q = search.trim().toLowerCase();
    const list = profiles.filter((p) => {
      if (statusTab === 'trash') {
        if (p.trashed === 0) return false;
      } else {
        if (p.trashed > 0 || p.archived) return false;
        if (statusTab === 'favorite' && !p.favorite) return false;
        if (statusTab === 'running' && !runningMap.has(p.id)) return false;
        if (quickFilter === 'running' && !runningMap.has(p.id)) return false;
        if (quickFilter === 'direct' && Boolean(p.proxyDisplay)) return false;
        if (quickFilter === 'proxy_err' && !lookupRoute(p)?.lastError) return false;
        if (quickFilter === 'today' && p.lastUsed < todayStartSec) return false;
        if (quickFilter === 'favorite' && !p.favorite) return false;
      }
      if (activeProjectFilter !== null) {
        if ((p.config.group || '') !== activeProjectFilter) return false;
      }
      if (tagFilter && !p.config.tags.includes(tagFilter)) return false;
      if (kernelFilter && p.config.runtime !== kernelFilter) return false;
      if (colorFilter !== null && p.color !== colorFilter) return false;
      if (q) {
        if (!getProfileSearchBlob(p).includes(q)) return false;
      }
      return true;
    });
    if (sortField === 'default' || list.length <= 1) return list;
    const mul = sortDir === 'asc' ? 1 : -1;
    return [...list].sort((a, b) => {
      if (sortField === 'id') return (a.id - b.id) * mul;
      if (sortField === 'lastUsed') return (a.lastUsed - b.lastUsed) * mul;
      if (sortField === 'created') return (a.created - b.created) * mul;
      const na = a.config.name;
      const nb = b.config.name;
      return (na < nb ? -1 : na > nb ? 1 : a.id - b.id) * mul;
    });
  }, [
    activeProjectFilter,
    colorFilter,
    kernelFilter,
    lookupRoute,
    profiles,
    quickFilter,
    runningMap,
    search,
    sortDir,
    sortField,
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

  const virtualRowHeight = prefs?.compact ? 46 : 58;

  const handleVirtualSelectAll = useCallback(
    (checked: boolean) => {
      setSelectedProfileIds(checked ? filteredProfiles.map((p) => p.id) : []);
    },
    [filteredProfiles, setSelectedProfileIds]
  );

  const handleExitVirtualMode = useCallback(() => {
    void savePreferences({ perPage: 20 });
  }, [savePreferences]);

  const selectedIdSet = useMemo(() => new Set(selectedProfileIds), [selectedProfileIds]);

  const selectedBoundRouteIds = useMemo(() => {
    if (selectedProfileIds.length === 0) return [];
    const ids = new Set<string>();
    for (const p of profiles) {
      if (!selectedIdSet.has(p.id)) continue;
      const r = lookupRoute(p);
      if (r) ids.add(r.id);
    }
    return Array.from(ids);
  }, [lookupRoute, profiles, selectedIdSet, selectedProfileIds.length]);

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
        value: pr.name,
        label: `${pr.favorite ? '★ ' : ''}${pr.label} (${pr.count})`,
      })),
    [bootstrap?.projects]
  );

  const statusTabItems = useMemo(
    () => [
      { key: 'all', label: `全部窗口 (${counts.all})` },
      { key: 'favorite', label: `收藏 (${counts.favorite})` },
      { key: 'running', label: `已打开 (${counts.running})` },
      { key: 'trash', label: `回收站 (${counts.trash})` },
    ],
    [counts.all, counts.favorite, counts.running, counts.trash]
  );

  const handleSaveFilterView = async () => {
    const name = filterNameInput.trim();
    if (!name) {
      message.warning('请输入筛选视图名称');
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
    const next: SavedFilter[] = [
      ...savedFilters.filter((f) => f.name !== name),
      { name, fields },
    ];
    setLocalSavedViews(next);
    writeLocalSavedViews(next);
    await savePreferences({ filters: next });
    setFilterNameInput('');
    setSaveFilterOpen(false);
    message.success(`已保存筛选视图「${name}」`);
  };

  const handleApplySavedFilter = (f: SavedFilter) => {
    setStatusTab((f.fields.status as StatusTab) || 'all');
    setSearch(f.fields.search || '');
    setActiveProjectFilter(f.fields.project !== undefined ? f.fields.project : null);
    setTagFilter(f.fields.tag || '');
    setKernelFilter(f.fields.kernel || '');
    setColorFilter(f.fields.color !== undefined ? Number(f.fields.color) : null);
    setQuickFilter(
      (f.fields.quickFilter as '' | 'running' | 'direct' | 'proxy_err' | 'today' | 'favorite') ||
        ''
    );
    const sf = f.fields.sortField as SortField | undefined;
    const sd: SortDir = f.fields.sortDir === 'desc' ? 'desc' : 'asc';
    if (sf && ['default', 'id', 'name', 'lastUsed', 'created'].includes(sf)) {
      updateSort({ field: sf, dir: sd });
    } else {
      updateSort({ field: 'default', dir: 'asc' });
    }
    setCurrentPage(1);
    message.info(`已切换至筛选视图「${f.name}」`);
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
    const colorMatch =
      (f.fields.color !== undefined ? Number(f.fields.color) : null) === colorFilter;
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

  const handleQuickCreate = async () => {
    if (!prefs) return;
    try {
      const fp = await api.generateFingerprint('windows');
      const nextIndex = profiles.length + 1;
      const cfg = {
        ...prefs.quick,
        name: `快捷环境 ${String(nextIndex).padStart(2, '0')}`,
        runtime: prefs.defaultEngine || 'chromium',
        fingerprint: fp,
      };
      await api.saveProfile(0, cfg, 1);
      await refreshState();
      message.success(`已快速创建「${cfg.name}」`);
    } catch (e) {
      message.error(String(e));
    }
  };

  const handleOpenOrFocus = useCallback(
    async (p: ProfileView) => {
      try {
        if (runningMap.has(p.id)) {
          await api.focusProfile(p.id);
          message.success(`已前置定位窗口「${p.config.name}」`);
        } else {
          await api.openProfile(p.id);
          message.success(`正在启动独立内核窗口「${p.config.name}」`);
        }
      } catch (e) {
        message.error(String(e));
      }
    },
    [message, runningMap]
  );

  const handleCloseProfile = useCallback(
    async (p: ProfileView) => {
      await api.closeProfile(p.id);
      message.success(`已关闭 ${p.config.name}`);
    },
    [message]
  );

  const handleRestoreSingleProfile = useCallback(
    async (p: ProfileView) => {
      try {
        await optimisticRestoreProfiles([p.id]);
        message.success(`已恢复窗口「${p.config.name}」`);
      } catch (e) {
        message.error(String(e));
      }
    },
    [message, optimisticRestoreProfiles]
  );

  const handleInspectTab = useCallback(
    (profileId: number, tab: string) => {
      setInspectorProfileId(profileId, tab);
    },
    [setInspectorProfileId]
  );

  const handleSaveInlineName = async (p: ProfileView) => {
    const trimmed = editingNameVal.trim();
    setEditingNameId(null);
    if (trimmed === p.config.name) return;
    try {
      await optimisticInlineUpdate({ id: p.id, name: trimmed });
      message.success('已更新窗口名称');
    } catch (e) {
      message.error(String(e));
    }
  };

  const handleSaveInlineNote = async (p: ProfileView) => {
    const trimmed = editingNoteVal.trim();
    setEditingNoteId(null);
    if (trimmed === p.config.note) return;
    try {
      await optimisticInlineUpdate({ id: p.id, note: trimmed });
      message.success('已更新备注');
    } catch (e) {
      message.error(String(e));
    }
  };

  const handleToggleProfileTag = async (p: ProfileView, tag: string) => {
    const exists = p.config.tags.includes(tag);
    const nextTags = exists
      ? p.config.tags.filter((t) => t !== tag)
      : [...p.config.tags, tag];
    try {
      await optimisticInlineUpdate({ id: p.id, tags: nextTags });
    } catch (e) {
      message.error(String(e));
    }
  };

  const handleCreateInlineTag = async (p: ProfileView) => {
    const t = newTagInput.trim();
    if (!t) return;
    if (p.config.tags.includes(t)) {
      setNewTagInput('');
      return;
    }
    try {
      setNewTagInput('');
      await optimisticInlineUpdate({ id: p.id, tags: [...p.config.tags, t] });
      message.success(`已添加标签「${t}」`);
    } catch (e) {
      message.error(String(e));
    }
  };

  const handleToggleFavorite = useCallback(
    async (p: ProfileView) => {
      try {
        await optimisticInlineUpdate({ id: p.id, favorite: !p.favorite });
      } catch (e) {
        message.error(String(e));
      }
    },
    [message, optimisticInlineUpdate]
  );

  // Stable zero-dep virtual row selector (avoids invalidating React.memo on 1,000-row virtual selection)
  const handleToggleVirtualSelect = useCallback((id: number, checked: boolean) => {
    const cur = useAppStore.getState().selectedProfileIds;
    if (checked) {
      if (!cur.includes(id)) useAppStore.getState().setSelectedProfileIds([...cur, id]);
    } else {
      useAppStore.getState().setSelectedProfileIds(cur.filter((x) => x !== id));
    }
  }, []);

  const handleOpenProxyModalForProfile = useCallback(
    (p: ProfileView) => {
      const matched = lookupRoute(p);
      setProxyModalIds([p.id]);
      setSelectedRouteIds(matched ? [matched.id] : []);
    },
    [lookupRoute]
  );

  const handleOpenContextMenuAt = useCallback(
    (p: ProfileView, clientX: number, clientY: number) => {
      const menuW = 224;
      const menuH = statusTab === 'trash' ? 96 : runningMap.has(p.id) ? 540 : 480;
      const x = Math.max(12, Math.min(clientX, window.innerWidth - menuW - 12));
      const y = Math.max(12, Math.min(clientY, window.innerHeight - menuH - 12));
      setCtxActiveIdx(0);
      setCtxMenu({ profile: p, x, y });
    },
    [runningMap, statusTab]
  );

  const handleCopySanitized = useCallback(
    async (text: string, okMsg: string) => {
      try {
        if (isTauriRuntime()) {
          await api.copyToClipboard(text);
        } else if (navigator.clipboard) {
          await navigator.clipboard.writeText(text);
        }
        message.success(okMsg);
      } catch (e) {
        message.error(String(e));
      }
    },
    [message]
  );

  const handleSetProfileColor = useCallback(
    async (p: ProfileView, colorId: number) => {
      try {
        setColorPopoverId(null);
        await optimisticInlineUpdate({ id: p.id, color: colorId });
      } catch (e) {
        message.error(String(e));
      }
    },
    [message, optimisticInlineUpdate]
  );

  const handleReorderDrop = useCallback(
    async (sourceId: number, targetId: number) => {
      setDraggingProfileId(null);
      setDragOverProfileId(null);
      if (sourceId === targetId) return;
      const allIds = profiles.map((p) => p.id);
      const fromIdx = allIds.indexOf(sourceId);
      const toIdx = allIds.indexOf(targetId);
      if (fromIdx < 0 || toIdx < 0) return;
      const next = [...allIds];
      const [moved] = next.splice(fromIdx, 1);
      next.splice(toIdx, 0, moved);
      try {
        await optimisticReorderProfiles(next);
        message.success('已保存窗口自定义排序');
      } catch (e) {
        message.error(String(e));
      }
    },
    [message, optimisticReorderProfiles, profiles]
  );

  const handleQuickProxyApply = async (p: ProfileView, directMode = false) => {
    const isRunning = runningMap.has(p.id);
    setQuickProxyBusy(true);
    try {
      if (isRunning) {
        if (directMode) {
          await api.hotSwapProxy(p.id, '', false);
          message.success(`窗口「${p.config.name}」已零重启切换为直连网络`);
        } else if (quickProxyRouteId) {
          await api.hotSwapProxy(p.id, quickProxyRouteId, true);
          message.success(`窗口「${p.config.name}」已零重启热切代理线路`);
        } else if (quickProxyCustom.trim()) {
          await api.hotSwapProxy(p.id, quickProxyCustom.trim(), false);
          message.success(`窗口「${p.config.name}」已零重启热切自定义代理`);
        } else {
          message.warning('请选择线路或粘贴临时代理地址');
          return;
        }
      } else {
        if (directMode) {
          await api.saveProfile(p.id, { ...p.config, proxy: '' }, 1);
          message.success('已切换为直连网络');
        } else if (quickProxyRouteId) {
          await api.assignProxiesToProfiles([p.id], [quickProxyRouteId], false, quickProxySyncGeo);
          message.success('已绑定所选代理线路');
        } else if (quickProxyCustom.trim()) {
          await api.saveProfile(p.id, { ...p.config, proxy: quickProxyCustom.trim() }, 1);
          message.success('已更新代理地址');
        } else {
          message.warning('请选择线路或粘贴临时代理地址');
          return;
        }
      }
      setQuickProxyId(null);
      setQuickProxyCustom('');
      await refreshState();
    } catch (e) {
      message.error(String(e));
    } finally {
      setQuickProxyBusy(false);
    }
  };

  const handleExportProfileBackup = useCallback(
    async (p: ProfileView) => {
      if (!isTauriRuntime()) {
        message.info('桌面运行态下将导出 DPAPI 加密单窗口备份文件');
        return;
      }
      try {
        const { save } = await import('@tauri-apps/plugin-dialog');
        const dest = await save({
          title: `导出窗口「${p.config.name}」DPAPI 加密备份`,
          defaultPath: `${formatProfileCode(p.id).toLowerCase()}.lumabak.json`,
        });
        if (!dest) return;
        await api.exportProfileBackup(p.id, dest, true);
        message.success('已导出 DPAPI 加密单窗口备份');
      } catch (e) {
        message.error(String(e));
      }
    },
    [message]
  );

  const handleArrange = async (mode: LayoutMode) => {
    try {
      const n = await api.arrangeWindows(
        mode,
        selectedProfileIds.length > 0 ? selectedProfileIds : undefined
      );
      message.success(`已排列 ${n} 个运行窗口`);
    } catch (e) {
      message.error(String(e));
    }
  };

  const handleBatchOpen = async () => {
    const targets = selectedProfileIds.filter((id) => !runningMap.has(id));
    if (targets.length === 0) return;
    let cancelled = false;
    const taskId = `batch-open-${Date.now()}`;
    const batch = useBatchTaskStore.getState();
    batch.startTask({
      id: taskId,
      title: '批量启动窗口',
      total: targets.length,
      cancellable: true,
      detail: `准备启动 ${targets.length} 个独立内核`,
      onCancel: () => {
        cancelled = true;
      },
    });
    let ok = 0;
    let failed = 0;
    for (let i = 0; i < targets.length; i++) {
      if (cancelled) break;
      const id = targets[i];
      try {
        await api.openProfile(id);
        ok += 1;
      } catch (e) {
        failed += 1;
        message.error(`启动 #${id} 失败：${String(e)}`);
      }
      batch.updateTask(taskId, {
        done: i + 1,
        ok,
        failed,
        detail: `已处理 ${formatProfileCode(id)}`,
      });
    }
    batch.finishTask(taskId, {
      ok,
      failed,
      cancelled,
      detail: cancelled ? `已中止（成功 ${ok} 个）` : `全部启动完成`,
    });
    if (ok > 0) message.success(`已发起启动 ${ok} 个窗口`);
  };

  const handleBatchClose = async () => {
    const targets = selectedProfileIds.filter((id) => runningMap.has(id));
    if (targets.length === 0) return;
    const taskId = `batch-close-${Date.now()}`;
    const batch = useBatchTaskStore.getState();
    batch.startTask({
      id: taskId,
      title: '批量关闭窗口',
      total: targets.length,
      cancellable: false,
      detail: `安全释放 ${targets.length} 个浏览器进程`,
    });
    let ok = 0;
    let failed = 0;
    for (let i = 0; i < targets.length; i++) {
      const id = targets[i];
      try {
        await api.closeProfile(id);
        ok += 1;
      } catch {
        failed += 1;
      }
      batch.updateTask(taskId, { done: i + 1, ok, failed });
    }
    batch.finishTask(taskId, { ok, failed, detail: `已关闭 ${ok} 个窗口` });
    if (ok > 0) message.success(`已关闭 ${ok} 个运行窗口`);
  };

  const handleDeleteProfiles = useCallback(
    (ids: number[], permanent: boolean) => {
      modal.confirm({
        title: permanent ? `彻底删除 ${ids.length} 个窗口？` : `将 ${ids.length} 个窗口移入回收站？`,
        content: permanent
          ? '彻底删除会物理清除对应的独立浏览器会话目录与 Cookie 缓存，释放磁盘空间，操作不可恢复。'
          : '移入回收站后可随时一键恢复。',
        okText: permanent ? '彻底删除并释放空间' : '移入回收站',
        okButtonProps: { danger: true },
        onOk: async () => {
          try {
            if (permanent) {
              const res = await api.purgeTrashedProfiles(ids);
              setSelectedProfileIds(selectedProfileIds.filter((id) => !ids.includes(id)));
              await refreshState();
              message.success(
                `已彻底删除 ${res.purgedCount} 个窗口，释放 ${formatFreedBytes(res.freedBytes)} 本地磁盘空间`
              );
            } else {
              await optimisticTrashProfiles(ids);
              message.success('已移入回收站');
            }
          } catch (e) {
            message.error(String(e));
          }
        },
      });
    },
    [message, modal, optimisticTrashProfiles, refreshState, selectedProfileIds, setSelectedProfileIds]
  );

  const handlePurgeSingleProfile = useCallback(
    (p: ProfileView) => {
      handleDeleteProfiles([p.id], true);
    },
    [handleDeleteProfiles]
  );

  const handleEmptyTrashConfirm = async () => {
    setEmptyTrashBusy(true);
    try {
      const res = await api.purgeTrashedProfiles();
      setEmptyTrashOpen(false);
      setSelectedProfileIds([]);
      await refreshState();
      message.success(
        `已清空回收站（${res.purgedCount} 个窗口），释放 ${formatFreedBytes(res.freedBytes)} 本地磁盘空间`
      );
    } catch (e) {
      message.error(String(e));
    } finally {
      setEmptyTrashBusy(false);
    }
  };

  // Context menu action list builder
  const ctxActions = useMemo<ContextActionItem[]>(() => {
    if (!ctxMenu) return [];
    const p = ctxMenu.profile;
    const session = runningMap.get(p.id);
    const isRunning = Boolean(session);
    const matched = lookupRoute(p);
    if (statusTab === 'trash') {
      return [
        {
          key: 'restore',
          label: '恢复窗口',
          icon: <RotateCcw size={14} />,
          run: async () => {
            await optimisticRestoreProfiles([p.id]);
            message.success(`已恢复窗口「${p.config.name}」`);
          },
        },
        {
          key: 'purge',
          label: '彻底删除',
          danger: true,
          dividerBefore: true,
          icon: <Trash2 size={14} />,
          run: () => handleDeleteProfiles([p.id], true),
        },
      ];
    }
    const items: ContextActionItem[] = [
      {
        key: 'open',
        label: isRunning ? '前置聚焦该窗口' : '打开浏览器窗口',
        icon: <Play size={14} />,
        run: () => handleOpenOrFocus(p),
      },
    ];
    if (isRunning) {
      items.push({
        key: 'close',
        label: '关闭运行窗口',
        danger: true,
        icon: <Square size={13} />,
        run: async () => {
          await api.closeProfile(p.id);
          message.success(`已关闭 ${p.config.name}`);
        },
      });
    }
    items.push(
      {
        key: 'edit',
        label: '编辑完整指纹配置',
        dividerBefore: true,
        icon: <Edit3 size={14} />,
        run: () => openEditProfile(p.id),
      },
      {
        key: 'inspect',
        label: '查看实时详情 / 标签页',
        icon: <Info size={14} />,
        run: () => setInspectorProfileId(p.id, isRunning ? 'tabs' : 'overview'),
      },
      {
        key: 'proxy',
        label: isRunning ? '运行中零重启热切代理' : '快捷绑定 / 切换代理',
        icon: <Globe size={14} />,
        run: () => {
          setProxyModalIds([p.id]);
          setSelectedRouteIds(matched ? [matched.id] : []);
        },
      },
      {
        key: 'clone',
        label: '克隆为新窗口',
        icon: <Copy size={14} />,
        run: async () => {
          const cloned = await api.cloneProfile(p.id);
          await refreshState();
          message.success(`已克隆创建「${cloned.config.name}」`);
        },
      },
      {
        key: 'batch-clone',
        label: '批量衍生克隆...',
        icon: <CopyPlus size={14} />,
        run: () => setBatchCloneSource(p),
      },
      {
        key: 'copy-summary',
        label: '复制脱敏窗口摘要',
        dividerBefore: true,
        icon: <Copy size={14} />,
        run: () => {
          const proxyInfo = p.proxyDisplay
            ? `${p.proxyDisplay}${matched?.lastIp ? ` (${matched.countryCode || ''} ${matched.lastIp})` : ''}`
            : '直连网络';
          const summary = `${formatProfileCode(p.id)} | ${p.config.name} | ${p.config.fingerprint.os.toUpperCase()} Cr${p.config.fingerprint.browserVersion} | ${proxyInfo}`;
          return handleCopySanitized(summary, '已复制脱敏窗口摘要（不含任何凭据）');
        },
      }
    );
    if (p.proxyDisplay) {
      items.push({
        key: 'copy-proxy',
        label: '复制代理出口信息',
        icon: <Globe size={14} />,
        run: () => {
          const txt = matched?.lastIp
            ? `${p.proxyDisplay} · ${matched.lastIp}${matched.countryCode ? ` [${matched.countryCode}]` : ''}`
            : p.proxyDisplay;
          return handleCopySanitized(txt, '已复制脱敏代理出口信息');
        },
      });
    }
    if (session?.cdpPort) {
      items.push({
        key: 'copy-cdp',
        label: `复制 CDP 地址 (:${session.cdpPort})`,
        icon: <Zap size={14} />,
        run: () =>
          handleCopySanitized(
            `http://127.0.0.1:${session.cdpPort}`,
            `已复制 CDP 地址 http://127.0.0.1:${session.cdpPort}`
          ),
      });
    }
    items.push(
      {
        key: 'cookies',
        label: 'Cookie 与账号管理',
        dividerBefore: true,
        icon: <Layers size={14} />,
        run: () => setInspectorProfileId(p.id, 'accounts'),
      },
      {
        key: 'cookie-transfer',
        label: '跨窗同步 Cookie',
        icon: <ArrowRightLeft size={14} />,
        run: () => setCookieTransferProfile(p),
      },
      {
        key: 'compare-fp',
        label: '与其他窗口对比指纹',
        icon: <GitCompareArrows size={14} />,
        run: () => {
          const other = profiles.find((x) => x.trashed === 0 && !x.archived && x.id !== p.id);
          if (!other) {
            message.info('至少需要 2 个可用窗口才能进行指纹对比');
            return;
          }
          setComparePair([p.id, other.id]);
        },
      },
      {
        key: 'backup',
        label: '导出 DPAPI 加密备份',
        icon: <Download size={14} />,
        run: () => handleExportProfileBackup(p),
      },
      {
        key: 'trash',
        label: '移入回收站',
        danger: true,
        dividerBefore: true,
        icon: <Trash2 size={14} />,
        run: () => handleDeleteProfiles([p.id], false),
      }
    );
    return items;
  }, [
    ctxMenu,
    handleCopySanitized,
    handleDeleteProfiles,
    handleExportProfileBackup,
    handleOpenOrFocus,
    lookupRoute,
    message,
    openEditProfile,
    optimisticRestoreProfiles,
    refreshState,
    runningMap,
    setInspectorProfileId,
    statusTab,
  ]);

  // Context menu keyboard nav & click-outside close
  useEffect(() => {
    if (!ctxMenu) return;
    const onDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        setCtxMenu(null);
      } else if (e.key === 'ArrowDown') {
        e.preventDefault();
        setCtxActiveIdx((i) => (ctxActions.length ? (i + 1) % ctxActions.length : 0));
      } else if (e.key === 'ArrowUp') {
        e.preventDefault();
        setCtxActiveIdx((i) =>
          ctxActions.length ? (i - 1 + ctxActions.length) % ctxActions.length : 0
        );
      } else if (e.key === 'Enter') {
        e.preventDefault();
        const act = ctxActions[ctxActiveIdx];
        setCtxMenu(null);
        if (act) void act.run();
      }
    };
    const onPointer = () => setCtxMenu(null);
    window.addEventListener('keydown', onDown, true);
    window.addEventListener('click', onPointer);
    window.addEventListener('scroll', onPointer, true);
    return () => {
      window.removeEventListener('keydown', onDown, true);
      window.removeEventListener('click', onPointer);
      window.removeEventListener('scroll', onPointer, true);
    };
  }, [ctxActions, ctxActiveIdx, ctxMenu]);

  // Full-keyboard table row navigation: Up/Down focus, Space toggle select, Enter open/focus, E edit, Delete trash
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (document.body.dataset.lumaRecordingShortcut === '1') return;
      if (isEditableElement(e.target)) return;
      if (
        ctxMenu ||
        proxyModalIds ||
        batchModalOpen ||
        batchCloneSource !== null ||
        bulkBookmarksOpen ||
        emptyTrashOpen ||
        editingNameId !== null ||
        editingNoteId !== null ||
        colorPopoverId !== null ||
        quickProxyId !== null ||
        tagPopoverId !== null ||
        saveFilterOpen
      ) {
        return;
      }
      const st = useAppStore.getState();
      if (
        st.page !== 'windows' ||
        st.commandPaletteOpen ||
        st.shortcutsHelpOpen ||
        st.closeGuardOpen ||
        st.inspectorProfileId !== null ||
        st.activityDrawerOpen
      ) {
        return;
      }
      if (filteredProfiles.length === 0) return;

      const noMods = !e.ctrlKey && !e.altKey && !e.metaKey;
      if (!noMods) return;

      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.preventDefault();
        const curIdx =
          focusedProfileId !== null
            ? filteredProfiles.findIndex((p) => p.id === focusedProfileId)
            : -1;
        let nextIdx: number;
        if (curIdx < 0) {
          nextIdx = e.key === 'ArrowDown' ? 0 : filteredProfiles.length - 1;
        } else if (e.key === 'ArrowDown') {
          nextIdx = Math.min(filteredProfiles.length - 1, curIdx + 1);
        } else {
          nextIdx = Math.max(0, curIdx - 1);
        }
        const nextProfile = filteredProfiles[nextIdx];
        if (!nextProfile) return;
        setFocusedProfileId(nextProfile.id);
        if (virtualAllMode) {
          virtualTableHandleRef.current?.scrollToIndex(nextIdx);
        } else {
          const rowEl = document.querySelector<HTMLElement>(
            `tr[data-row-profile-id="${nextProfile.id}"]`
          );
          rowEl?.scrollIntoView({ block: 'nearest' });
        }
        return;
      }

      if (e.key === 'Escape' && focusedProfileId !== null) {
        e.preventDefault();
        setFocusedProfileId(null);
        return;
      }

      if (focusedProfileId === null) return;
      const target = filteredProfiles.find((p) => p.id === focusedProfileId);
      if (!target) return;

      if (e.key === ' ') {
        e.preventDefault();
        const exists = selectedProfileIds.includes(target.id);
        setSelectedProfileIds(
          exists
            ? selectedProfileIds.filter((id) => id !== target.id)
            : [...selectedProfileIds, target.id]
        );
      } else if (e.key === 'Enter') {
        e.preventDefault();
        if (statusTab === 'trash') {
          void handleRestoreSingleProfile(target);
        } else {
          void handleOpenOrFocus(target);
        }
      } else if ((e.key === 'e' || e.key === 'E') && !e.shiftKey) {
        if (statusTab !== 'trash') {
          e.preventDefault();
          openEditProfile(target.id);
        }
      } else if (e.key === 'Delete') {
        e.preventDefault();
        handleDeleteProfiles([target.id], statusTab === 'trash');
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    batchCloneSource,
    batchModalOpen,
    bulkBookmarksOpen,
    colorPopoverId,
    ctxMenu,
    editingNameId,
    editingNoteId,
    emptyTrashOpen,
    filteredProfiles,
    focusedProfileId,
    handleDeleteProfiles,
    handleOpenOrFocus,
    handleRestoreSingleProfile,
    openEditProfile,
    proxyModalIds,
    quickProxyId,
    saveFilterOpen,
    selectedProfileIds,
    setSelectedProfileIds,
    statusTab,
    tagPopoverId,
    virtualAllMode,
  ]);

  const arrangeMenu: MenuProps['items'] = [
    { key: 'grid', label: '智能网格平铺', onClick: () => void handleArrange('grid') },
    { key: 'cascade', label: '层叠阶梯排列', onClick: () => void handleArrange('cascade') },
    { key: 'split', label: '左右分屏排列', onClick: () => void handleArrange('split') },
    { type: 'divider' },
    {
      key: 'close-all',
      danger: true,
      label: '一键关闭全部运行窗口',
      onClick: async () => {
        const n = await api.closeAllProfiles();
        message.success(`已关闭 ${n} 个窗口`);
      },
    },
  ];

  const toggleableColumns = [
    { key: 'kernel', label: '内核与指纹' },
    { key: 'note', label: '备注' },
    { key: 'tags', label: '标签' },
    { key: 'project', label: '项目' },
    { key: 'lastUsed', label: '最后打开' },
  ];

  const toggleColumnVisibility = (colKey: string) => {
    const next = new Set(hiddenCols);
    if (next.has(colKey)) next.delete(colKey);
    else next.add(colKey);
    void savePreferences({ hiddenColumns: Array.from(next) });
  };

  const rawColsTotalWidth = useMemo(() => {
    let sum = 38 + colWidths.code + colWidths.name + colWidths.action + colWidths.other;
    if (!hiddenCols.has('kernel')) sum += colWidths.kernel;
    if (!hiddenCols.has('note') && !prefs?.hideNotes) sum += colWidths.note;
    if (!hiddenCols.has('tags')) sum += colWidths.tags;
    if (!hiddenCols.has('project')) sum += colWidths.project;
    if (!hiddenCols.has('lastUsed')) sum += colWidths.lastUsed;
    return sum;
  }, [colWidths, hiddenCols, prefs?.hideNotes]);

  const needsHorizontalScroll = rawColsTotalWidth > tableWrapWidth + 2;

  // Row-targeted cell memoization: skip re-rendering all 19 unchanged rows on single-row optimistic mutations
  const prevUiRef = useRef({
    editingNameId: null as number | null,
    editingNoteId: null as number | null,
    colorPopoverId: null as number | null,
    tagPopoverId: null as number | null,
    quickProxyId: null as number | null,
    runningMap,
    statusTab,
    resolvedDark,
    routes,
    colWidths,
    tagsPalette: prefs?.tags,
    detectedEngines: bootstrap?.detectedEngines,
  });
  const prevUi = prevUiRef.current;
  const cellStateRef = useRef({
    editingNameId: null as number | null,
    prevEditingNameId: null as number | null,
    editingNoteId: null as number | null,
    prevEditingNoteId: null as number | null,
    colorPopoverId: null as number | null,
    prevColorPopoverId: null as number | null,
    tagPopoverId: null as number | null,
    prevTagPopoverId: null as number | null,
    quickProxyId: null as number | null,
    prevQuickProxyId: null as number | null,
    runningChanged: false,
    statusTabChanged: false,
    routesChanged: false,
    darkChanged: false,
    tagsPaletteChanged: false,
    enginesChanged: false,
    colWidths,
    prevColWidths: prevUi.colWidths,
  });
  cellStateRef.current = {
    editingNameId,
    prevEditingNameId: prevUi.editingNameId,
    editingNoteId,
    prevEditingNoteId: prevUi.editingNoteId,
    colorPopoverId,
    prevColorPopoverId: prevUi.colorPopoverId,
    tagPopoverId,
    prevTagPopoverId: prevUi.tagPopoverId,
    quickProxyId,
    prevQuickProxyId: prevUi.quickProxyId,
    runningChanged: prevUi.runningMap !== runningMap,
    statusTabChanged: prevUi.statusTab !== statusTab,
    routesChanged: prevUi.routes !== routes,
    darkChanged: prevUi.resolvedDark !== resolvedDark,
    tagsPaletteChanged: prevUi.tagsPalette !== prefs?.tags,
    enginesChanged: prevUi.detectedEngines !== bootstrap?.detectedEngines,
    colWidths,
    prevColWidths: prevUi.colWidths,
  };
  useLayoutEffect(() => {
    prevUiRef.current = {
      editingNameId,
      editingNoteId,
      colorPopoverId,
      tagPopoverId,
      quickProxyId,
      runningMap,
      statusTab,
      resolvedDark,
      routes,
      colWidths,
      tagsPalette: prefs?.tags,
      detectedEngines: bootstrap?.detectedEngines,
    };
  });

  const columns: TableColumnsType<ProfileView> = useMemo(() => {
    const headerProps = (colKey: string) => ({
      colKey,
      width: colWidths[colKey],
      onColResize: handleColResize,
      onColReset: handleColReset,
      onGuideChange: handleGuideChange,
    });
    const cellCheck =
      (colKey: string, extra?: (id: number, s: typeof cellStateRef.current) => boolean) =>
      (rec: ProfileView, prev: ProfileView) => {
        const s = cellStateRef.current;
        return (
          rec !== prev ||
          s.prevColWidths[colKey] !== s.colWidths[colKey] ||
          Boolean(extra?.(rec.id, s))
        );
      };

    const renderSortTitle = (field: Exclude<SortField, 'default'>, label: string) => {
      const active = sortField === field;
      const arrow = active ? (sortDir === 'asc' ? '↑' : '↓') : '↕';
      return (
        <button
          type="button"
          className={`luma-sort-th${active ? ' active' : ''}`}
          data-testid={`sort-col-${field}`}
          data-sort-dir={active ? sortDir : ''}
          title={`按「${label}」排序（点击切换升序/降序/默认拖拽序）`}
          onClick={(e) => {
            e.stopPropagation();
            toggleColumnSort(field);
          }}
        >
          <span>{label}</span>
          <span className="luma-sort-arrows">{arrow}</span>
        </button>
      );
    };

    const list: TableColumnsType<ProfileView> = [
      {
        title: renderSortTitle('id', '编号 / 环境链'),
        key: 'code',
        width: colWidths.code,
        fixed: needsHorizontalScroll ? 'left' : undefined,
        onHeaderCell: () => headerProps('code'),
        shouldCellUpdate: cellCheck(
          'code',
          (id, s) =>
            id === s.quickProxyId ||
            id === s.prevQuickProxyId ||
            s.runningChanged ||
            s.routesChanged ||
            s.statusTabChanged
        ),
        render: (_, p) => {
          const session = runningMap.get(p.id);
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
          const isOpen = quickProxyId === p.id;

          const quickProxyTrigger = (
            <button
              type="button"
              className="luma-chain-node clickable"
              data-testid={`quick-proxy-btn-${p.id}`}
              title={running ? '运行中快速热切代理' : '快速分配 / 切换代理 IP'}
              onClick={(e) => {
                e.stopPropagation();
                if (isOpen) {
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

          const quickProxyPopover = isOpen ? (
            <Popover
              open
              onOpenChange={(open) => {
                if (!open) setQuickProxyId(null);
              }}
              trigger="click"
              placement="bottomLeft"
              destroyOnHidden
              transitionName=""
              content={
                <div
                  data-testid={`quick-proxy-popover-${p.id}`}
                  style={{ width: 292, display: 'flex', flexDirection: 'column', gap: 10 }}
                  onClick={(e) => e.stopPropagation()}
                >
                  <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 6 }}>
                    <span style={{ fontWeight: 650, fontSize: 13, display: 'inline-flex', alignItems: 'center', gap: 5 }}>
                      <ArrowDownUp size={13} color="var(--luma-accent)" />
                      {running ? '运行中零重启热切代理' : '快捷绑定 / 切换代理'}
                    </span>
                    <Tag color={running ? 'green' : 'default'} style={{ margin: 0, fontSize: 11 }}>
                      {session?.bridge ? session.bridge.mode.toUpperCase() : p.proxyDisplay ? '已绑定' : '直连'}
                    </Tag>
                  </div>
                  <Select
                    allowClear
                    showSearch
                    size="small"
                    style={{ width: '100%' }}
                    placeholder="从代理 IP 库选择线路"
                    value={quickProxyRouteId || undefined}
                    onChange={(v) => {
                      setQuickProxyRouteId(v || '');
                      if (v) setQuickProxyCustom('');
                    }}
                    options={routes.map((r) => ({
                      value: r.id,
                      label: `${r.name} · ${r.addressDisplay}${r.countryCode ? ` [${r.countryCode}]` : ''}`,
                    }))}
                  />
                  <Input
                    size="small"
                    data-testid="quick-swap-input"
                    placeholder="或粘贴代理：http/socks5://ip:port"
                    value={quickProxyCustom}
                    onChange={(e) => {
                      setQuickProxyCustom(e.target.value);
                      if (e.target.value.trim()) setQuickProxyRouteId('');
                    }}
                    onPressEnter={() => void handleQuickProxyApply(p, false)}
                  />
                  {!running && (
                    <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', fontSize: 12 }}>
                      <span style={{ color: 'var(--luma-text-secondary)' }}>按线路同步时区与语言</span>
                      <Switch size="small" checked={quickProxySyncGeo} onChange={setQuickProxySyncGeo} />
                    </div>
                  )}
                  <div style={{ display: 'flex', justifyContent: 'space-between', gap: 6 }}>
                    <Button
                      size="small"
                      data-testid="quick-swap-direct-btn"
                      loading={quickProxyBusy}
                      onClick={() => void handleQuickProxyApply(p, true)}
                    >
                      切为直连
                    </Button>
                    <Button
                      size="small"
                      type="primary"
                      data-testid="quick-swap-apply-btn"
                      loading={quickProxyBusy}
                      onClick={() => void handleQuickProxyApply(p, false)}
                    >
                      {running ? '立即热切' : '确认绑定'}
                    </Button>
                  </div>
                </div>
              }
            >
              {quickProxyTrigger}
            </Popover>
          ) : (
            quickProxyTrigger
          );

          return (
            <div style={{ display: 'flex', alignItems: 'center', gap: 3, overflow: 'hidden' }}>
              {statusTab !== 'trash' && (
                <Tooltip
                  title={
                    sortField === 'default'
                      ? '拖拽调整窗口顺序'
                      : '当前已按列排序，恢复「默认拖拽序」后可拖动'
                  }
                >
                  <span
                    className="luma-drag-handle"
                    data-testid={`drag-handle-${p.id}`}
                    draggable={sortField === 'default'}
                    style={sortField !== 'default' ? { opacity: 0.35, cursor: 'not-allowed' } : undefined}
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
                  >
                    <GripVertical size={12} />
                  </span>
                </Tooltip>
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
                os={p.config.fingerprint.os}
                osVersion={p.config.fingerprint.osVersion}
                countryCode={cc}
                hasProxy={Boolean(p.proxyDisplay)}
                proxyLabel={p.proxyDisplay}
                running={running}
                proxyHealthy={healthy}
                quickProxySlot={quickProxyPopover}
              />
            </div>
          );
        },
      },
      {
        title: renderSortTitle('name', '窗口名称'),
        key: 'name',
        width: colWidths.name,
        fixed: needsHorizontalScroll ? 'left' : undefined,
        onHeaderCell: () => headerProps('name'),
        shouldCellUpdate: cellCheck(
          'name',
          (id, s) =>
            id === s.editingNameId ||
            id === s.prevEditingNameId ||
            id === s.colorPopoverId ||
            id === s.prevColorPopoverId
        ),
        render: (_, p) => {
          const isEditing = editingNameId === p.id;
          const dotMeta = getProfileColorDot(p.color);
          return (
            <div style={{ display: 'flex', alignItems: 'center', gap: 5, minWidth: 0 }}>
              <button
                type="button"
                data-testid={`fav-star-btn-${p.id}`}
                data-fav={p.favorite ? '1' : '0'}
                aria-label={p.favorite ? '取消收藏' : '收藏窗口'}
                onClick={(e) => {
                  e.stopPropagation();
                  void handleToggleFavorite(p);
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
              <Popover
                open={colorPopoverId === p.id}
                onOpenChange={(open) => setColorPopoverId(open ? p.id : null)}
                trigger="click"
                placement="bottomLeft"
                destroyOnHidden
                transitionName=""
                content={() => (
                    <div
                      data-testid="color-dot-popover"
                      style={{ display: 'flex', alignItems: 'center', gap: 6, padding: '2px 0' }}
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
                            className={`luma-color-pick-btn${active ? ' active' : ''}`}
                            onClick={() => void handleSetProfileColor(p, c.id)}
                          >
                            <span
                              className="luma-color-dot"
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
                  )}
              >
                <button
                  type="button"
                  data-testid={`color-dot-btn-${p.id}`}
                  data-color-id={p.color || 0}
                  title={`色彩标记：${dotMeta.label}（点击切换）`}
                  aria-label="色彩标记"
                  className={`luma-color-dot-trigger${p.color > 0 ? ' has-color' : ''}`}
                  onClick={(e) => e.stopPropagation()}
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
              </Popover>
              {isEditing ? (
                <Input
                  size="small"
                  autoFocus
                  data-testid={`inline-name-input-${p.id}`}
                  value={editingNameVal}
                  onChange={(e) => setEditingNameVal(e.target.value)}
                  onBlur={() => void handleSaveInlineName(p)}
                  onPressEnter={() => void handleSaveInlineName(p)}
                  onKeyDown={(e) => {
                    if (e.key === 'Escape') setEditingNameId(null);
                  }}
                />
              ) : (
                <div
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    gap: 5,
                    minWidth: 0,
                    flex: 1,
                  }}
                  onDoubleClick={() => {
                    setEditingNameId(p.id);
                    setEditingNameVal(p.config.name);
                  }}
                >
                  <Tooltip title={`${p.config.name}（双击可快速改名）`}>
                    <span
                      style={{
                        fontWeight: 600,
                        color: 'var(--luma-text-primary)',
                        overflow: 'hidden',
                        textOverflow: 'ellipsis',
                        whiteSpace: 'nowrap',
                        cursor: 'pointer',
                      }}
                      onClick={() => setInspectorProfileId(p.id)}
                    >
                      {p.config.name}
                    </span>
                  </Tooltip>
                  <button
                    type="button"
                    aria-label="行内改名"
                    data-testid={`inline-name-btn-${p.id}`}
                    onClick={() => {
                      setEditingNameId(p.id);
                      setEditingNameVal(p.config.name);
                    }}
                    style={{
                      border: 'none',
                      background: 'transparent',
                      padding: 2,
                      cursor: 'pointer',
                      color: 'var(--luma-text-muted)',
                      display: 'inline-flex',
                      flexShrink: 0,
                    }}
                  >
                    <Edit3 size={12} />
                  </button>
                </div>
              )}
            </div>
          );
        },
      },
      {
        title: '操作',
        key: 'action',
        width: colWidths.action,
        onHeaderCell: () => headerProps('action'),
        shouldCellUpdate: cellCheck('action', (_, s) => s.runningChanged || s.statusTabChanged),
        render: (_, p) => (
          <MemoActionCell
            profile={p}
            isTrash={statusTab === 'trash'}
            isRunning={runningMap.has(p.id)}
            onOpenOrFocus={handleOpenOrFocus}
            onCloseProfile={handleCloseProfile}
            onRestoreProfile={handleRestoreSingleProfile}
            onPurgeProfile={handlePurgeSingleProfile}
          />
        ),
      },
    ];

    if (!hiddenCols.has('kernel')) {
      list.push({
        title: '内核与指纹',
        key: 'kernel',
        width: colWidths.kernel,
        ellipsis: true,
        onHeaderCell: () => headerProps('kernel'),
        shouldCellUpdate: cellCheck('kernel', (_, s) => s.runningChanged || s.enginesChanged),
        render: (_, p) => {
          const session = runningMap.get(p.id);
          const fp = p.config.fingerprint;
          return (
            <LiveKernelTrafficCell
              profileId={p.id}
              runtime={p.config.runtime}
              browserVersion={fp.browserVersion}
              timezone={fp.timezone}
              screenWidth={fp.screenWidth}
              screenHeight={fp.screenHeight}
              isRunning={Boolean(session)}
              initialTabsCount={session?.tabsCount ?? 0}
              initialBridge={session?.bridge ?? null}
              detectedEngines={bootstrap?.detectedEngines}
              onInspect={handleInspectTab}
            />
          );
        },
      });
    }

    if (!hiddenCols.has('note') && !prefs?.hideNotes) {
      list.push({
        title: '备注',
        key: 'note',
        width: colWidths.note,
        ellipsis: true,
        onHeaderCell: () => headerProps('note'),
        shouldCellUpdate: cellCheck(
          'note',
          (id, s) => id === s.editingNoteId || id === s.prevEditingNoteId
        ),
        render: (_, p) => {
          const isOpen = editingNoteId === p.id;
          const lines = p.config.note ? p.config.note.split('\n') : [];
          const firstLine = lines[0] || '';
          const lineCount = lines.length;
          const cellBody = (
            <div
              data-testid={`inline-note-cell-${p.id}`}
              title={isOpen ? undefined : p.config.note || '点击添加多行备注'}
              onClick={() => {
                if (!isOpen) {
                  setEditingNoteId(p.id);
                  setEditingNoteVal(p.config.note);
                }
              }}
              style={{
                cursor: 'pointer',
                display: 'flex',
                alignItems: 'center',
                gap: 4,
                fontSize: 12.5,
                color: p.config.note ? 'var(--luma-text-secondary)' : 'var(--luma-text-muted)',
                paddingRight: 6,
                minWidth: 0,
              }}
            >
              <span
                style={{
                  overflow: 'hidden',
                  textOverflow: 'ellipsis',
                  whiteSpace: 'nowrap',
                  flex: 1,
                  minWidth: 0,
                }}
              >
                {firstLine || '添加备注...'}
              </span>
              {lineCount > 1 && (
                <span className="luma-note-lines-badge tabular-nums" data-testid={`note-lines-badge-${p.id}`}>
                  {lineCount}行
                </span>
              )}
            </div>
          );

          if (!isOpen) return cellBody;

          return (
            <Popover
              open
              onOpenChange={(open) => {
                if (!open) setEditingNoteId(null);
              }}
              trigger="click"
              placement="bottomLeft"
              destroyOnHidden
              transitionName=""
              content={
                <div
                  data-testid="multiline-note-popover"
                  style={{ width: 296, display: 'flex', flexDirection: 'column', gap: 8 }}
                  onClick={(e) => e.stopPropagation()}
                >
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                    <span style={{ fontSize: 12, fontWeight: 600, color: 'var(--luma-text-secondary)' }}>
                      运营交接备注（支持多行）
                    </span>
                    <span style={{ fontSize: 11, color: 'var(--luma-text-muted)' }}>
                      Shift+Enter 换行
                    </span>
                  </div>
                  <Input.TextArea
                    autoFocus
                    rows={4}
                    maxLength={400}
                    data-testid={`inline-note-input-${p.id}`}
                    value={editingNoteVal}
                    placeholder="可记录店铺 ID、养号阶段、交接人等（Enter / Ctrl+Enter 保存）"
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
                  <div
                    style={{
                      display: 'flex',
                      alignItems: 'center',
                      justifyContent: 'space-between',
                      gap: 8,
                    }}
                  >
                    <span className="tabular-nums" style={{ fontSize: 11.5, color: 'var(--luma-text-muted)' }}>
                      {editingNoteVal.length} / 400
                    </span>
                    <Space size={6}>
                      <Button size="small" onClick={() => setEditingNoteId(null)}>
                        取消
                      </Button>
                      <Button
                        size="small"
                        type="primary"
                        data-testid="inline-note-save-btn"
                        onClick={() => void handleSaveInlineNote(p)}
                      >
                        保存备注
                      </Button>
                    </Space>
                  </div>
                </div>
              }
            >
              {cellBody}
            </Popover>
          );
        },
      });
    }

    if (!hiddenCols.has('tags')) {
      list.push({
        title: '标签',
        key: 'tags',
        width: colWidths.tags,
        onHeaderCell: () => headerProps('tags'),
        shouldCellUpdate: (rec, prev) => {
          const s = cellStateRef.current;
          return (
            rec !== prev ||
            s.prevColWidths.tags !== s.colWidths.tags ||
            rec.id === s.tagPopoverId ||
            rec.id === s.prevTagPopoverId ||
            (s.darkChanged && rec.config.tags.length > 0) ||
            (s.tagsPaletteChanged && rec.config.tags.length > 0)
          );
        },
        render: (_, p) => {
          const tags = p.config.tags;
          const { visible, extra } = fitVisibleTags(tags, colWidths.tags);
          const isOpen = tagPopoverId === p.id;
          const tagCell = (
            <div
              data-testid={`inline-tags-cell-${p.id}`}
              onClick={() => {
                if (!isOpen) setTagPopoverId(p.id);
              }}
              style={{
                display: 'flex',
                alignItems: 'center',
                gap: 4,
                flexWrap: 'nowrap',
                overflow: 'hidden',
                cursor: 'pointer',
                minHeight: 24,
              }}
              title="点击快速编辑标签"
            >
              {visible.map((t) => {
                const pal = TAG_PALETTE[(prefs?.tags?.[t] ?? 1) % 7] || TAG_PALETTE[1];
                return (
                  <span
                    key={t}
                    data-testid="inline-tag-pill"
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
              {extra > 0 && (
                <span
                  title={tags.join(' / ')}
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
                  +{extra}
                </span>
              )}
              {tags.length === 0 && (
                <span style={{ color: 'var(--luma-text-muted)', fontSize: 12 }}>+ 标签</span>
              )}
            </div>
          );

          if (!isOpen) return tagCell;

          return (
            <Popover
              open
              onOpenChange={(open) => {
                if (!open) {
                  setTagPopoverId(null);
                  setNewTagInput('');
                }
              }}
              trigger="click"
              placement="bottomLeft"
              destroyOnHidden
              transitionName=""
              content={
                <div
                  data-testid="inline-tags-popover"
                  style={{ width: 232, display: 'flex', flexDirection: 'column', gap: 8 }}
                  onClick={(e) => e.stopPropagation()}
                >
                  <div style={{ fontSize: 12, fontWeight: 600, color: 'var(--luma-text-secondary)' }}>
                    行内快速管理标签 ({tags.length}/8)
                  </div>
                  <div style={{ display: 'flex', flexWrap: 'wrap', gap: 5, maxHeight: 140, overflowY: 'auto' }}>
                    {allTagOptions.length === 0 ? (
                      <span style={{ fontSize: 12, color: 'var(--luma-text-muted)' }}>
                        暂无已有标签，在下方输入新标签回车创建
                      </span>
                    ) : (
                      allTagOptions.map((t) => {
                        const checked = tags.includes(t);
                        const pal = TAG_PALETTE[(prefs?.tags?.[t] ?? 1) % 7] || TAG_PALETTE[1];
                        return (
                          <button
                            key={t}
                            type="button"
                            data-testid={`inline-tag-opt-${t}`}
                            onClick={() => void handleToggleProfileTag(p, t)}
                            style={{
                              border: `1px solid ${checked ? (resolvedDark ? pal.darkText : pal.text) : 'var(--luma-border)'}`,
                              background: checked
                                ? resolvedDark
                                  ? pal.darkBg
                                  : pal.bg
                                : 'var(--luma-bg-subtle)',
                              color: checked
                                ? resolvedDark
                                  ? pal.darkText
                                  : pal.text
                                : 'var(--luma-text-secondary)',
                              borderRadius: 999,
                              padding: '2px 8px',
                              fontSize: 11.5,
                              fontWeight: checked ? 600 : 500,
                              cursor: 'pointer',
                              display: 'inline-flex',
                              alignItems: 'center',
                              gap: 4,
                            }}
                          >
                            {checked && <Check size={11} />}
                            <span>{t}</span>
                          </button>
                        );
                      })
                    )}
                  </div>
                  <Input
                    size="small"
                    data-testid="inline-tag-create-input"
                    placeholder="输入新标签名回车创建..."
                    value={newTagInput}
                    onChange={(e) => setNewTagInput(e.target.value)}
                    onPressEnter={() => void handleCreateInlineTag(p)}
                    suffix={
                      <Plus
                        size={13}
                        style={{ cursor: 'pointer', color: 'var(--luma-accent)' }}
                        onClick={() => void handleCreateInlineTag(p)}
                      />
                    }
                  />
                </div>
              }
            >
              {tagCell}
            </Popover>
          );
        },
      });
    }

    if (!hiddenCols.has('project')) {
      list.push({
        title: '项目',
        key: 'project',
        width: colWidths.project,
        ellipsis: true,
        onHeaderCell: () => headerProps('project'),
        shouldCellUpdate: cellCheck('project'),
        render: (_, p) => (
          <Tooltip title={p.config.group || '默认项目'}>
            <Tag
              style={{
                margin: 0,
                maxWidth: '100%',
                overflow: 'hidden',
                textOverflow: 'ellipsis',
                whiteSpace: 'nowrap',
                verticalAlign: 'middle',
                background: 'var(--luma-bg-subtle)',
                borderColor: 'var(--luma-border)',
                color: 'var(--luma-text-secondary)',
              }}
            >
              {p.config.group || '默认项目'}
            </Tag>
          </Tooltip>
        ),
      });
    }

    if (!hiddenCols.has('lastUsed')) {
      list.push({
        title: renderSortTitle('lastUsed', '最后打开'),
        key: 'lastUsed',
        width: colWidths.lastUsed,
        onHeaderCell: () => headerProps('lastUsed'),
        shouldCellUpdate: cellCheck('lastUsed'),
        render: (_, p) => (
          <Tooltip title={formatTimestamp(p.lastUsed)}>
            <span
              className="tabular-nums"
              style={{
                fontSize: 12,
                color: 'var(--luma-text-secondary)',
                whiteSpace: 'nowrap',
                display: 'inline-block',
                paddingRight: 6,
              }}
            >
              {formatShortTime(p.lastUsed)}
            </span>
          </Tooltip>
        ),
      });
    }

    list.push({
      title: '其他',
      key: 'other',
      width: colWidths.other,
      fixed: needsHorizontalScroll ? 'right' : undefined,
      shouldCellUpdate: cellCheck('other', (_, s) => s.statusTabChanged || s.routesChanged),
      render: (_, p) => {
        const moreItems: MenuProps['items'] =
          statusTab === 'trash'
            ? [
                {
                  key: 'restore',
                  label: '恢复窗口',
                  icon: <RotateCcw size={13} />,
                  onClick: async () => {
                    await optimisticRestoreProfiles([p.id]);
                    message.success('已恢复窗口');
                  },
                },
                {
                  key: 'purge',
                  danger: true,
                  label: '彻底删除',
                  icon: <Trash2 size={13} />,
                  onClick: () => handleDeleteProfiles([p.id], true),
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
                    message.success(`已复制创建「${cloned.config.name}」`);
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
                      message.success('已同步地理指纹');
                    } catch (e) {
                      message.error(String(e));
                    }
                  },
                },
                {
                  key: 'backup',
                  label: '导出 DPAPI 加密备份',
                  icon: <Download size={13} />,
                  onClick: () => void handleExportProfileBackup(p),
                },
                { type: 'divider' },
                {
                  key: 'trash',
                  danger: true,
                  label: '移入回收站',
                  icon: <Trash2 size={13} />,
                  onClick: () => handleDeleteProfiles([p.id], false),
                },
              ];

        return (
          <Space size={2}>
            <Tooltip title="查看实时详情 / 标签页 / Cookie">
              <Button
                type="text"
                size="small"
                aria-label={`查看 ${p.config.name} 详情`}
                data-testid={`inspect-profile-btn-${p.id}`}
                icon={<Info size={14} />}
                onClick={() => setInspectorProfileId(p.id)}
              />
            </Tooltip>
            <Tooltip title="快速切换代理">
              <Button
                type="text"
                size="small"
                aria-label={`切换 ${p.config.name} 代理`}
                icon={<Globe size={14} />}
                onClick={() => {
                  const matched = lookupRoute(p);
                  setProxyModalIds([p.id]);
                  setSelectedRouteIds(matched ? [matched.id] : []);
                }}
              />
            </Tooltip>
            <Dropdown menu={{ items: moreItems }} trigger={['click']} placement="bottomRight">
              <Button type="text" size="small" icon={<MoreVertical size={14} />} aria-label="更多操作" />
            </Dropdown>
          </Space>
        );
      },
    });

    return list;
  }, [
    allTagOptions,
    bootstrap?.detectedEngines,
    colWidths,
    colorPopoverId,
    editingNameId,
    editingNameVal,
    editingNoteId,
    editingNoteVal,
    handleColReset,
    handleColResize,
    handleCloseProfile,
    handleDeleteProfiles,
    handleExportProfileBackup,
    handleGuideChange,
    handleInspectTab,
    handleOpenOrFocus,
    handlePurgeSingleProfile,
    handleRestoreSingleProfile,
    handleSetProfileColor,
    hiddenCols,
    lookupRoute,
    message,
    needsHorizontalScroll,
    newTagInput,
    openEditProfile,
    prefs?.hideNotes,
    prefs?.tags,
    quickProxyBusy,
    quickProxyCustom,
    quickProxyId,
    quickProxyRouteId,
    quickProxySyncGeo,
    refreshState,
    resolvedDark,
    routes,
    runningMap,
    setInspectorProfileId,
    sortDir,
    sortField,
    statusTab,
    tagPopoverId,
    toggleColumnSort,
  ]);

  const totalTableScrollX = rawColsTotalWidth;

  return (
    <div className="luma-page">
      {bootstrap?.recovery && bootstrap.recovery.windows.length > 0 && (
        <Alert
          type="info"
          showIcon
          data-testid="recovery-banner"
          style={{ marginBottom: 10, borderRadius: 9 }}
          message={`检测到上次异常退出 · ${bootstrap.recovery.windows.length} 个窗口待恢复`}
          description={bootstrap.recovery.windows
            .map((w) => `${w.name}${w.tabs.length > 0 ? ` (${w.tabs.length} 标签)` : ''}`)
            .join('、')}
          action={
            <Space size={6}>
              <Button
                size="small"
                type="primary"
                data-testid="recovery-restore-btn"
                onClick={async () => {
                  const ids = await api.restoreRecoverySession();
                  await refreshState();
                  message.success(`已恢复 ${ids.length} 个窗口会话及标签页`);
                }}
              >
                一键恢复会话
              </Button>
              <Button
                size="small"
                data-testid="recovery-dismiss-btn"
                onClick={async () => {
                  await api.dismissRecovery();
                  await refreshState();
                  message.info('已清理上次恢复快照');
                }}
              >
                忽略
              </Button>
            </Space>
          }
        />
      )}

      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          borderBottom: '1px solid var(--luma-border)',
          flexShrink: 0,
        }}
      >
        <Tabs
          activeKey={statusTab}
          onChange={(k) => {
            setStatusTab(k as StatusTab);
            setSelectedProfileIds([]);
          }}
          style={{ marginBottom: -1 }}
          items={statusTabItems}
        />
        <Space size={6}>
          <Dropdown menu={{ items: arrangeMenu }} trigger={['click']}>
            <Button size="small" icon={<LayoutGrid size={13} />}>
              排列窗口
            </Button>
          </Dropdown>
          <Popover
            trigger="click"
            placement="bottomRight"
            title="自定义列表列与宽度"
            content={
              <div style={{ display: 'flex', flexDirection: 'column', gap: 6, minWidth: 165 }}>
                {toggleableColumns.map((col) => (
                  <Checkbox
                    key={col.key}
                    checked={!hiddenCols.has(col.key)}
                    onChange={() => toggleColumnVisibility(col.key)}
                  >
                    {col.label}
                  </Checkbox>
                ))}
                <Divider style={{ margin: '6px 0' }} />
                <Button
                  size="small"
                  onClick={() => {
                    setLocalWidths({});
                    void savePreferences({ columnWidths: {} });
                    message.success('已重置全部列宽');
                  }}
                >
                  重置全部列宽
                </Button>
              </div>
            }
          >
            <Button size="small" icon={<Columns3 size={13} />}>
              列设置
            </Button>
          </Popover>
          <Tooltip title={virtualAllMode ? '当前已开启全量虚拟滚动（点击切回分页）' : '启用 500+ 窗口全量虚拟滚动模式'}>
            <Button
              size="small"
              type={virtualAllMode ? 'primary' : 'default'}
              ghost={virtualAllMode}
              data-testid="virtual-scroll-toggle"
              icon={<Layers size={13} />}
              onClick={() => void savePreferences({ perPage: virtualAllMode ? 20 : 0 })}
            >
              {virtualAllMode ? '全部 (虚拟滚动)' : '虚拟滚动'}
            </Button>
          </Tooltip>
          <Tooltip title={prefs?.compact ? '切换为舒适行高' : '切换为紧凑行高'}>
            <Button
              size="small"
              icon={<SlidersHorizontal size={13} />}
              onClick={() => void savePreferences({ compact: !prefs?.compact })}
            >
              {prefs?.compact ? '紧凑' : '舒适'}
            </Button>
          </Tooltip>
        </Space>
      </div>

      <div className="luma-toolbar-row">
        <div className="luma-toolbar-group">
          {statusTab !== 'trash' && (
            <Button
              icon={<Zap size={14} />}
              type="primary"
              ghost
              data-testid="quick-create-btn"
              onClick={() => void handleQuickCreate()}
            >
              快速创建
            </Button>
          )}
          <Input
            allowClear
            data-testid="windows-search-input"
            prefix={<Search size={14} color="var(--luma-text-muted)" />}
            placeholder="搜索窗口名称、编号、备注或标签"
            style={{ width: 224 }}
            value={search}
            onChange={(e) => setSearch(e.target.value)}
          />
          <Select
            allowClear
            placeholder="全部项目"
            style={{ width: 138 }}
            value={activeProjectFilter ?? undefined}
            onChange={(v) => setActiveProjectFilter(v === undefined ? null : v)}
            options={projectSelectOptions}
          />
          <Select
            allowClear
            placeholder="标签筛选"
            style={{ width: 116 }}
            value={tagFilter || undefined}
            onChange={(v) => setTagFilter(v || '')}
            options={tagSelectOptions}
          />
          <Select
            allowClear
            placeholder="内核筛选"
            style={{ width: 112 }}
            value={kernelFilter || undefined}
            onChange={(v) => setKernelFilter(v || '')}
            options={KERNEL_SELECT_OPTIONS}
          />
          <Select
            allowClear
            data-testid="color-filter-select"
            placeholder="色标筛选"
            style={{ width: 110 }}
            value={colorFilter ?? undefined}
            onChange={(v) => setColorFilter(v === undefined ? null : v)}
            options={COLOR_SELECT_OPTIONS}
          />
          {statusTab !== 'trash' &&
            (hasActiveFilters || sortField !== 'default') &&
            (saveFilterOpen ? (
              <Popover
                open
                onOpenChange={setSaveFilterOpen}
                trigger="click"
                placement="bottomLeft"
                transitionName=""
                content={
                  <Space.Compact style={{ width: 236 }}>
                    <Input
                      size="small"
                      autoFocus
                      data-testid="save-filter-name-input"
                      placeholder="输入筛选视图名称"
                      value={filterNameInput}
                      onChange={(e) => setFilterNameInput(e.target.value)}
                      onPressEnter={() => void handleSaveFilterView()}
                    />
                    <Button size="small" type="primary" onClick={() => void handleSaveFilterView()}>
                      保存
                    </Button>
                  </Space.Compact>
                }
              >
                <Button size="small" icon={<Bookmark size={13} />} data-testid="save-filter-btn">
                  保存筛选
                </Button>
              </Popover>
            ) : (
              <Button
                size="small"
                icon={<Bookmark size={13} />}
                data-testid="save-filter-btn"
                onClick={() => setSaveFilterOpen(true)}
              >
                保存筛选
              </Button>
            ))}
        </div>

        <div className="luma-toolbar-group">
          {statusTab === 'trash' && counts.trash > 0 && (
            <Button
              danger
              data-testid="empty-trash-btn"
              icon={<Trash2 size={14} />}
              onClick={() => setEmptyTrashOpen(true)}
            >
              清空回收站（释放本地缓存）
            </Button>
          )}
          {statusTab !== 'trash' && routes.length > 0 && (
            <Button
              icon={<Globe size={14} />}
              onClick={async () => {
                try {
                  message.info(`开始并发检测 ${routes.length} 条代理 IP...`);
                  const res = await api.probeProxies(routes.map((r) => r.id));
                  const okCnt = (res || []).filter((x) => x.ok).length;
                  await refreshState();
                  message.success(`代理检测完成：${okCnt}/${routes.length} 条可用`);
                } catch (e) {
                  message.error(String(e));
                }
              }}
            >
              测试代理 IP
            </Button>
          )}
          <Tooltip title="刷新实时状态">
            <Button
              aria-label="刷新实时状态"
              icon={<RefreshCw size={14} />}
              onClick={() => void refreshState()}
            />
          </Tooltip>
        </div>
      </div>

      {statusTab !== 'trash' && (
        <div className="luma-qf-bar" data-testid="quick-filter-bar">
          {(
            [
              { key: 'running', label: '运行中', count: qfCounts.running, dot: qfCounts.running > 0 },
              { key: 'direct', label: '无代理直连', count: qfCounts.direct },
              { key: 'proxy_err', label: '代理异常', count: qfCounts.proxy_err, danger: qfCounts.proxy_err > 0 },
              { key: 'today', label: '今日打开', count: qfCounts.today },
              { key: 'favorite', label: '已标星', count: qfCounts.favorite },
            ] as const
          ).map((chip) => {
            const active = quickFilter === chip.key;
            return (
              <button
                key={chip.key}
                type="button"
                data-testid={`qf-chip-${chip.key}`}
                data-active={active ? '1' : '0'}
                className={`luma-qf-chip${active ? ' active' : ''}${'danger' in chip && chip.danger ? ' warn' : ''}`}
                onClick={() => {
                  setCurrentPage(1);
                  setQuickFilter((cur) => (cur === chip.key ? '' : chip.key));
                }}
              >
                {'dot' in chip && chip.dot && <span className="luma-live-dot" />}
                <span>{chip.label}</span>
                <span className="luma-qf-count tabular-nums">{chip.count}</span>
              </button>
            );
          })}

          {hasActiveFilters && (
            <>
              <span className="luma-qf-sep" />
              {activeProjectFilter !== null && (
                <span className="luma-qf-active-tag" data-testid="active-filter-project">
                  项目:{activeProjectFilter || '默认项目'}
                  <X size={11} onClick={() => setActiveProjectFilter(null)} />
                </span>
              )}
              {tagFilter && (
                <span className="luma-qf-active-tag" data-testid="active-filter-tag">
                  标签:{tagFilter}
                  <X size={11} onClick={() => setTagFilter('')} />
                </span>
              )}
              {kernelFilter && (
                <span className="luma-qf-active-tag" data-testid="active-filter-kernel">
                  内核:{kernelFilter}
                  <X size={11} onClick={() => setKernelFilter('')} />
                </span>
              )}
              {colorFilter !== null && (
                <span className="luma-qf-active-tag" data-testid="active-filter-color">
                  色标:{getProfileColorDot(colorFilter).label}
                  <X size={11} onClick={() => setColorFilter(null)} />
                </span>
              )}
              {search.trim() && (
                <span className="luma-qf-active-tag" data-testid="active-filter-search">
                  搜:{search.trim()}
                  <X size={11} onClick={() => setSearch('')} />
                </span>
              )}
              <button
                type="button"
                className="luma-qf-reset"
                data-testid="reset-all-filters-btn"
                onClick={resetAllFilters}
              >
                重置筛选
              </button>
            </>
          )}

          <div style={{ marginLeft: 'auto', display: 'inline-flex', alignItems: 'center', gap: 5 }}>
            {sortField !== 'default' && (
              <button
                type="button"
                className="luma-qf-chip active"
                data-testid="sort-reset-default-btn"
                title="点击恢复自定义拖拽顺序"
                onClick={() => updateSort({ field: 'default', dir: 'asc' })}
              >
                <span>
                  排序:{SORT_LABELS[sortField]} {sortDir === 'asc' ? '↑' : '↓'}
                </span>
                <X size={11} />
              </button>
            )}
            <Select
              size="small"
              data-testid="sort-field-select"
              style={{ width: 112 }}
              value={sortField}
              onChange={(v) =>
                updateSort({
                  field: v as SortField,
                  dir: v === 'lastUsed' || v === 'created' ? 'desc' : 'asc',
                })
              }
              options={[
                { value: 'default', label: '默认拖拽序' },
                { value: 'id', label: '按编号排序' },
                { value: 'name', label: '按名称排序' },
                { value: 'lastUsed', label: '按最后打开' },
                { value: 'created', label: '按创建时间' },
              ]}
            />
          </div>
        </div>
      )}

      {savedFilters.length > 0 && (
        <div
          data-testid="saved-filters-bar"
          style={{
            display: 'flex',
            alignItems: 'center',
            gap: 6,
            flexWrap: 'wrap',
            marginBottom: 8,
            flexShrink: 0,
          }}
        >
          <span style={{ fontSize: 11.5, color: 'var(--luma-text-muted)' }}>快捷视图：</span>
          {savedFilters.map((sf) => {
            const active = isSavedFilterActive(sf);
            return (
              <span
                key={sf.name}
                className={`luma-preset-pill${active ? ' active' : ''}`}
                data-testid={`saved-filter-pill-${sf.name}`}
                onClick={() => handleApplySavedFilter(sf)}
              >
                <Bookmark size={11} />
                <span>{sf.name}</span>
                <X
                  size={11}
                  data-testid={`saved-filter-delete-${sf.name}`}
                  style={{ opacity: 0.7 }}
                  onClick={(e) => {
                    e.stopPropagation();
                    void handleDeleteSavedFilter(sf.name);
                  }}
                />
              </span>
            );
          })}
        </div>
      )}

      <div
        className={`luma-table-wrap${needsHorizontalScroll ? '' : ' no-x-scroll'}`}
        ref={tableWrapRef}
        style={{ position: 'relative' }}
      >
        {guideLeft !== null && (
          <div className="luma-col-resize-guide" style={{ left: guideLeft }} />
        )}
        {virtualAllMode ? (
          <Suspense fallback={<div className="luma-vtable-shell" style={{ minHeight: 320 }} />}>
            <VirtualWindowsTable
              filteredProfiles={filteredProfiles}
              columns={columns}
              rowHeight={virtualRowHeight}
              totalTableScrollX={totalTableScrollX}
              tableWrapWidth={tableWrapWidth}
              needsHorizontalScroll={needsHorizontalScroll}
              isTrash={statusTab === 'trash'}
              resolvedDark={resolvedDark}
              selectedProfileIdsCount={selectedProfileIds.length}
              selectedIdSet={selectedIdSet}
              focusedProfileId={focusedProfileId}
              runningMap={runningMap}
              lookupRoute={lookupRoute}
              detectedEngines={bootstrap?.detectedEngines}
              tagColors={prefs?.tags}
              colWidths={colWidths}
              showKernel={!hiddenCols.has('kernel')}
              showNote={!hiddenCols.has('note') && !prefs?.hideNotes}
              showTags={!hiddenCols.has('tags')}
              showProject={!hiddenCols.has('project')}
              showLastUsed={!hiddenCols.has('lastUsed')}
              scrollHandleRef={virtualTableHandleRef}
              onSelectAll={handleVirtualSelectAll}
              onToggleSelect={handleToggleVirtualSelect}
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
        <Table<ProfileView>
          rowKey="id"
          tableLayout="fixed"
          size={prefs?.compact ? 'small' : 'middle'}
          dataSource={pagedProfiles}
          columns={columns}
          components={{ header: { cell: ResizableHeaderCell } }}
          onRow={(record) => ({
            'data-row-profile-id': record.id,
            'data-kbd-focused': focusedProfileId === record.id ? 'true' : undefined,
            className: [
              focusedProfileId === record.id ? 'luma-row-kbd-focused' : '',
              draggingProfileId === record.id ? 'luma-row-dragging' : '',
              dragOverProfileId === record.id && draggingProfileId !== record.id
                ? 'luma-row-drop-target'
                : '',
            ]
              .filter(Boolean)
              .join(' '),
            onDragOver: (e: React.DragEvent) => {
              if (draggingProfileId === null || draggingProfileId === record.id) return;
              e.preventDefault();
              e.dataTransfer.dropEffect = 'move';
              if (dragOverProfileId !== record.id) {
                setDragOverProfileId(record.id);
              }
            },
            onDragLeave: () => {
              if (dragOverProfileId === record.id) {
                setDragOverProfileId(null);
              }
            },
            onDrop: (e: React.DragEvent) => {
              e.preventDefault();
              const raw = e.dataTransfer.getData('text/plain');
              const srcId = draggingProfileId ?? (raw ? Number(raw) : NaN);
              if (Number.isFinite(srcId)) {
                void handleReorderDrop(srcId, record.id);
              }
            },
            onContextMenu: (e: React.MouseEvent) => {
              e.preventDefault();
              handleOpenContextMenuAt(record, e.clientX, e.clientY);
            },
          })}
          rowSelection={{
            columnWidth: 38,
            selectedRowKeys: selectedProfileIds,
            onChange: (keys) => setSelectedProfileIds(keys.map(Number)),
          }}
          scroll={
            needsHorizontalScroll
              ? {
                  x: totalTableScrollX,
                  y: filteredProfiles.length > 8 ? 'calc(100vh - 256px)' : undefined,
                }
              : filteredProfiles.length > 8
                ? { y: 'calc(100vh - 256px)' }
                : undefined
          }
          pagination={{
            current: safePage,
            pageSize,
            total: filteredProfiles.length,
            showSizeChanger: true,
            pageSizeOptions: ['10', '20', '50', '100'],
            showTotal: (total) => `总计 ${total} 个窗口`,
            onChange: (p) => setCurrentPage(p),
            onShowSizeChange: (_, size) => {
              setCurrentPage(1);
              void savePreferences({ perPage: size });
            },
          }}
          locale={{
            emptyText:
              statusTab === 'trash' ? (
                <LumaEmptyState
                  testId="windows-empty-trash"
                  compact
                  icon={<Trash2 size={20} />}
                  title="回收站暂无窗口"
                  description="移入回收站的窗口可随时一键恢复，或在此彻底清理以回收磁盘缓存空间。"
                />
              ) : hasActiveFilters ? (
                <LumaEmptyState
                  testId="windows-empty-filtered"
                  compact
                  icon={<Search size={20} />}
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
                  icon={<Layers size={20} />}
                  title="创建你的第一个隔离浏览器窗口"
                  description="每个窗口拥有独立 46 项硬件指纹、专属代理桥接与 DPAPI 加密会话目录。"
                  ctaLabel="3 秒创建窗口"
                  ctaIcon={<Plus size={14} />}
                  onCta={openCreateProfile}
                />
              ),
          }}
        />
        )}
      </div>

      {/* Commercial Row Context Menu */}
      {ctxMenu && (
        <div
          className="luma-context-menu"
          data-testid="row-context-menu"
          role="menu"
          style={{ left: ctxMenu.x, top: ctxMenu.y }}
          onClick={(e) => e.stopPropagation()}
        >
          <div className="luma-context-menu-head">
            <span className="tabular-nums" style={{ color: 'var(--luma-accent)', fontWeight: 600 }}>
              {formatProfileCode(ctxMenu.profile.id)}
            </span>
            <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
              {ctxMenu.profile.config.name}
            </span>
          </div>
          {statusTab !== 'trash' && (
            <div
              style={{
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                padding: '4px 8px 6px',
                borderBottom: '1px solid var(--luma-border)',
                marginBottom: 2,
              }}
            >
              {PROFILE_COLOR_DOTS.map((c) => {
                const active = (ctxMenu.profile.color || 0) === c.id;
                return (
                  <Tooltip key={c.id} title={c.label}>
                    <button
                      type="button"
                      data-testid={`ctx-color-dot-${c.id}`}
                      className={`luma-color-pick-btn${active ? ' active' : ''}`}
                      onClick={() => {
                        const prof = ctxMenu.profile;
                        setCtxMenu(null);
                        void handleSetProfileColor(prof, c.id);
                      }}
                    >
                      <span
                        className="luma-color-dot"
                        style={{
                          background: c.id === 0 ? 'transparent' : c.hex,
                          border:
                            c.id === 0
                              ? '1.5px dashed var(--luma-text-muted)'
                              : '1.5px solid rgba(255,255,255,0.45)',
                        }}
                      />
                    </button>
                  </Tooltip>
                );
              })}
            </div>
          )}
          {ctxActions.map((act, idx) => (
            <React.Fragment key={act.key}>
              {act.dividerBefore && <div className="luma-context-menu-divider" />}
              <button
                type="button"
                role="menuitem"
                data-testid={`ctx-item-${act.key}`}
                className={`luma-context-menu-item${act.danger ? ' danger' : ''}${idx === ctxActiveIdx ? ' active' : ''}`}
                onMouseEnter={() => setCtxActiveIdx(idx)}
                onClick={() => {
                  setCtxMenu(null);
                  void act.run();
                }}
              >
                {act.icon}
                <span>{act.label}</span>
              </button>
            </React.Fragment>
          ))}
        </div>
      )}

      {selectedProfileIds.length > 0 && (
        <div className="luma-bulk-bar" data-testid="bulk-action-bar">
          <span className="tabular-nums" style={{ fontWeight: 600, fontSize: 13 }}>
            已选 {selectedProfileIds.length} 项
          </span>
          {statusTab === 'trash' ? (
            <>
              <Button
                size="small"
                type="primary"
                icon={<RotateCcw size={13} />}
                onClick={async () => {
                  await optimisticRestoreProfiles(selectedProfileIds);
                  message.success('已批量恢复所选窗口');
                }}
              >
                批量恢复
              </Button>
              <Button
                size="small"
                danger
                icon={<Trash2 size={13} />}
                onClick={() => handleDeleteProfiles(selectedProfileIds, true)}
              >
                彻底删除
              </Button>
            </>
          ) : (
            <>
              <Button size="small" type="primary" icon={<Play size={13} />} onClick={() => void handleBatchOpen()}>
                批量打开
              </Button>
              <Button size="small" icon={<Square size={12} />} onClick={() => void handleBatchClose()}>
                批量关闭
              </Button>
              {selectedProfileIds.length === 2 && (
                <Button
                  size="small"
                  type="primary"
                  ghost
                  data-testid="bulk-compare-fp-btn"
                  icon={<GitCompareArrows size={13} />}
                  onClick={() => setComparePair([selectedProfileIds[0], selectedProfileIds[1]])}
                >
                  对比指纹
                </Button>
              )}
              <Button
                size="small"
                data-testid="bulk-assign-proxy-btn"
                icon={<Globe size={13} />}
                onClick={() => {
                  setProxyModalIds([...selectedProfileIds]);
                  setSelectedRouteIds([]);
                }}
              >
                分配代理
              </Button>
              <Button
                size="small"
                data-testid="bulk-probe-proxies-btn"
                icon={<Activity size={13} />}
                loading={bulkProbeBusy}
                disabled={selectedBoundRouteIds.length === 0}
                onClick={async () => {
                  setBulkProbeBusy(true);
                  try {
                    const res = await api.probeProxies(selectedBoundRouteIds);
                    const okCnt = (res || []).filter((x) => x.ok).length;
                    await refreshState();
                    message.success(
                      `所选 ${selectedBoundRouteIds.length} 条代理测速完成：${okCnt} 条可用`
                    );
                  } catch (e) {
                    message.error(String(e));
                  } finally {
                    setBulkProbeBusy(false);
                  }
                }}
              >
                测速所选代理{selectedBoundRouteIds.length > 0 ? ` (${selectedBoundRouteIds.length})` : ''}
              </Button>
              <Button
                size="small"
                data-testid="bulk-edit-btn"
                icon={<TagIcon size={13} />}
                onClick={() => setBatchModalOpen(true)}
              >
                批量改属性
              </Button>
              <Button
                size="small"
                data-testid="bulk-bookmarks-btn"
                icon={<Bookmark size={13} />}
                onClick={() => setBulkBookmarksOpen(true)}
              >
                批量下发书签
              </Button>
              <Button
                size="small"
                danger
                icon={<Trash2 size={13} />}
                onClick={() => handleDeleteProfiles(selectedProfileIds, false)}
              >
                移入回收站
              </Button>
            </>
          )}
          <Button size="small" type="text" onClick={() => setSelectedProfileIds([])}>
            取消
          </Button>
        </div>
      )}

      {proxyModalIds && proxyModalIds.length > 0 && (
        <Suspense fallback={null}>
          <AssignProxyModal
            key={proxyModalIds.join(',')}
            profileIds={proxyModalIds}
            initialRouteIds={selectedRouteIds}
            isSingleRunning={proxyModalIds.length === 1 && runningMap.has(proxyModalIds[0])}
            routes={routes}
            onClose={() => {
              setProxyModalIds(null);
              setSelectedRouteIds([]);
            }}
            onSuccess={refreshState}
          />
        </Suspense>
      )}

      {batchModalOpen && (
        <Suspense fallback={null}>
          <BatchEditModal
            profileIds={selectedProfileIds}
            projects={bootstrap?.projects ?? []}
            allTagOptions={allTagOptions}
            onClose={() => setBatchModalOpen(false)}
            onSuccess={refreshState}
          />
        </Suspense>
      )}

      {batchCloneSource && (
        <Suspense fallback={null}>
          <BatchCloneModal
            key={batchCloneSource.id}
            sourceProfile={batchCloneSource}
            routes={routes}
            profiles={profiles}
            onClose={() => setBatchCloneSource(null)}
            onSuccess={refreshState}
          />
        </Suspense>
      )}

      {cookieTransferProfile && (
        <Suspense fallback={null}>
          <CookieTransferModal
            sourceProfile={cookieTransferProfile}
            allProfiles={profiles}
            runningMap={runningMap}
            onClose={() => setCookieTransferProfile(null)}
            onTransferred={() => void refreshState()}
          />
        </Suspense>
      )}

      {comparePair && (
        <Suspense fallback={null}>
          <FingerprintCompareModal
            profileAId={comparePair[0]}
            initialProfileBId={comparePair[1]}
            allProfiles={profiles}
            routes={routes}
            detectedEngines={bootstrap?.detectedEngines}
            onClose={() => setComparePair(null)}
            onDifferentiated={refreshState}
          />
        </Suspense>
      )}

      {bulkBookmarksOpen && (
        <Suspense fallback={null}>
          <BulkBookmarksModal
            open={bulkBookmarksOpen}
            profileIds={selectedProfileIds}
            onClose={() => setBulkBookmarksOpen(false)}
            onSuccess={refreshState}
          />
        </Suspense>
      )}

      <Modal
        title={`清空回收站（共 ${counts.trash} 个窗口）？`}
        open={emptyTrashOpen}
        onCancel={() => !emptyTrashBusy && setEmptyTrashOpen(false)}
        transitionName=""
        footer={[
          <Button
            key="cancel"
            disabled={emptyTrashBusy}
            onClick={() => setEmptyTrashOpen(false)}
          >
            取消
          </Button>,
          <Button
            key="confirm"
            type="primary"
            danger
            data-testid="empty-trash-confirm-btn"
            loading={emptyTrashBusy}
            onClick={() => void handleEmptyTrashConfirm()}
          >
            确认彻底清空并释放空间
          </Button>,
        ]}
      >
        <div data-testid="empty-trash-modal" style={{ fontSize: 13, lineHeight: 1.65 }}>
          将永久删除回收站内全部 <strong>{counts.trash}</strong> 个窗口的配置记录，并物理清除对应的独立会话目录（<code>sessions/&lt;id&gt;</code>）与本地 Cookie 缓存以释放磁盘空间。此操作不可撤销。
        </div>
      </Modal>
    </div>
  );
};
