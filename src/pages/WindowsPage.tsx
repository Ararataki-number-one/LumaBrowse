import React, {
  Suspense,
  lazy,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import {
  Activity,
  ArrowDownUp,
  ArrowRightLeft,
  Bookmark,
  Check,
  ChevronLeft,
  ChevronRight,
  Columns3,
  Copy,
  CopyPlus,
  Download,
  Edit3,
  Filter,
  GitCompareArrows,
  Globe,
  GripVertical,
  Info,
  KeyRound,
  Layers,
  LayoutGrid,
  LayoutList,
  MoreVertical,
  Pin,
  Play,
  Plus,
  RefreshCw,
  RotateCcw,
  Search,
  Send,
  Smartphone,
  Square,
  Star,
  Tag as TagIcon,
  Trash2,
  Wifi,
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
import { cn } from '../lib/cn';
import { useAppStore } from '../store/useAppStore';
import { useBatchTaskStore } from '../store/useBatchTaskStore';
import { useSyncUpdaterStore } from '../store/useSyncUpdaterStore';
import {
  COUNTRY_NAMES,
  PROFILE_COLOR_DOTS,
  TAG_PALETTE,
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
  Dialog,
  DropdownMenu,
  Input,
  Popover,
  SegmentedTabs,
  Select,
  Separator,
  Switch,
  Textarea,
  Tooltip,
  toast,
  useAnyDialogOpen,
  type DropdownMenuItem,
} from '../components/ui';
import {
  LiveKernelTrafficCell,
  LivePageCountPill,
  MemoActionCell,
  getPerfCounters,
} from '../components/WindowsCells';
import type { VirtualColumnDef, VirtualTableHandle } from '../components/VirtualWindowsTable';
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

const WARM_TAG_PALETTE = [
  { bg: '#EFE7D8', text: '#5C4D3C' },
  { bg: '#F4E5CE', text: '#8C4A0B' },
  { bg: '#E6EDE3', text: '#355A3B' },
  { bg: '#F7E7CA', text: '#9A5A0A' },
  { bg: '#EFE4DF', text: '#7C443B' },
  { bg: '#F6E1DC', text: '#9F342A' },
  { bg: '#E7ECE7', text: '#345E52' },
];

function formatFreedBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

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
type StatusTab = 'all' | 'favorite' | 'running' | 'trash';
type TableViewMode = 'detailed' | 'compact';

const SORT_STORAGE_KEY = 'luma_windows_sort_v1';
const SAVED_VIEWS_STORAGE_KEY = 'luma_saved_views_v1';
const VIEW_MODE_STORAGE_KEY = 'luma_windows_view_mode_v1';
const PIN_RUNNING_STORAGE_KEY = 'luma_windows_pin_running_v1';

function loadTableViewMode(): TableViewMode {
  try {
    return localStorage.getItem(VIEW_MODE_STORAGE_KEY) === 'compact' ? 'compact' : 'detailed';
  } catch {
    return 'detailed';
  }
}

function loadPinRunning(): boolean {
  try {
    return localStorage.getItem(PIN_RUNNING_STORAGE_KEY) === '1';
  } catch {
    return false;
  }
}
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
      ? parsed.filter(
          (x) => x && typeof x.name === 'string' && x.fields && typeof x.fields === 'object'
        )
      : [];
  } catch {
    return [];
  }
}

function writeLocalSavedViews(views: SavedFilter[]) {
  try {
    localStorage.setItem(SAVED_VIEWS_STORAGE_KEY, JSON.stringify(views));
  } catch {
    // ignore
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

const DEFAULT_COL_WIDTHS: Record<string, number> = {
  code: 188,
  name: 190,
  action: 102,
  kernel: 150,
  note: 84,
  tags: 114,
  project: 78,
  lastUsed: 78,
  other: 88,
};

const KERNEL_SELECT_OPTIONS = [
  { value: 'chromium', label: 'Chromium' },
  { value: 'camoucat', label: 'Camoucat' },
];

const COLOR_SELECT_OPTIONS = PROFILE_COLOR_DOTS.filter((c) => c.id > 0).map((c) => ({
  value: String(c.id),
  label: (
    <span className="inline-flex items-center gap-1.5">
      <span className="h-2.5 w-2.5 rounded-full shrink-0" style={{ background: c.hex }} />
      <span>{c.label}</span>
    </span>
  ),
}));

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
      latestW = Math.round(
        Math.max(80, Math.min(480, startW.current + (ev.clientX - startX.current)))
      );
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

  const bootstrap = useAppStore((s) => s.bootstrap);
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
    [prefs?.columnWidths, savePreferences]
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
      if (q && !getProfileSearchBlob(p).includes(q)) return false;
      return true;
    });
    if (list.length <= 1) return list;
    const shouldSort = sortField !== 'default';
    const shouldPin = pinRunning && statusTab !== 'trash' && runningMap.size > 0;
    if (!shouldSort && !shouldPin) return list;
    const mul = sortDir === 'asc' ? 1 : -1;
    return [...list].sort((a, b) => {
      if (shouldPin) {
        const ra = runningMap.has(a.id) ? 0 : 1;
        const rb = runningMap.has(b.id) ? 0 : 1;
        if (ra !== rb) return ra - rb;
      }
      if (!shouldSort) return 0;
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
    pinRunning,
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

  const handleOpenOrFocus = useCallback(
    async (p: ProfileView) => {
      try {
        if (runningMap.has(p.id)) {
          await api.focusProfile(p.id);
          toast.success(`已前置定位窗口「${p.config.name}」`);
        } else {
          await api.openProfile(p.id);
          toast.success(`正在启动独立内核窗口「${p.config.name}」`);
        }
      } catch (e) {
        toast.error(String(e));
      }
    },
    [runningMap]
  );

  const handleCloseProfile = useCallback(async (p: ProfileView) => {
    await api.closeProfile(p.id);
    toast.success(`已关闭 ${p.config.name}`);
  }, []);

  const handleRestoreSingleProfile = useCallback(
    async (p: ProfileView) => {
      try {
        await optimisticRestoreProfiles([p.id]);
        toast.success(`已恢复窗口「${p.config.name}」`);
      } catch (e) {
        toast.error(String(e));
      }
    },
    [optimisticRestoreProfiles]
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
      toast.success('已更新窗口名称');
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleSaveInlineNote = async (p: ProfileView) => {
    const trimmed = editingNoteVal.trim();
    setEditingNoteId(null);
    if (trimmed === p.config.note) return;
    try {
      await optimisticInlineUpdate({ id: p.id, note: trimmed });
      toast.success('已更新备注');
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleToggleProfileTag = async (p: ProfileView, tag: string) => {
    const exists = p.config.tags.includes(tag);
    const nextTags = exists ? p.config.tags.filter((t) => t !== tag) : [...p.config.tags, tag];
    try {
      await optimisticInlineUpdate({ id: p.id, tags: nextTags });
    } catch (e) {
      toast.error(String(e));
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
      toast.success(`已添加标签「${t}」`);
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleToggleFavorite = useCallback(
    async (p: ProfileView) => {
      try {
        await optimisticInlineUpdate({ id: p.id, favorite: !p.favorite });
      } catch (e) {
        toast.error(String(e));
      }
    },
    [optimisticInlineUpdate]
  );

  const handleToggleRowSelect = useCallback((id: number, checked: boolean) => {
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

  const handleCopySanitized = useCallback(async (text: string, okMsg: string) => {
    try {
      if (isTauriRuntime()) {
        await api.copyToClipboard(text);
      } else if (navigator.clipboard) {
        await navigator.clipboard.writeText(text);
      }
      toast.success(okMsg);
    } catch (e) {
      toast.error(String(e));
    }
  }, []);

  const handleSetProfileColor = useCallback(
    async (p: ProfileView, colorId: number) => {
      try {
        setColorPopoverId(null);
        await optimisticInlineUpdate({ id: p.id, color: colorId });
      } catch (e) {
        toast.error(String(e));
      }
    },
    [optimisticInlineUpdate]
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
        toast.success('已保存窗口自定义排序');
      } catch (e) {
        toast.error(String(e));
      }
    },
    [optimisticReorderProfiles, profiles]
  );

  const handleQuickProxyApply = async (p: ProfileView, directMode = false) => {
    const isRunning = runningMap.has(p.id);
    setQuickProxyBusy(true);
    try {
      if (isRunning) {
        if (directMode) {
          await api.hotSwapProxy(p.id, '', false);
          toast.success(`窗口「${p.config.name}」已零重启切换为直连网络`);
        } else if (quickProxyRouteId) {
          await api.hotSwapProxy(p.id, quickProxyRouteId, true);
          toast.success(`窗口「${p.config.name}」已零重启热切代理线路`);
        } else if (quickProxyCustom.trim()) {
          await api.hotSwapProxy(p.id, quickProxyCustom.trim(), false);
          toast.success(`窗口「${p.config.name}」已零重启热切自定义代理`);
        } else {
          toast.warning('请选择线路或粘贴临时代理地址');
          return;
        }
      } else {
        if (directMode) {
          await api.saveProfile(p.id, { ...p.config, proxy: '' }, 1);
          toast.success('已切换为直连网络');
        } else if (quickProxyRouteId) {
          await api.assignProxiesToProfiles([p.id], [quickProxyRouteId], false, quickProxySyncGeo);
          toast.success('已绑定所选代理线路');
        } else if (quickProxyCustom.trim()) {
          await api.saveProfile(p.id, { ...p.config, proxy: quickProxyCustom.trim() }, 1);
          toast.success('已更新代理地址');
        } else {
          toast.warning('请选择线路或粘贴临时代理地址');
          return;
        }
      }
      setQuickProxyId(null);
      setQuickProxyCustom('');
      await refreshState();
    } catch (e) {
      toast.error(String(e));
    } finally {
      setQuickProxyBusy(false);
    }
  };

  const handleTogglePhoneSync = useCallback(
    async (p: ProfileView) => {
      const next = !p.syncToPhone;
      try {
        await api.syncSetProfileEnabled(p.id, next);
        await Promise.all([refreshState(), useSyncUpdaterStore.getState().refreshSyncStatus()]);
        toast.success(
          next
            ? `已开启「${p.config.name}」同步到手机「电脑互通」`
            : `已取消「${p.config.name}」的手机同步`
        );
      } catch (e) {
        toast.error(String(e));
      }
    },
    [refreshState]
  );

  const handleHandoffToPhone = useCallback(
    async (p: ProfileView) => {
      const peer = useSyncUpdaterStore.getState().syncStatus?.trustedPeers[0];
      if (!peer) {
        setPage('phone-sync');
        toast.info('请先在「手机互联」扫码配对手机端 PocketChat 后再执行接力');
        return;
      }
      try {
        await api.syncPushProfileToPeer(p.id, peer.nodeId, true);
        await Promise.all([refreshState(), useSyncUpdaterStore.getState().refreshSyncStatus()]);
        toast.success(`已将「${p.config.name}」安全接力推送至手机「${peer.name}」`);
      } catch (e) {
        toast.error(`接力到手机失败：${String(e)}`);
      }
    },
    [refreshState, setPage]
  );

  const handlePullFromPhoneAndOpen = useCallback(
    async (p: ProfileView) => {
      const peer = useSyncUpdaterStore.getState().syncStatus?.trustedPeers[0];
      if (peer) {
        try {
          await api.syncPullProfileFromPeer(p.id, peer.nodeId);
          await Promise.all([refreshState(), useSyncUpdaterStore.getState().refreshSyncStatus()]);
          toast.success(`已从手机拉取「${p.config.name}」最新 Cookie 与标签`);
        } catch (e) {
          toast.error(`从手机拉取失败：${String(e)}`);
          return;
        }
      } else {
        await api.syncDismissHandoffNotice(p.id).catch(() => {});
        await refreshState();
        toast.warning('当前无已配对在线手机，已清除提醒并准备打开本机环境');
      }
      await handleOpenOrFocus(p);
    },
    [handleOpenOrFocus, refreshState]
  );

  const handleDismissHandoff = useCallback(
    async (p: ProfileView) => {
      try {
        await api.syncDismissHandoffNotice(p.id);
        await Promise.all([refreshState(), useSyncUpdaterStore.getState().refreshSyncStatus()]);
        toast.info(`已忽略「${p.config.name}」的手机接力提醒`);
      } catch (e) {
        toast.error(String(e));
      }
    },
    [refreshState]
  );

  const handoffPendingProfiles = useMemo(
    () => profiles.filter((p) => !p.archived && p.trashed === 0 && p.phoneHandoffPending),
    [profiles]
  );

  const handleExportProfileBackup = useCallback(async (p: ProfileView) => {
    if (!isTauriRuntime()) {
      toast.info('桌面运行态下将导出 DPAPI 加密单窗口备份文件');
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
      toast.success('已导出 DPAPI 加密单窗口备份');
    } catch (e) {
      toast.error(String(e));
    }
  }, []);

  const handleArrange = async (mode: LayoutMode) => {
    try {
      const n = await api.arrangeWindows(
        mode,
        selectedProfileIds.length > 0 ? selectedProfileIds : undefined
      );
      toast.success(`已排列 ${n} 个运行窗口`);
    } catch (e) {
      toast.error(String(e));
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
        toast.error(`启动 #${id} 失败：${String(e)}`);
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
      detail: cancelled ? `已中止（成功 ${ok} 个）` : '全部启动完成',
    });
    if (ok > 0) toast.success(`已发起启动 ${ok} 个窗口`);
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
    if (ok > 0) toast.success(`已关闭 ${ok} 个运行窗口`);
  };

  const requestDeleteProfiles = useCallback((ids: number[], permanent: boolean) => {
    setDeleteConfirm({ ids, permanent });
  }, []);

  const executeDeleteConfirm = async () => {
    if (!deleteConfirm) return;
    setDeleteConfirmBusy(true);
    try {
      const { ids, permanent } = deleteConfirm;
      if (permanent) {
        const res = await api.purgeTrashedProfiles(ids);
        setSelectedProfileIds(selectedProfileIds.filter((id) => !ids.includes(id)));
        await refreshState();
        toast.success(
          `已彻底删除 ${res.purgedCount} 个窗口，释放 ${formatFreedBytes(res.freedBytes)} 本地磁盘空间`
        );
      } else {
        await optimisticTrashProfiles(ids);
        toast.success('已移入回收站');
      }
      setDeleteConfirm(null);
    } catch (e) {
      toast.error(String(e));
    } finally {
      setDeleteConfirmBusy(false);
    }
  };

  const handlePurgeSingleProfile = useCallback(
    (p: ProfileView) => {
      requestDeleteProfiles([p.id], true);
    },
    [requestDeleteProfiles]
  );

  const handleEmptyTrashConfirm = async () => {
    setEmptyTrashBusy(true);
    try {
      const res = await api.purgeTrashedProfiles();
      setEmptyTrashOpen(false);
      setSelectedProfileIds([]);
      await refreshState();
      toast.success(
        `已清空回收站（${res.purgedCount} 个窗口），释放 ${formatFreedBytes(res.freedBytes)} 本地磁盘空间`
      );
    } catch (e) {
      toast.error(String(e));
    } finally {
      setEmptyTrashBusy(false);
    }
  };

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
          icon: <RotateCcw size={13.5} />,
          run: async () => {
            await optimisticRestoreProfiles([p.id]);
            toast.success(`已恢复窗口「${p.config.name}」`);
          },
        },
        {
          key: 'purge',
          label: '彻底删除',
          danger: true,
          dividerBefore: true,
          icon: <Trash2 size={13.5} />,
          run: () => requestDeleteProfiles([p.id], true),
        },
      ];
    }
    // Streamlined Top 5 high-frequency actions, divider, then advanced actions
    const items: ContextActionItem[] = [
      {
        key: 'open',
        label: isRunning ? '前置聚焦该窗口' : '打开浏览器窗口',
        icon: <Play size={13.5} />,
        run: () => handleOpenOrFocus(p),
      },
    ];
    if (isRunning) {
      items.push({
        key: 'close',
        label: '关闭运行窗口',
        danger: true,
        icon: <Square size={12.5} />,
        run: async () => {
          await api.closeProfile(p.id);
          toast.success(`已关闭 ${p.config.name}`);
        },
      });
    }
    items.push(
      {
        key: 'proxy',
        label: isRunning ? '运行中零重启热切代理' : '快捷绑定 / 切换代理',
        icon: <Globe size={13.5} />,
        run: () => {
          setProxyModalIds([p.id]);
          setSelectedRouteIds(matched ? [matched.id] : []);
        },
      },
      {
        key: 'edit',
        label: '编辑完整指纹配置',
        icon: <Edit3 size={13.5} />,
        run: () => openEditProfile(p.id),
      },
      {
        key: 'cookies',
        label: '账号与 2FA / Cookie',
        icon: <KeyRound size={13.5} />,
        run: () => setInspectorProfileId(p.id, 'accounts'),
      },
      {
        key: 'phone-sync-toggle',
        label: p.syncToPhone ? '取消手机同步' : '同步到手机「电脑互通」',
        icon: <Smartphone size={13.5} />,
        run: () => handleTogglePhoneSync(p),
      },
      {
        key: 'phone-handoff',
        label: '接力到手机（导出 Cookie 交接）',
        icon: <Send size={13.5} />,
        run: () => handleHandoffToPhone(p),
      },
      {
        key: 'batch-clone',
        label: '衍生克隆...',
        icon: <CopyPlus size={13.5} />,
        run: () => setBatchCloneSource(p),
      },
      {
        key: 'inspect',
        label: '查看实时详情 / 标签页',
        dividerBefore: true,
        icon: <Info size={13.5} />,
        run: () => setInspectorProfileId(p.id, isRunning ? 'tabs' : 'overview'),
      },
      {
        key: 'clone',
        label: '快速单克隆',
        icon: <Copy size={13.5} />,
        run: async () => {
          const cloned = await api.cloneProfile(p.id);
          await refreshState();
          toast.success(`已克隆创建「${cloned.config.name}」`);
        },
      },
      {
        key: 'cookie-transfer',
        label: '跨窗同步 Cookie',
        icon: <ArrowRightLeft size={13.5} />,
        run: () => setCookieTransferProfile(p),
      },
      {
        key: 'compare-fp',
        label: '与其他窗口对比指纹',
        icon: <GitCompareArrows size={13.5} />,
        run: () => {
          const other = profiles.find((x) => x.trashed === 0 && !x.archived && x.id !== p.id);
          if (!other) {
            toast.info('至少需要 2 个可用窗口才能进行指纹对比');
            return;
          }
          setComparePair([p.id, other.id]);
        },
      },
      {
        key: 'copy-summary',
        label: '复制脱敏窗口摘要',
        icon: <Copy size={13.5} />,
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
        icon: <Globe size={13.5} />,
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
        icon: <Zap size={13.5} />,
        run: () =>
          handleCopySanitized(
            `http://127.0.0.1:${session.cdpPort}`,
            `已复制 CDP 地址 http://127.0.0.1:${session.cdpPort}`
          ),
      });
    }
    items.push(
      {
        key: 'backup',
        label: '导出 DPAPI 加密备份',
        icon: <Download size={13.5} />,
        run: () => handleExportProfileBackup(p),
      },
      {
        key: 'trash',
        label: '移入回收站',
        danger: true,
        dividerBefore: true,
        icon: <Trash2 size={13.5} />,
        run: () => requestDeleteProfiles([p.id], false),
      }
    );
    return items;
  }, [
    ctxMenu,
    handleCopySanitized,
    handleExportProfileBackup,
    handleHandoffToPhone,
    handleOpenOrFocus,
    handleTogglePhoneSync,
    lookupRoute,
    openEditProfile,
    optimisticRestoreProfiles,
    profiles,
    refreshState,
    requestDeleteProfiles,
    runningMap,
    setInspectorProfileId,
    statusTab,
  ]);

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
        deleteConfirm !== null ||
        comparePair !== null ||
        cookieTransferProfile !== null ||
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
      if (e.ctrlKey || e.altKey || e.metaKey) return;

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
        requestDeleteProfiles([target.id], statusTab === 'trash');
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    batchCloneSource,
    batchModalOpen,
    bulkBookmarksOpen,
    colorPopoverId,
    comparePair,
    cookieTransferProfile,
    ctxMenu,
    deleteConfirm,
    editingNameId,
    editingNoteId,
    emptyTrashOpen,
    filteredProfiles,
    focusedProfileId,
    handleOpenOrFocus,
    handleRestoreSingleProfile,
    openEditProfile,
    proxyModalIds,
    quickProxyId,
    requestDeleteProfiles,
    saveFilterOpen,
    selectedProfileIds,
    setSelectedProfileIds,
    statusTab,
    tagPopoverId,
    virtualAllMode,
  ]);

  const arrangeMenuItems: DropdownMenuItem[] = [
    { key: 'grid', label: '智能网格平铺', onClick: () => void handleArrange('grid') },
    { key: 'cascade', label: '层叠阶梯排列', onClick: () => void handleArrange('cascade') },
    { key: 'split', label: '左右分屏排列', onClick: () => void handleArrange('split') },
    { key: 'div-1', type: 'divider' },
    {
      key: 'close-all',
      danger: true,
      label: '一键关闭全部运行窗口',
      onClick: async () => {
        const n = await api.closeAllProfiles();
        toast.success(`已关闭 ${n} 个窗口`);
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

  const compactView = viewMode === 'compact';
  const showKernel = !compactView && !hiddenCols.has('kernel');
  const showNote = !compactView && !hiddenCols.has('note') && !prefs?.hideNotes;
  const showTags = !compactView && !hiddenCols.has('tags');
  const showProject = !compactView && !hiddenCols.has('project');
  const showLastUsed = !compactView && !hiddenCols.has('lastUsed');

  const popoverFilterCount =
    (tagFilter ? 1 : 0) +
    (kernelFilter ? 1 : 0) +
    (colorFilter !== null ? 1 : 0) +
    (quickFilter ? 1 : 0);

  const rawColsTotalWidth = useMemo(() => {
    let sum = 38 + colWidths.code + colWidths.name + colWidths.action + colWidths.other;
    if (compactView) {
      sum += 276;
    } else {
      if (showKernel) sum += colWidths.kernel;
      if (showNote) sum += colWidths.note;
      if (showTags) sum += colWidths.tags;
      if (showProject) sum += colWidths.project;
      if (showLastUsed) sum += colWidths.lastUsed;
    }
    return sum;
  }, [colWidths, compactView, showKernel, showLastUsed, showNote, showProject, showTags]);

  const needsHorizontalScroll = rawColsTotalWidth > tableWrapWidth + 2;

  const renderSortTitle = useCallback(
    (field: Exclude<SortField, 'default'>, label: string) => {
      const active = sortField === field;
      const arrow = active ? (sortDir === 'asc' ? '↑' : '↓') : '↕';
      return (
        <button
          type="button"
          data-testid={`sort-col-${field}`}
          data-sort-dir={active ? sortDir : ''}
          title={`按「${label}」排序（点击切换升序/降序/默认拖拽序）`}
          onClick={(e) => {
            e.stopPropagation();
            toggleColumnSort(field);
          }}
          className={cn(
            'inline-flex items-center gap-1 font-semibold transition-colors cursor-pointer select-none',
            active ? 'text-accent' : 'text-ink-secondary hover:text-ink'
          )}
        >
          <span>{label}</span>
          <span className="text-[10.5px] opacity-75">{arrow}</span>
        </button>
      );
    },
    [sortDir, sortField, toggleColumnSort]
  );

  const virtualColumns = useMemo<VirtualColumnDef[]>(() => {
    const list: VirtualColumnDef[] = [
      { key: 'code', title: renderSortTitle('id', '编号 / 环境链'), width: colWidths.code },
      { key: 'name', title: renderSortTitle('name', '窗口名称'), width: colWidths.name },
      { key: 'action', title: '操作', width: colWidths.action },
    ];
    if (compactView) {
      list.push({ key: 'proxy', title: '代理与地区', width: 276 });
    } else {
      if (showKernel) list.push({ key: 'kernel', title: '内核与指纹', width: colWidths.kernel });
      if (showNote) list.push({ key: 'note', title: '备注', width: colWidths.note });
      if (showTags) list.push({ key: 'tags', title: '标签', width: colWidths.tags });
      if (showProject) list.push({ key: 'project', title: '项目', width: colWidths.project });
      if (showLastUsed) {
        list.push({
          key: 'lastUsed',
          title: renderSortTitle('lastUsed', '最后打开'),
          width: colWidths.lastUsed,
        });
      }
    }
    list.push({ key: 'other', title: '其他', width: colWidths.other });
    return list;
  }, [colWidths, compactView, renderSortTitle, showKernel, showLastUsed, showNote, showProject, showTags]);

  const allPagedSelected =
    pagedProfiles.length > 0 && pagedProfiles.every((p) => selectedIdSet.has(p.id));
  const somePagedSelected =
    !allPagedSelected && pagedProfiles.some((p) => selectedIdSet.has(p.id));

  const toggleAllPaged = (checked: boolean) => {
    if (checked) {
      const next = new Set(selectedProfileIds);
      for (const p of pagedProfiles) next.add(p.id);
      setSelectedProfileIds(Array.from(next));
    } else {
      const pageSet = new Set(pagedProfiles.map((p) => p.id));
      setSelectedProfileIds(selectedProfileIds.filter((id) => !pageSet.has(id)));
    }
  };

  const getTagStyle = (tagName: string) => {
    const idx = (prefs?.tags?.[tagName] ?? 1) % 7;
    if (isWarm) {
      const wp = WARM_TAG_PALETTE[idx] || WARM_TAG_PALETTE[1];
      return { bg: wp.bg, color: wp.text };
    }
    const pal = TAG_PALETTE[idx] || TAG_PALETTE[1];
    return {
      bg: resolvedDark ? pal.darkBg : pal.bg,
      color: resolvedDark ? pal.darkText : pal.text,
    };
  };

  return (
    <div className="flex flex-1 min-h-0 flex-col gap-2.5 px-4 pt-3 pb-3 overflow-hidden">
      {/* Crash Recovery Banner */}
      {bootstrap?.recovery && bootstrap.recovery.windows.length > 0 && (
        <div
          data-testid="recovery-banner"
          className="flex flex-wrap items-center justify-between gap-2 rounded-[10px] border border-accent/30 bg-accent-soft/60 px-3.5 py-2 text-[12.5px] shrink-0"
        >
          <div className="min-w-0">
            <span className="font-semibold text-ink">
              检测到上次异常退出 · {bootstrap.recovery.windows.length} 个窗口待恢复：
            </span>
            <span className="text-ink-secondary ml-1">
              {bootstrap.recovery.windows
                .map((w) => `${w.name}${w.tabs.length > 0 ? ` (${w.tabs.length} 标签)` : ''}`)
                .join('、')}
            </span>
          </div>
          <div className="flex items-center gap-1.5 shrink-0">
            <Button
              size="xs"
              variant="primary"
              data-testid="recovery-restore-btn"
              onClick={async () => {
                const ids = await api.restoreRecoverySession();
                await refreshState();
                toast.success(`已恢复 ${ids.length} 个窗口会话及标签页`);
              }}
            >
              一键恢复会话
            </Button>
            <Button
              size="xs"
              variant="outline"
              data-testid="recovery-dismiss-btn"
              onClick={async () => {
                await api.dismissRecovery();
                await refreshState();
                toast.info('已清理上次恢复快照');
              }}
            >
              忽略
            </Button>
          </div>
        </div>
      )}

      {/* Anti-Collision Phone Handoff Pull Banner (non-blocking amber alert) */}
      {handoffPendingProfiles.length > 0 && statusTab !== 'trash' && (
        <div
          data-testid="phone-handoff-banner"
          className="flex flex-wrap items-center justify-between gap-2 rounded-[10px] border border-warning/35 bg-warning-soft/75 px-3.5 py-2 text-[12.5px] shrink-0"
        >
          <div className="flex items-center gap-2 min-w-0">
            <Smartphone className="h-4 w-4 text-warning shrink-0" />
            <div className="min-w-0">
              <span className="font-semibold text-ink">
                「{handoffPendingProfiles[0].config.name}」
                {handoffPendingProfiles.length > 1
                  ? `等 ${handoffPendingProfiles.length} 个环境`
                  : ''}
              </span>
              <span className="text-ink-secondary ml-1">
                刚在手机端使用，建议先拉取最新 Cookie 与标签后再打开，避免同 Cookie 撞号
              </span>
            </div>
          </div>
          <div className="flex items-center gap-1.5 shrink-0">
            <Button
              size="xs"
              variant="soft"
              data-testid="handoff-pull-open-btn"
              onClick={() => void handlePullFromPhoneAndOpen(handoffPendingProfiles[0])}
            >
              立即拉取并打开
            </Button>
            <Button
              size="xs"
              variant="outline"
              data-testid="handoff-dismiss-btn"
              onClick={() => void handleDismissHandoff(handoffPendingProfiles[0])}
            >
              忽略提醒
            </Button>
          </div>
        </div>
      )}

      {/* Layer 1: Segmented Status Tabs + Saved Views + Compact Tool Strip */}
      <div className="flex flex-wrap items-center justify-between gap-2 shrink-0">
        <div className="flex flex-wrap items-center gap-2 min-w-0">
          <SegmentedTabs
            aria-label="窗口状态分组"
            value={statusTab}
            onValueChange={(v) => {
              setStatusTab(v as StatusTab);
              setSelectedProfileIds([]);
              setCurrentPage(1);
            }}
            items={[
              { value: 'all', label: '全部窗口', badge: counts.all, 'data-testid': 'tab-all' },
              { value: 'favorite', label: '收藏', badge: counts.favorite, 'data-testid': 'tab-favorite' },
              { value: 'running', label: '已打开', badge: counts.running, 'data-testid': 'tab-running' },
              { value: 'trash', label: '回收站', badge: counts.trash, 'data-testid': 'tab-trash' },
            ]}
          />

          {savedFilters.length > 0 && (
            <div data-testid="saved-filters-bar" className="flex flex-wrap items-center gap-1">
              {savedFilters.map((sf) => {
                const active = isSavedFilterActive(sf);
                return (
                  <span
                    key={sf.name}
                    role="button"
                    tabIndex={0}
                    data-testid={`saved-filter-pill-${sf.name}`}
                    onClick={() => handleApplySavedFilter(sf)}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter' || e.key === ' ') handleApplySavedFilter(sf);
                    }}
                    className={cn(
                      'inline-flex h-6 items-center gap-1 rounded-[7px] border px-2 text-[11.5px] font-medium cursor-pointer transition-colors',
                      active
                        ? 'bg-accent-soft border-accent/35 text-accent'
                        : 'bg-subtle border-hairline text-ink-secondary hover:bg-hover hover:text-ink'
                    )}
                  >
                    <Bookmark className="h-3 w-3 shrink-0" />
                    <span className="max-w-[96px] truncate">{sf.name}</span>
                    <button
                      type="button"
                      aria-label={`删除视图 ${sf.name}`}
                      data-testid={`saved-filter-delete-${sf.name}`}
                      onClick={(e) => {
                        e.stopPropagation();
                        void handleDeleteSavedFilter(sf.name);
                      }}
                      className="inline-flex opacity-65 hover:opacity-100 cursor-pointer"
                    >
                      <X className="h-2.5 w-2.5" />
                    </button>
                  </span>
                );
              })}
            </div>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-1.5 shrink-0">
          {statusTab !== 'trash' && (
            <Button
              size="sm"
              variant="secondary"
              data-testid="quick-create-btn"
              onClick={handleQuickCreate}
            >
              <Zap className="h-3.5 w-3.5 text-accent" />
              <span>快速创建</span>
            </Button>
          )}
          {statusTab === 'trash' && counts.trash > 0 && (
            <Button
              size="sm"
              variant="danger-outline"
              data-testid="empty-trash-btn"
              onClick={() => setEmptyTrashOpen(true)}
            >
              <Trash2 className="h-3.5 w-3.5" />
              <span>清空回收站</span>
            </Button>
          )}
          {statusTab !== 'trash' && (
            <>
              <Tooltip
                content={
                  compactView
                    ? '当前为简洁视图（点击切换为详细多列视图）'
                    : '切换为简洁视图（仅显示名称、操作与代理状态）'
                }
              >
                <Button
                  size="sm"
                  variant={compactView ? 'soft' : 'outline'}
                  data-testid="table-view-mode-toggle"
                  data-view-mode={viewMode}
                  onClick={toggleViewMode}
                >
                  <LayoutList className="h-3.5 w-3.5" />
                  <span className="hidden lg:inline">{compactView ? '简洁' : '详细'}</span>
                </Button>
              </Tooltip>
              <Tooltip
                content={
                  pinRunning
                    ? '已开启运行中置顶（点击关闭）'
                    : '开启后所有运行中窗口自动排在列表最顶部'
                }
              >
                <Button
                  size="sm"
                  variant={pinRunning ? 'soft' : 'outline'}
                  data-testid="pin-running-toggle"
                  data-pinned={pinRunning ? '1' : '0'}
                  onClick={togglePinRunning}
                >
                  <Pin className="h-3.5 w-3.5" />
                  <span className="hidden xl:inline">运行置顶</span>
                </Button>
              </Tooltip>
            </>
          )}
          <DropdownMenu
            items={arrangeMenuItems}
            trigger={
              <Button size="sm" variant="outline" aria-label="排列运行窗口">
                <LayoutGrid className="h-3.5 w-3.5" />
                <span className="hidden lg:inline">排列</span>
              </Button>
            }
          />
          <Popover
            open={colSettingsOpen}
            onOpenChange={setColSettingsOpen}
            align="end"
            trigger={
              <Button size="sm" variant="outline" aria-label="列设置">
                <Columns3 className="h-3.5 w-3.5" />
                <span className="hidden xl:inline">列设置</span>
              </Button>
            }
            content={
              <div className="w-[186px] flex flex-col gap-2">
                <div className="text-[12px] font-semibold text-ink">自定义列表列与密度</div>
                <div className="flex flex-col gap-1.5">
                  {toggleableColumns.map((col) => (
                    <label
                      key={col.key}
                      className="flex items-center gap-2 text-[12.5px] text-ink-secondary cursor-pointer select-none"
                    >
                      <Checkbox
                        checked={!hiddenCols.has(col.key)}
                        onCheckedChange={() => toggleColumnVisibility(col.key)}
                      />
                      <span>{col.label}</span>
                    </label>
                  ))}
                </div>
                <Separator />
                <div className="flex items-center justify-between text-[12px] text-ink-secondary">
                  <span>紧凑行高</span>
                  <Switch
                    size="sm"
                    aria-label="切换紧凑行高"
                    checked={Boolean(prefs?.compact)}
                    onCheckedChange={(v) => void savePreferences({ compact: v })}
                  />
                </div>
                <Button
                  size="xs"
                  variant="outline"
                  className="w-full"
                  onClick={() => {
                    setLocalWidths({});
                    void savePreferences({ columnWidths: {} });
                    toast.success('已重置全部列宽');
                  }}
                >
                  重置全部列宽
                </Button>
              </div>
            }
          />
          <Tooltip
            content={
              virtualAllMode
                ? '当前已开启全量连续滚动（点击切回分页）'
                : '启用 1,000+ 窗口全量虚拟滚动模式'
            }
          >
            <Button
              size="sm"
              variant={virtualAllMode ? 'soft' : 'outline'}
              data-testid="virtual-scroll-toggle"
              onClick={() => void savePreferences({ perPage: virtualAllMode ? 20 : 0 })}
            >
              <Layers className="h-3.5 w-3.5" />
              <span className="hidden lg:inline">{virtualAllMode ? '虚拟滚动中' : '虚拟滚动'}</span>
            </Button>
          </Tooltip>
          <Tooltip content="刷新实时状态">
            <Button
              size="icon-sm"
              variant="outline"
              aria-label="刷新实时状态"
              onClick={() => void refreshState()}
            >
              <RefreshCw className="h-3.5 w-3.5" />
            </Button>
          </Tooltip>
        </div>
      </div>

      {/* Layer 2: Single Crisp Edge Control Row (Search + Project + Aggregated Filter Popover + Inline Alerts + Sort) */}
      <div className="flex flex-wrap items-center gap-1.5 shrink-0">
        <Input
          size="sm"
          clearable
          data-testid="windows-search-input"
          leading={<Search className="h-3.5 w-3.5" />}
          placeholder="搜索窗口名称、编号、备注或标签..."
          containerClassName="w-[216px] sm:w-[244px]"
          value={search}
          onChange={(e) => {
            setSearch(e.target.value);
            setCurrentPage(1);
          }}
        />
        <Select
          size="sm"
          allowClear
          placeholder="全部项目"
          aria-label="按项目筛选"
          className="w-[132px]"
          value={
            activeProjectFilter === null
              ? null
              : activeProjectFilter === ''
                ? '__default__'
                : activeProjectFilter
          }
          onValueChange={(v) => {
            setActiveProjectFilter(v === null ? null : v === '__default__' ? '' : v);
            setCurrentPage(1);
          }}
          options={projectSelectOptions}
        />

        {statusTab !== 'trash' && (
          <Popover
            open={filterPopoverOpen}
            onOpenChange={setFilterPopoverOpen}
            align="start"
            trigger={
              <Button
                size="sm"
                variant={popoverFilterCount > 0 ? 'soft' : 'outline'}
                data-testid="filter-popover-btn"
              >
                <Filter className="h-3.5 w-3.5" />
                <span>
                  筛选{popoverFilterCount > 0 ? ` (${popoverFilterCount})` : ''}
                </span>
              </Button>
            }
            content={
              <div
                data-testid="filter-popover-panel"
                className="w-[336px] flex flex-col gap-3"
                onClick={(e) => e.stopPropagation()}
              >
                <div className="flex items-center justify-between">
                  <span className="text-[12.5px] font-semibold text-ink">多维筛选</span>
                  {hasActiveFilters && (
                    <button
                      type="button"
                      onClick={() => {
                        resetAllFilters();
                        setFilterPopoverOpen(false);
                      }}
                      className="text-[11.5px] text-accent hover:underline cursor-pointer"
                    >
                      清空全部
                    </button>
                  )}
                </div>

                <div className="grid grid-cols-3 gap-2">
                  <div className="flex flex-col gap-1">
                    <span className="text-[11px] text-ink-muted">标签</span>
                    <Select
                      size="sm"
                      allowClear
                      placeholder="全部标签"
                      aria-label="按标签筛选"
                      className="w-full"
                      value={tagFilter || null}
                      onValueChange={(v) => {
                        setTagFilter(v || '');
                        setCurrentPage(1);
                      }}
                      options={tagSelectOptions}
                    />
                  </div>
                  <div className="flex flex-col gap-1">
                    <span className="text-[11px] text-ink-muted">内核</span>
                    <Select
                      size="sm"
                      allowClear
                      placeholder="全部内核"
                      aria-label="按内核筛选"
                      className="w-full"
                      value={kernelFilter || null}
                      onValueChange={(v) => {
                        setKernelFilter(v || '');
                        setCurrentPage(1);
                      }}
                      options={KERNEL_SELECT_OPTIONS}
                    />
                  </div>
                  <div className="flex flex-col gap-1">
                    <span className="text-[11px] text-ink-muted">色标</span>
                    <Select
                      size="sm"
                      allowClear
                      data-testid="color-filter-select"
                      placeholder="全部色标"
                      aria-label="按色标筛选"
                      className="w-full"
                      value={colorFilter !== null ? String(colorFilter) : null}
                      onValueChange={(v) => {
                        setColorFilter(v ? Number(v) : null);
                        setCurrentPage(1);
                      }}
                      options={COLOR_SELECT_OPTIONS}
                    />
                  </div>
                </div>

                <Separator />

                <div className="flex flex-col gap-1.5">
                  <span className="text-[11px] text-ink-muted">快捷状态</span>
                  <div data-testid="quick-filter-bar" className="flex flex-wrap items-center gap-1.5">
                    {(
                      [
                        {
                          key: 'running',
                          label: '运行中',
                          count: qfCounts.running,
                          dot: qfCounts.running > 0,
                        },
                        { key: 'direct', label: '无代理直连', count: qfCounts.direct },
                        {
                          key: 'proxy_err',
                          label: '代理异常',
                          count: qfCounts.proxy_err,
                          danger: qfCounts.proxy_err > 0,
                        },
                        { key: 'today', label: '今日打开', count: qfCounts.today },
                        { key: 'favorite', label: '已标星', count: qfCounts.favorite },
                      ] as const
                    ).map((chip) => {
                      const active = quickFilter === chip.key;
                      const isWarn = 'danger' in chip && chip.danger;
                      return (
                        <button
                          key={chip.key}
                          type="button"
                          data-testid={`qf-chip-${chip.key}`}
                          data-active={active ? '1' : '0'}
                          onClick={() => {
                            setCurrentPage(1);
                            setQuickFilter((cur) => (cur === chip.key ? '' : chip.key));
                          }}
                          className={cn(
                            'inline-flex h-6 items-center gap-1.5 rounded-full border px-2.5 text-[11.5px] font-medium transition-colors cursor-pointer select-none',
                            active
                              ? 'bg-accent-soft border-accent/35 text-accent'
                              : isWarn
                                ? 'bg-danger-soft/75 border-danger/35 text-danger hover:bg-danger-soft'
                                : 'bg-subtle border-hairline text-ink-secondary hover:bg-hover hover:text-ink'
                          )}
                        >
                          {'dot' in chip && chip.dot && (
                            <span className="h-1.5 w-1.5 rounded-full bg-success" />
                          )}
                          <span>{chip.label}</span>
                          <span className="tabular-nums opacity-75">{chip.count}</span>
                        </button>
                      );
                    })}
                  </div>
                </div>
              </div>
            }
          />
        )}

        {/* Inline alert chip when broken proxies exist */}
        {statusTab !== 'trash' && qfCounts.proxy_err > 0 && quickFilter !== 'proxy_err' && (
          <button
            type="button"
            data-testid="inline-proxy-err-chip"
            onClick={() => {
              setCurrentPage(1);
              setQuickFilter('proxy_err');
            }}
            className="inline-flex h-7 items-center gap-1.5 rounded-[7px] bg-danger-soft border border-danger/35 px-2 text-[11.5px] font-semibold text-danger hover:brightness-95 transition-all cursor-pointer tabular-nums"
          >
            <span className="h-1.5 w-1.5 rounded-full bg-danger" />
            <span>代理异常 {qfCounts.proxy_err}</span>
          </button>
        )}

        {/* Inline removable active filter pills */}
        {statusTab !== 'trash' && hasActiveFilters && (
          <div className="flex flex-wrap items-center gap-1">
            {quickFilter && (
              <span
                data-testid="active-filter-quick"
                className="inline-flex h-6 items-center gap-1 rounded-[6px] bg-accent-soft px-2 text-[11px] font-medium text-accent"
              >
                {quickFilter === 'running'
                  ? '状态:运行中'
                  : quickFilter === 'direct'
                    ? '状态:直连'
                    : quickFilter === 'proxy_err'
                      ? '状态:代理异常'
                      : quickFilter === 'today'
                        ? '状态:今日打开'
                        : '状态:已标星'}
                <button
                  type="button"
                  aria-label="清除状态筛选"
                  onClick={() => setQuickFilter('')}
                  className="cursor-pointer"
                >
                  <X className="h-2.5 w-2.5" />
                </button>
              </span>
            )}
            {activeProjectFilter !== null && (
              <span
                data-testid="active-filter-project"
                className="inline-flex h-6 items-center gap-1 rounded-[6px] bg-accent-soft px-2 text-[11px] font-medium text-accent"
              >
                项目:{activeProjectFilter || '默认项目'}
                <button
                  type="button"
                  aria-label="清除项目筛选"
                  onClick={() => setActiveProjectFilter(null)}
                  className="cursor-pointer"
                >
                  <X className="h-2.5 w-2.5" />
                </button>
              </span>
            )}
            {tagFilter && (
              <span
                data-testid="active-filter-tag"
                className="inline-flex h-6 items-center gap-1 rounded-[6px] bg-accent-soft px-2 text-[11px] font-medium text-accent"
              >
                标签:{tagFilter}
                <button
                  type="button"
                  aria-label="清除标签筛选"
                  onClick={() => setTagFilter('')}
                  className="cursor-pointer"
                >
                  <X className="h-2.5 w-2.5" />
                </button>
              </span>
            )}
            {kernelFilter && (
              <span
                data-testid="active-filter-kernel"
                className="inline-flex h-6 items-center gap-1 rounded-[6px] bg-accent-soft px-2 text-[11px] font-medium text-accent"
              >
                内核:{kernelFilter}
                <button
                  type="button"
                  aria-label="清除内核筛选"
                  onClick={() => setKernelFilter('')}
                  className="cursor-pointer"
                >
                  <X className="h-2.5 w-2.5" />
                </button>
              </span>
            )}
            {colorFilter !== null && (
              <span
                data-testid="active-filter-color"
                className="inline-flex h-6 items-center gap-1 rounded-[6px] bg-accent-soft px-2 text-[11px] font-medium text-accent"
              >
                色标:{getProfileColorDot(colorFilter).label}
                <button
                  type="button"
                  aria-label="清除色标筛选"
                  onClick={() => setColorFilter(null)}
                  className="cursor-pointer"
                >
                  <X className="h-2.5 w-2.5" />
                </button>
              </span>
            )}
            {search.trim() && (
              <span
                data-testid="active-filter-search"
                className="inline-flex h-6 items-center gap-1 rounded-[6px] bg-accent-soft px-2 text-[11px] font-medium text-accent"
              >
                搜:{search.trim()}
                <button
                  type="button"
                  aria-label="清除搜索关键词"
                  onClick={() => setSearch('')}
                  className="cursor-pointer"
                >
                  <X className="h-2.5 w-2.5" />
                </button>
              </span>
            )}
            <Popover
              open={saveFilterOpen}
              onOpenChange={setSaveFilterOpen}
              align="start"
              trigger={
                <Button size="xs" variant="outline" data-testid="save-filter-btn">
                  <Bookmark className="h-3 w-3" />
                  <span>保存筛选</span>
                </Button>
              }
              content={
                <div className="flex items-center gap-1.5 w-[238px]">
                  <Input
                    size="sm"
                    autoFocus
                    data-testid="save-filter-name-input"
                    placeholder="输入筛选视图名称"
                    value={filterNameInput}
                    onChange={(e) => setFilterNameInput(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') void handleSaveFilterView();
                    }}
                  />
                  <Button size="sm" variant="primary" onClick={() => void handleSaveFilterView()}>
                    保存
                  </Button>
                </div>
              }
            />
            <button
              type="button"
              data-testid="reset-all-filters-btn"
              onClick={resetAllFilters}
              className="text-[11.5px] font-medium text-ink-secondary hover:text-accent underline-offset-2 hover:underline px-1 cursor-pointer"
            >
              重置筛选
            </button>
          </div>
        )}

        {/* Right-aligned Sort Control (+ Save Filter when sort-only is active) */}
        <div className="ml-auto flex items-center gap-1.5">
          {statusTab !== 'trash' && !hasActiveFilters && sortField !== 'default' && (
            <Popover
              open={saveFilterOpen}
              onOpenChange={setSaveFilterOpen}
              align="end"
              trigger={
                <Button size="xs" variant="outline" data-testid="save-filter-btn">
                  <Bookmark className="h-3 w-3" />
                  <span>保存视图</span>
                </Button>
              }
              content={
                <div className="flex items-center gap-1.5 w-[238px]">
                  <Input
                    size="sm"
                    autoFocus
                    data-testid="save-filter-name-input"
                    placeholder="输入筛选视图名称"
                    value={filterNameInput}
                    onChange={(e) => setFilterNameInput(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') void handleSaveFilterView();
                    }}
                  />
                  <Button size="sm" variant="primary" onClick={() => void handleSaveFilterView()}>
                    保存
                  </Button>
                </div>
              }
            />
          )}
          {sortField !== 'default' && (
            <button
              type="button"
              data-testid="sort-reset-default-btn"
              title="点击恢复自定义拖拽顺序"
              onClick={() => updateSort({ field: 'default', dir: 'asc' })}
              className="inline-flex h-6 items-center gap-1 rounded-[6px] bg-accent-soft border border-accent/30 px-2 text-[11px] font-medium text-accent hover:brightness-95 cursor-pointer"
            >
              <span>
                {SORT_LABELS[sortField]} {sortDir === 'asc' ? '↑' : '↓'}
              </span>
              <X className="h-3 w-3" />
            </button>
          )}
          <Select
            size="sm"
            aria-label="排序方式"
            data-testid="sort-field-select"
            className="w-[108px]"
            value={sortField}
            onValueChange={(v) => {
              if (!v) return;
              updateSort({
                field: v as SortField,
                dir: v === 'lastUsed' || v === 'created' ? 'desc' : 'asc',
              });
            }}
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

      {/* Main Data Surface: Virtualized Table OR Clean Semantic Pagination Table */}
      <div ref={tableWrapRef} className="luma-table-wrap relative flex flex-1 min-h-0 flex-col overflow-hidden">
        {guideLeft !== null && (
          <div
            style={{ left: guideLeft }}
            className="pointer-events-none absolute top-0 bottom-0 z-30 w-px bg-accent"
          />
        )}

        {virtualAllMode ? (
          <Suspense
            fallback={
              <div className="flex-1 rounded-[10px] border border-hairline bg-subtle/30" />
            }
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
                    pagedProfiles.map((p) => {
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
                      const checked = selectedIdSet.has(p.id);
                      const focused = focusedProfileId === p.id;
                      const dotMeta = getProfileColorDot(p.color);
                      const fp = p.config.fingerprint;
                      const isQuickProxyOpen = quickProxyId === p.id;
                      const isEditingName = editingNameId === p.id;
                      const isNoteOpen = editingNoteId === p.id;
                      const isTagOpen = tagPopoverId === p.id;
                      const noteLines = p.config.note ? p.config.note.split('\n') : [];
                      const { visible: visibleTags, extra: extraTags } = fitVisibleTags(
                        p.config.tags,
                        colWidths.tags
                      );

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
                                  {session?.bridge
                                    ? session.bridge.mode.toUpperCase()
                                    : p.proxyDisplay
                                      ? '已绑定'
                                      : '直连'}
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
                            dragOverProfileId === p.id &&
                              draggingProfileId !== p.id &&
                              'border-t-2 border-t-accent'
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
                                  p.favorite
                                    ? 'text-warning'
                                    : 'text-ink-muted/70 hover:text-warning'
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
                                    className={cn(
                                      'luma-color-dot-trigger',
                                      p.color > 0 && 'has-color'
                                    )}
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
                                            active
                                              ? 'border-accent bg-accent-soft'
                                              : 'border-transparent hover:bg-hover'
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
                                          p.phoneHandoffPending
                                            ? 'text-warning'
                                            : 'text-ink-muted'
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
                                initialTabsCount={session?.tabsCount ?? 0}
                                initialBridge={session?.bridge ?? null}
                                detectedEngines={bootstrap?.detectedEngines}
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
                                    <span className="truncate flex-1 min-w-0">
                                      {noteLines[0] || '添加备注...'}
                                    </span>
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
                                          <span className="font-semibold text-ink">
                                            运营交接备注（支持多行）
                                          </span>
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
                                            } else if (
                                              e.key === 'Enter' &&
                                              (!e.shiftKey || e.ctrlKey || e.metaKey)
                                            ) {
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
                                            <Button
                                              size="xs"
                                              variant="outline"
                                              onClick={() => setEditingNoteId(null)}
                                            >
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
                                                    !has &&
                                                      'bg-subtle border-hairline text-ink-secondary hover:bg-hover'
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
                    })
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
        )}
      </div>

      {/* Commercial Row Context Menu (Viewport-Clamped Frosted Glass) */}
      {ctxMenu && (
        <div
          data-testid="row-context-menu"
          role="menu"
          style={{ left: ctxMenu.x, top: ctxMenu.y }}
          onClick={(e) => e.stopPropagation()}
          className="luma-glass-popover fixed z-[1400] w-[224px] max-h-[calc(100vh-24px)] overflow-y-auto rounded-[11px] border border-strong p-1 text-ink"
        >
          <div className="flex items-center gap-1.5 px-2.5 py-1.5 border-b border-hairline text-[11.5px] mb-1">
            <span className="tabular-nums font-semibold text-accent shrink-0">
              {formatProfileCode(ctxMenu.profile.id)}
            </span>
            <span className="truncate font-medium text-ink">{ctxMenu.profile.config.name}</span>
          </div>
          {statusTab !== 'trash' && (
            <div className="flex items-center justify-between px-2 py-1 pb-1.5 border-b border-hairline mb-1">
              {PROFILE_COLOR_DOTS.map((c) => {
                const active = (ctxMenu.profile.color || 0) === c.id;
                return (
                  <Tooltip key={c.id} content={c.label}>
                    <button
                      type="button"
                      data-testid={`ctx-color-dot-${c.id}`}
                      aria-label={c.label}
                      onClick={() => {
                        const prof = ctxMenu.profile;
                        setCtxMenu(null);
                        void handleSetProfileColor(prof, c.id);
                      }}
                      className={cn(
                        'inline-flex h-5 w-5 items-center justify-center rounded-full border transition-transform hover:scale-110 cursor-pointer',
                        active ? 'border-accent bg-accent-soft' : 'border-transparent hover:bg-hover'
                      )}
                    >
                      <span
                        className="h-2.5 w-2.5 rounded-full"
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
              {act.dividerBefore && <div className="my-1 mx-1 h-px bg-hairline" />}
              <button
                type="button"
                role="menuitem"
                data-testid={`ctx-item-${act.key}`}
                onMouseEnter={() => setCtxActiveIdx(idx)}
                onClick={() => {
                  setCtxMenu(null);
                  void act.run();
                }}
                className={cn(
                  'flex w-full items-center gap-2 rounded-[7px] px-2.5 py-1.5 text-left text-[12px] cursor-pointer transition-colors',
                  act.danger
                    ? idx === ctxActiveIdx
                      ? 'bg-danger-soft text-danger'
                      : 'text-danger hover:bg-danger-soft'
                    : idx === ctxActiveIdx
                      ? 'bg-hover text-ink'
                      : 'text-ink hover:bg-hover'
                )}
              >
                <span className="shrink-0 opacity-80">{act.icon}</span>
                <span className="truncate">{act.label}</span>
              </button>
            </React.Fragment>
          ))}
        </div>
      )}

      {/* Frosted Glass Floating Dock Bulk Action Bar (centered over <main>, auto-hidden when ANY Dialog is open) */}
      {selectedProfileIds.length > 0 && !anyDialogOpen && (
        <div
          data-testid="bulk-action-bar"
          className={cn(
            'luma-bulk-bar luma-glass-dock fixed bottom-[68px] z-[1050] -translate-x-1/2 flex flex-nowrap items-center gap-1.5 rounded-[13px] border border-strong px-3 py-1.5 max-w-[calc(100vw-240px)] overflow-x-auto transition-[left] duration-180 ease-[var(--luma-ease)]',
            sidebarCollapsed ? 'left-[calc(50%+30px)]' : 'left-[calc(50%+107px)]'
          )}
        >
          <span className="tabular-nums px-1 text-[12.5px] font-semibold text-ink whitespace-nowrap">
            已选 {selectedProfileIds.length} 项
          </span>
          <Separator orientation="vertical" />
          {statusTab === 'trash' ? (
            <>
              <Button
                size="xs"
                variant="primary"
                onClick={async () => {
                  await optimisticRestoreProfiles(selectedProfileIds);
                  toast.success('已批量恢复所选窗口');
                }}
              >
                <RotateCcw className="h-3 w-3" />
                <span>批量恢复</span>
              </Button>
              <Button
                size="xs"
                variant="danger-outline"
                onClick={() => requestDeleteProfiles(selectedProfileIds, true)}
              >
                <Trash2 className="h-3 w-3" />
                <span>彻底删除</span>
              </Button>
            </>
          ) : (
            <>
              <Button size="xs" variant="primary" onClick={() => void handleBatchOpen()}>
                <Play className="h-3 w-3" />
                <span>批量打开</span>
              </Button>
              <Button size="xs" variant="outline" onClick={() => void handleBatchClose()}>
                <Square className="h-2.5 w-2.5" />
                <span>批量关闭</span>
              </Button>
              {selectedProfileIds.length === 2 && (
                <Button
                  size="xs"
                  variant="outline"
                  data-testid="bulk-compare-fp-btn"
                  className="border-accent/40 text-accent hover:bg-accent-soft"
                  onClick={() => setComparePair([selectedProfileIds[0], selectedProfileIds[1]])}
                >
                  <GitCompareArrows className="h-3 w-3" />
                  <span>对比指纹</span>
                </Button>
              )}
              <Button
                size="xs"
                variant="outline"
                data-testid="bulk-assign-proxy-btn"
                onClick={() => {
                  setProxyModalIds([...selectedProfileIds]);
                  setSelectedRouteIds([]);
                }}
              >
                <Globe className="h-3 w-3" />
                <span>分配代理</span>
              </Button>
              <Button
                size="xs"
                variant="outline"
                data-testid="bulk-probe-proxies-btn"
                loading={bulkProbeBusy}
                disabled={selectedBoundRouteIds.length === 0}
                onClick={async () => {
                  setBulkProbeBusy(true);
                  try {
                    const res = await api.probeProxies(selectedBoundRouteIds);
                    const okCnt = (res || []).filter((x) => x.ok).length;
                    await refreshState();
                    toast.success(
                      `所选 ${selectedBoundRouteIds.length} 条代理测速完成：${okCnt} 条可用`
                    );
                  } catch (e) {
                    toast.error(String(e));
                  } finally {
                    setBulkProbeBusy(false);
                  }
                }}
              >
                <Activity className="h-3 w-3" />
                <span>
                  测速代理
                  {selectedBoundRouteIds.length > 0 ? ` (${selectedBoundRouteIds.length})` : ''}
                </span>
              </Button>
              <Button
                size="xs"
                variant="outline"
                data-testid="bulk-edit-btn"
                onClick={() => setBatchModalOpen(true)}
              >
                <TagIcon className="h-3 w-3" />
                <span>批量改属性</span>
              </Button>
              <Button
                size="xs"
                variant="outline"
                data-testid="bulk-bookmarks-btn"
                onClick={() => setBulkBookmarksOpen(true)}
              >
                <Bookmark className="h-3 w-3" />
                <span>批量书签</span>
              </Button>
              <Button
                size="xs"
                variant="danger-outline"
                onClick={() => requestDeleteProfiles(selectedProfileIds, false)}
              >
                <Trash2 className="h-3 w-3" />
                <span>移入回收站</span>
              </Button>
            </>
          )}
          <Button size="xs" variant="ghost" onClick={() => setSelectedProfileIds([])}>
            取消
          </Button>
        </div>
      )}

      {/* Lazy Modals */}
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

      {/* Confirm Trash / Permanent Delete Dialog */}
      <Dialog
        open={Boolean(deleteConfirm)}
        onOpenChange={(open) => {
          if (!open && !deleteConfirmBusy) setDeleteConfirm(null);
        }}
        width={440}
        data-testid="delete-confirm-dialog"
        title={
          deleteConfirm?.permanent
            ? `彻底删除 ${deleteConfirm.ids.length} 个窗口？`
            : `将 ${deleteConfirm?.ids.length ?? 0} 个窗口移入回收站？`
        }
        footer={
          <>
            <Button
              variant="outline"
              disabled={deleteConfirmBusy}
              onClick={() => setDeleteConfirm(null)}
            >
              取消
            </Button>
            <Button
              variant="danger"
              data-testid="delete-confirm-ok-btn"
              loading={deleteConfirmBusy}
              onClick={() => void executeDeleteConfirm()}
            >
              {deleteConfirm?.permanent ? '彻底删除并释放空间' : '移入回收站'}
            </Button>
          </>
        }
      >
        <div className="text-[13px] leading-relaxed text-ink-secondary">
          {deleteConfirm?.permanent
            ? '彻底删除会物理清除对应的独立浏览器会话目录与 Cookie 缓存，释放磁盘空间，操作不可恢复。'
            : '移入回收站后可随时一键恢复。'}
        </div>
      </Dialog>

      {/* Confirm Empty Trash Dialog */}
      <Dialog
        open={emptyTrashOpen}
        onOpenChange={(open) => {
          if (!open && !emptyTrashBusy) setEmptyTrashOpen(false);
        }}
        width={460}
        data-testid="empty-trash-modal"
        title={`清空回收站（共 ${counts.trash} 个窗口）？`}
        footer={
          <>
            <Button
              variant="outline"
              disabled={emptyTrashBusy}
              onClick={() => setEmptyTrashOpen(false)}
            >
              取消
            </Button>
            <Button
              variant="danger"
              data-testid="empty-trash-confirm-btn"
              loading={emptyTrashBusy}
              onClick={() => void handleEmptyTrashConfirm()}
            >
              确认彻底清空并释放空间
            </Button>
          </>
        }
      >
        <div className="text-[13px] leading-relaxed text-ink-secondary">
          将永久删除回收站内全部 <strong className="text-ink">{counts.trash}</strong> 个窗口的配置记录，并物理清除对应的独立会话目录（
          <code className="rounded bg-subtle px-1 py-0.5 font-mono text-[11.5px]">
            sessions/&lt;id&gt;
          </code>
          ）与本地 Cookie 缓存以释放磁盘空间。此操作不可撤销。
        </div>
      </Dialog>
    </div>
  );
};
