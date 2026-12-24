import { create } from 'zustand';
import { api, isTauriRuntime, type UnlistenFn } from '../api/client';
import type {
  ActivityEntry,
  BootstrapState,
  CdpTarget,
  KernelDownloadProgressEvent,
  Preferences,
  ProxyProbeProgressEvent,
  ThemeMode,
} from '../api/types';
import { resolveThemeDark } from '../theme/tokens';
import { useTelemetryStore } from './useTelemetryStore';

// Overlap Rust bootstrap IPC + maximized query with React initial mount for faster cold start
let earlyBootPromise: Promise<[BootstrapState, boolean]> | null =
  isTauriRuntime()
    ? Promise.all([api.getBootstrapState(), api.windowIsMaximized().catch(() => false)])
    : null;

export type NavPage =
  | 'windows'
  | 'create'
  | 'projects'
  | 'proxies'
  | 'accounts'
  | 'extensions'
  | 'kernels'
  | 'api'
  | 'data'
  | 'settings';

export interface AppStoreState {
  bootstrap: BootstrapState | null;
  loading: boolean;
  error: string | null;
  page: NavPage;
  editingProfileId: number;
  selectedProfileIds: number[];
  inspectorProfileId: number | null;
  inspectorTab: string;
  commandPaletteOpen: boolean;
  activityDrawerOpen: boolean;
  shortcutsHelpOpen: boolean;
  closeGuardOpen: boolean;
  sidebarCollapsed: boolean;
  windowMaximized: boolean;
  resolvedDark: boolean;
  activeProjectFilter: string | null;
  kernelDownloads: Record<string, KernelDownloadProgressEvent>;
  probeProgress: ProxyProbeProgressEvent | null;
  liveTabs: Record<number, CdpTarget[]>;

  init: () => Promise<() => void>;
  refreshState: () => Promise<void>;
  setPage: (page: NavPage) => void;
  openCreateProfile: () => void;
  openEditProfile: (profileId: number) => void;
  setSelectedProfileIds: (ids: number[]) => void;
  setInspectorProfileId: (id: number | null, tab?: string) => void;
  setCommandPaletteOpen: (open: boolean) => void;
  setActivityDrawerOpen: (open: boolean) => void;
  setShortcutsHelpOpen: (open: boolean) => void;
  setCloseGuardOpen: (open: boolean) => void;
  setSidebarCollapsed: (collapsed: boolean) => void;
  setActiveProjectFilter: (project: string | null) => void;
  setThemeMode: (mode: ThemeMode) => Promise<void>;
  savePreferences: (patch: Partial<Preferences>) => Promise<void>;
  markActivitiesRead: () => Promise<void>;
  setProfileTabs: (profileId: number, tabs: CdpTarget[]) => void;
}

function applyThemeAttr(isDark: boolean) {
  if (typeof document !== 'undefined') {
    document.documentElement.setAttribute('data-theme', isDark ? 'dark' : 'light');
  }
}

export const useAppStore = create<AppStoreState>((set, get) => ({
  bootstrap: null,
  loading: true,
  error: null,
  page: 'windows',
  editingProfileId: 0,
  selectedProfileIds: [],
  inspectorProfileId: null,
  inspectorTab: 'overview',
  commandPaletteOpen: false,
  activityDrawerOpen: false,
  shortcutsHelpOpen: false,
  closeGuardOpen: false,
  sidebarCollapsed: typeof window !== 'undefined' ? window.innerWidth <= 1080 : false,
  windowMaximized: false,
  resolvedDark: false,
  activeProjectFilter: null,
  kernelDownloads: {},
  probeProgress: null,
  liveTabs: {},

  init: async () => {
    const unlisteners: UnlistenFn[] = [];
    let refreshTimer: number | null = null;
    const scheduleRefresh = () => {
      if (refreshTimer !== null) window.clearTimeout(refreshTimer);
      refreshTimer = window.setTimeout(() => {
        refreshTimer = null;
        void get().refreshState();
      }, 90);
    };

    try {
      set({ loading: true, error: null });
      const bootTask =
        earlyBootPromise ??
        Promise.all([api.getBootstrapState(), api.windowIsMaximized().catch(() => false)]);
      earlyBootPromise = null;
      const [data, maximized] = await bootTask;
      const dark = resolveThemeDark(data.prefs.theme);
      applyThemeAttr(dark);
      useTelemetryStore.getState().syncFromRunning(data.running);
      set({
        bootstrap: data,
        loading: false,
        resolvedDark: dark,
        windowMaximized: Boolean(maximized),
      });
    } catch (e) {
      set({ loading: false, error: String(e) });
    }

    const registered = await Promise.all([
      api.onStateChanged(() => {
        scheduleRefresh();
      }),
      api.onProfileStatusChanged((ev) => {
        if (!ev.running) {
          useTelemetryStore.getState().clearProfile(ev.profileId);
        } else if (ev.tabsCount !== undefined) {
          useTelemetryStore.getState().setTabsCount(ev.profileId, ev.tabsCount);
        }
        set((state) => {
          if (!state.bootstrap) return state;
          const prev = state.bootstrap.running.filter((r) => r.profileId !== ev.profileId);
          const existing = state.bootstrap.running.find((r) => r.profileId === ev.profileId);
          const nextRunning = ev.running
            ? [
                ...prev,
                {
                  profileId: ev.profileId,
                  engineFamily: existing?.engineFamily ?? 'chromium',
                  engineLabel: ev.engineLabel ?? existing?.engineLabel ?? 'Chromium',
                  pid: ev.pid ?? existing?.pid ?? 0,
                  cdpPort: ev.cdpPort ?? existing?.cdpPort ?? null,
                  bridgePort: ev.bridgePort ?? existing?.bridgePort ?? null,
                  bridge: existing?.bridge ?? null,
                  tabsCount: ev.tabsCount ?? existing?.tabsCount ?? 1,
                  startedAt: existing?.startedAt ?? Math.floor(Date.now() / 1000),
                },
              ]
            : prev;
          return {
            bootstrap: {
              ...state.bootstrap,
              running: nextRunning,
            },
          };
        });
        scheduleRefresh();
      }),
      // High-frequency 1 Hz telemetry updates go exclusively to useTelemetryStore (zero main store / table re-renders!)
      api.onProxyTraffic((ev) => {
        useTelemetryStore.getState().setTraffic(ev.profileId, ev.snapshot);
      }),
      api.onProfileTabsUpdated((ev) => {
        useTelemetryStore.getState().setTabs(ev.profileId, ev.tabs);
      }),
      api.onProxyProbeProgress((ev) => {
        set({
          probeProgress: ev.done >= ev.total ? null : ev,
        });
      }),
      api.onKernelDownloadProgress((ev) => {
        set((state) => {
          const next = { ...state.kernelDownloads };
          if (ev.done && !ev.error) {
            delete next[ev.kernelId];
          } else {
            next[ev.kernelId] = ev;
          }
          return { kernelDownloads: next };
        });
        if (ev.done) {
          scheduleRefresh();
        }
      }),
      api.onActivityLogged((entry: ActivityEntry) => {
        set((state) => {
          if (!state.bootstrap) return state;
          const activities = [entry, ...state.bootstrap.activities].slice(0, 120);
          return {
            bootstrap: {
              ...state.bootstrap,
              activities,
              unreadActivities: state.activityDrawerOpen
                ? 0
                : state.bootstrap.unreadActivities + 1,
            },
          };
        });
      }),
      api.onWindowMaximizedChanged((ev) => {
        set({ windowMaximized: ev.maximized });
      }),
      api.onCloseRequestedGuard(() => {
        set({ closeGuardOpen: true });
      }),
    ]);
    unlisteners.push(...registered);

    const mediaQuery =
      typeof window !== 'undefined' && window.matchMedia
        ? window.matchMedia('(prefers-color-scheme: dark)')
        : null;
    const handleMediaChange = () => {
      const mode = get().bootstrap?.prefs.theme ?? 'light';
      if (mode === 'system') {
        const dark = resolveThemeDark('system');
        applyThemeAttr(dark);
        set({ resolvedDark: dark });
      }
    };
    mediaQuery?.addEventListener('change', handleMediaChange);

    const handleResize = () => {
      if (window.innerWidth <= 1040) {
        set({ sidebarCollapsed: true });
      }
    };
    window.addEventListener('resize', handleResize);

    return () => {
      if (refreshTimer !== null) window.clearTimeout(refreshTimer);
      unlisteners.forEach((fn) => fn());
      mediaQuery?.removeEventListener('change', handleMediaChange);
      window.removeEventListener('resize', handleResize);
    };
  },

  refreshState: async () => {
    try {
      const data = await api.getBootstrapState();
      const dark = resolveThemeDark(data.prefs.theme);
      applyThemeAttr(dark);
      useTelemetryStore.getState().syncFromRunning(data.running);
      set({ bootstrap: data, resolvedDark: dark, error: null });
    } catch (e) {
      set({ error: String(e) });
    }
  },

  setPage: (page) => set({ page }),

  openCreateProfile: () => set({ editingProfileId: 0, page: 'create' }),

  openEditProfile: (profileId) => set({ editingProfileId: profileId, page: 'create' }),

  setSelectedProfileIds: (ids) => set({ selectedProfileIds: ids }),

  setInspectorProfileId: (id, tab) =>
    set((state) => ({
      inspectorProfileId: id,
      inspectorTab: id === null ? 'overview' : tab ?? state.inspectorTab ?? 'overview',
    })),

  setCommandPaletteOpen: (open) => set({ commandPaletteOpen: open }),

  setActivityDrawerOpen: (open) => {
    set({ activityDrawerOpen: open });
    if (open) {
      void get().markActivitiesRead();
    }
  },

  setShortcutsHelpOpen: (open) => set({ shortcutsHelpOpen: open }),

  setCloseGuardOpen: (open) => set({ closeGuardOpen: open }),

  setSidebarCollapsed: (collapsed) => set({ sidebarCollapsed: collapsed }),

  setActiveProjectFilter: (project) => set({ activeProjectFilter: project }),

  setThemeMode: async (mode) => {
    const dark = resolveThemeDark(mode);
    applyThemeAttr(dark);
    set((state) => ({
      resolvedDark: dark,
      bootstrap: state.bootstrap
        ? {
            ...state.bootstrap,
            prefs: { ...state.bootstrap.prefs, theme: mode },
          }
        : null,
    }));
    await api.windowSetTheme(mode).catch(() => {});
  },

  savePreferences: async (patch) => {
    const cur = get().bootstrap?.prefs;
    if (!cur) return;
    const next: Preferences = { ...cur, ...patch };
    set((state) => ({
      bootstrap: state.bootstrap ? { ...state.bootstrap, prefs: next } : null,
    }));
    try {
      const saved = await api.savePrefs(next);
      if (saved) {
        const dark = resolveThemeDark(saved.theme);
        applyThemeAttr(dark);
        set((state) => ({
          resolvedDark: dark,
          bootstrap: state.bootstrap ? { ...state.bootstrap, prefs: saved } : null,
        }));
      }
    } catch {
      await get().refreshState();
    }
  },

  markActivitiesRead: async () => {
    set((state) => ({
      bootstrap: state.bootstrap ? { ...state.bootstrap, unreadActivities: 0 } : null,
    }));
    await api.markActivitiesRead().catch(() => {});
  },

  setProfileTabs: (profileId, tabs) => {
    useTelemetryStore.getState().setTabs(profileId, tabs);
  },
}));
