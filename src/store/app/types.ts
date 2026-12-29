import type { StoreApi } from 'zustand';
import type { NavPage, WorkbenchView, WorkspaceSpace } from './navigation';
import type {
  BootstrapState,
  CdpTarget,
  InlineProfileUpdatePayload,
  KernelDownloadProgressEvent,
  PlatformAccountInput,
  PlatformAccountView,
  Preferences,
  ProfileView,
  ProxyProbeProgressEvent,
  ResolvedTheme,
  RouteInput,
  RouteView,
  ThemeMode,
} from '../../api/types';

export interface AppStoreState {
  bootstrap: BootstrapState | null;
  loading: boolean;
  error: string | null;
  space: WorkspaceSpace;
  workbenchView: WorkbenchView;
  page: NavPage;
  editingProfileId: number;
  selectedProfileIds: number[];
  inspectorProfileId: number | null;
  inspectorTab: string;
  observerProfileId: number | null;
  quickCreateOpen: boolean;
  commandPaletteOpen: boolean;
  activityDrawerOpen: boolean;
  shortcutsHelpOpen: boolean;
  closeGuardOpen: boolean;
  sidebarCollapsed: boolean;
  windowMaximized: boolean;
  resolvedTheme: ResolvedTheme;
  resolvedDark: boolean;
  reduceTransparency: boolean;
  activeProjectFilter: string | null;
  kernelDownloads: Record<string, KernelDownloadProgressEvent>;
  probeProgress: ProxyProbeProgressEvent | null;

  init: () => Promise<() => void>;
  refreshState: () => Promise<void>;
  refreshProfiles: () => Promise<void>;
  refreshAccounts: () => Promise<void>;
  setSpace: (space: WorkspaceSpace) => void;
  setWorkbenchView: (view: WorkbenchView) => void;
  openWorkbench: (view?: WorkbenchView) => void;
  setPage: (page: NavPage) => void;
  openCreateProfile: () => void;
  openEditProfile: (profileId: number) => void;
  setQuickCreateOpen: (open: boolean) => void;
  openQuickCreate: () => void;
  setSelectedProfileIds: (ids: number[]) => void;
  setInspectorProfileId: (id: number | null, tab?: string) => void;
  setObserverProfileId: (id: number | null) => void;
  setCommandPaletteOpen: (open: boolean) => void;
  setActivityDrawerOpen: (open: boolean) => void;
  setShortcutsHelpOpen: (open: boolean) => void;
  setCloseGuardOpen: (open: boolean) => void;
  setSidebarCollapsed: (collapsed: boolean) => void;
  setActiveProjectFilter: (project: string | null) => void;
  setThemeMode: (mode: ThemeMode) => Promise<void>;
  setReduceTransparency: (reduce: boolean) => Promise<void>;
  savePreferences: (patch: Partial<Preferences>) => Promise<void>;
  markActivitiesRead: () => Promise<void>;
  setProfileTabs: (profileId: number, tabs: CdpTarget[]) => void;

  // v2.10.0: 0ms Optimistic UI + Incremental Patch Actions (with automatic rollback on IPC error)
  optimisticInlineUpdate: (payload: InlineProfileUpdatePayload) => Promise<ProfileView>;
  optimisticReorderProfiles: (orderedIds: number[]) => Promise<void>;
  optimisticTrashProfiles: (ids: number[]) => Promise<void>;
  optimisticRestoreProfiles: (ids: number[]) => Promise<void>;
  optimisticSaveRoute: (input: RouteInput) => Promise<RouteView>;
  optimisticDeleteRoutes: (ids: string[]) => Promise<void>;
  optimisticBatchUpdateRouteGroup: (ids: string[], group: string) => Promise<number>;
  optimisticSaveAccount: (input: PlatformAccountInput) => Promise<PlatformAccountView>;
  optimisticDeleteAccount: (id: string) => Promise<void>;
}

export type SetApp = StoreApi<AppStoreState>['setState'];
export type GetApp = StoreApi<AppStoreState>['getState'];
