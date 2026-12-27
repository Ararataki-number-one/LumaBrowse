import type { SavedFilter } from '../../api/types';

export type SortField = 'default' | 'id' | 'name' | 'lastUsed' | 'created';
export type SortDir = 'asc' | 'desc';
export type StatusTab = 'all' | 'favorite' | 'running' | 'trash';
export type TableViewMode = 'detailed' | 'compact';

export const SORT_STORAGE_KEY = 'luma_windows_sort_v1';
export const SAVED_VIEWS_STORAGE_KEY = 'luma_saved_views_v1';
export const VIEW_MODE_STORAGE_KEY = 'luma_windows_view_mode_v1';
export const PIN_RUNNING_STORAGE_KEY = 'luma_windows_pin_running_v1';

export function loadTableViewMode(): TableViewMode {
  try {
    return localStorage.getItem(VIEW_MODE_STORAGE_KEY) === 'compact' ? 'compact' : 'detailed';
  } catch {
    return 'detailed';
  }
}

export function loadPinRunning(): boolean {
  try {
    return localStorage.getItem(PIN_RUNNING_STORAGE_KEY) === '1';
  } catch {
    return false;
  }
}
export const SORT_LABELS: Record<SortField, string> = {
  default: '默认拖拽序',
  id: '编号',
  name: '窗口名称',
  lastUsed: '最后打开',
  created: '创建时间',
};

export function loadLocalSavedViews(): SavedFilter[] {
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

export function writeLocalSavedViews(views: SavedFilter[]) {
  try {
    localStorage.setItem(SAVED_VIEWS_STORAGE_KEY, JSON.stringify(views));
  } catch {
    // ignore
  }
}

export function loadInitialSort(): { field: SortField; dir: SortDir } {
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
