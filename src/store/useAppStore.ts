import { coordinator } from './bootstrap/coordinator';
import { share, reconcile } from './bootstrap/reconcile';
import { revisions } from './bootstrap/revisions';
import { prewarmTotpCache } from '../runtime/totp';
import { warmTable, rememberTable, type TableLoader } from '../runtime/tablePreference';
import { create } from 'zustand';
import { api, type UnlistenFn } from '../api/client';
import type {
  ActivityEntry,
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
} from '../api/types';
import { resolveThemeMode } from '../theme/tokens';
import { useBatchTaskStore } from './useBatchTaskStore';
import { useTelemetryStore } from './useTelemetryStore';

// Self-triggered state-changed echo suppression queue: prevents redundant full get_bootstrap_state
// reloads after in-place optimistic UI patches while preserving instant sync for external API/CLI mutations.
const pendingSelfReasons = new Map<string, { count: number; expiresAt: number }>();

export function markSelfMutation(reason: string, ttlMs = 3500) {
  const now = Date.now();
  const cur = pendingSelfReasons.get(reason);
  const activeCount = cur && cur.expiresAt > now ? cur.count : 0;
  pendingSelfReasons.set(reason, { count: activeCount + 1, expiresAt: now + ttlMs });
}

function consumeSelfMutation(reason: string): boolean {
  const now = Date.now();
  const cur = pendingSelfReasons.get(reason);
  if (!cur || cur.expiresAt <= now || cur.count <= 0) {
    pendingSelfReasons.delete(reason);
    return false;
  }
  if (cur.count === 1) {
    pendingSelfReasons.delete(reason);
  } else {
    pendingSelfReasons.set(reason, { count: cur.count - 1, expiresAt: cur.expiresAt });
  }
  return true;
}

function bumpRollbackCounter() {
  if (typeof window !== 'undefined' && window.__LUMA_PERF__) {
    window.__LUMA_PERF__.optimisticRollbacks += 1;
  }
}

let proxyProbeOkCount = 0;
let proxyProbeFailCount = 0;

export type WorkspaceSpace = 'browser' | 'workbench';
export type WorkbenchView = 'canvas' | 'video-downloader' | 'cloud-drive' | 'transfers' | 'plugins';

export type NavPage =
  | 'windows'
  | 'create'
  | 'control-hub'
  | 'projects'
  | 'proxies'
  | 'accounts'
  | 'extensions'
  | 'ai-quota'
  | 'phone-sync'
  | 'kernels'
  | 'api'
  | 'data'
  | 'settings';

export type StartPageChoice = NavPage | 'workbench';

export const DEFAULT_START_PAGE_KEY = 'luma_default_start_page_v1';
export const VALID_START_PAGES: StartPageChoice[] = [
  'windows',
  'workbench',
  'control-hub',
  'projects',
  'proxies',
  'accounts',
  'extensions',
  'ai-quota',
  'phone-sync',
  'kernels',
  'api',
  'data',
  'settings',
];

export function loadDefaultStartChoice(): StartPageChoice {
  if (typeof window === 'undefined') return 'windows';
  try {
    const saved = localStorage.getItem(DEFAULT_START_PAGE_KEY) as StartPageChoice | null;
    if (saved && VALID_START_PAGES.includes(saved)) return saved;
  } catch {
    // ignore
  }
  return 'windows';
}

export function loadDefaultStartPage(): NavPage {
  const c = loadDefaultStartChoice();
  return c === 'workbench' ? 'windows' : c;
}

export function loadDefaultStartSpace(): WorkspaceSpace {
  return loadDefaultStartChoice() === 'workbench' ? 'workbench' : 'browser';
}

export function saveDefaultStartPage(page: StartPageChoice) {
  if (typeof window === 'undefined') return;
  try {
    localStorage.setItem(DEFAULT_START_PAGE_KEY, page);
  } catch {
    // ignore
  }
}

// Share preparation across the entry point and StrictMode subscriptions.
// The promise resolves to void so it does not pin the original library.
let prepared: Promise<void> | undefined;
export function prepareInitialState(loadTable?: TableLoader) {
  return (prepared ??= hydrate(loadTable));
}
async function hydrate(loadTable?: TableLoader) {
  try {
    const boot = api.getBootstrapState();
    const prediction = loadTable && loadDefaultStartChoice() === 'windows' ? warmTable(loadTable) : null;
    const data = await boot;
    if (loadTable && useAppStore.getState().page === 'windows' && useAppStore.getState().space === 'browser') {
      const mode = data.prefs.perPage;
      if (prediction && (prediction.mode === 0) === (mode === 0))
        await prediction.ready.catch(() => loadTable(mode));
      else await loadTable(mode);
      rememberTable(mode);
    }
    performance.mark('boot-set');
    const resolved = resolveThemeMode(data.prefs.theme);
    const reduce = Boolean(data.prefs.reduceTransparency);
    applyThemeAttr(resolved, reduce);
    useTelemetryStore.getState().syncFromRunning(data.running);
    prewarmTotpCache(data.accounts);
    useAppStore.setState({
      bootstrap: data,
      loading: false,
      resolvedTheme: resolved,
      resolvedDark: resolved === 'dark',
      reduceTransparency: reduce,
    });
  } catch (e) {
    useAppStore.setState({ loading: false, error: String(e) });
  }
}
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
  liveTabs: Record<number, CdpTarget[]>;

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

const full = coordinator<void>(),
  profiles = coordinator<void>(),
  accounts = coordinator<void>();
const mutation = revisions<number>();
function applyThemeAttr(theme: ResolvedTheme, reduceTransparency: boolean) {
  if (typeof document !== 'undefined') {
    document.documentElement.setAttribute('data-theme', theme);
    document.documentElement.setAttribute(
      'data-reduce-transparency',
      reduceTransparency ? 'true' : 'false'
    );
  }
}

export const useAppStore = create<AppStoreState>((set, get) => ({
  bootstrap: null,
  loading: true,
  error: null,
  space: loadDefaultStartSpace(),
  workbenchView: 'canvas',
  page: loadDefaultStartPage(),
  editingProfileId: 0,
  selectedProfileIds: [],
  inspectorProfileId: null,
  inspectorTab: 'overview',
  observerProfileId: null,
  quickCreateOpen: false,
  commandPaletteOpen: false,
  activityDrawerOpen: false,
  shortcutsHelpOpen: false,
  closeGuardOpen: false,
  sidebarCollapsed: typeof window !== 'undefined' ? window.innerWidth <= 1080 : false,
  windowMaximized: false,
  resolvedTheme: 'light',
  resolvedDark: false,
  reduceTransparency: false,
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

    await prepareInitialState();

    void api
      .windowIsMaximized()
      .then((windowMaximized) => set({ windowMaximized }))
      .catch(() => {});
    const registered = await Promise.all([
      api.onStateChanged((payload) => {
        if (payload?.reason && consumeSelfMutation(payload.reason)) {
          return;
        }
        const reason = payload?.reason ?? '';
        if (
          reason.startsWith('workbench_') ||
          reason === 'sync_workbench' ||
          reason.startsWith('updater_')
        )
          return;
        if (
          [
            'inline_update',
            'sync_set_profile_enabled',
            'sync_dismiss_handoff_notice',
            'hot_swap_proxy',
            'batch_group',
          ].includes(reason)
        ) {
          void get().refreshProfiles();
          return;
        }
        if (['save_account', 'delete_account', 'batch_save_accounts'].includes(reason)) {
          void get().refreshAccounts();
          return;
        }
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
          const { profiles, projects } = state.bootstrap;
          const profile = profiles.find((p) => p.id === ev.profileId);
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
                  webdriverPort: ev.webdriverPort ?? existing?.webdriverPort ?? null,
                  bridgePort: ev.bridgePort ?? existing?.bridgePort ?? null,
                  bridge: existing?.bridge ?? null,
                  tabsCount: ev.tabsCount ?? existing?.tabsCount ?? 1,
                  startedAt: existing?.startedAt ?? Math.floor(Date.now() / 1000),
                  launchMs: ev.launchMs ?? existing?.launchMs ?? null,
                  launchMode: ev.launchMode ?? existing?.launchMode ?? 'visible',
                },
              ]
            : prev;
          return {
            bootstrap: {
              ...state.bootstrap,
              running: nextRunning,
              profiles:
                ev.lastUsed && profile
                  ? profiles.map((p) => (p === profile ? { ...p, lastUsed: ev.lastUsed! } : p))
                  : profiles,
              projects:
                profile && Boolean(existing) !== ev.running
                  ? projects.map((pr) =>
                      pr.name === profile.config.group
                        ? { ...pr, running: Math.max(0, pr.running + (ev.running ? 1 : -1)) }
                        : pr
                    )
                  : projects,
            },
          };
        });
      }),
      // High-frequency 1 Hz telemetry updates go exclusively to useTelemetryStore (zero main store / table re-renders!)
      api.onTrafficBatch((batch) => useTelemetryStore.getState().setTrafficBatch(batch)),
      api.onMemoryTelemetry((snap) => useTelemetryStore.getState().setMemorySnapshot(snap)),
      api.onProxyTraffic((ev) => {
        useTelemetryStore.getState().setTraffic(ev.profileId, ev.snapshot);
      }),
      api.onProfileTabsUpdated((ev) => {
        useTelemetryStore.getState().setTabs(ev.profileId, ev.tabs);
      }),
      api.onProxyProbeProgress((ev) => {
        const batchStore = useBatchTaskStore.getState();
        if (ev.done <= 1) {
          proxyProbeOkCount = 0;
          proxyProbeFailCount = 0;
          batchStore.startTask({
            id: 'proxy-probe',
            title: '代理并发探活',
            total: ev.total,
            cancellable: false,
            detail: ev.addressKey,
          });
        }
        if (ev.result?.ok) proxyProbeOkCount += 1;
        else proxyProbeFailCount += 1;
        if (ev.done >= ev.total) {
          batchStore.finishTask('proxy-probe', {
            ok: proxyProbeOkCount,
            failed: proxyProbeFailCount,
            detail: '全部线路检测完成',
          });
          set({ probeProgress: null });
        } else {
          batchStore.updateTask('proxy-probe', {
            done: ev.done,
            total: ev.total,
            ok: proxyProbeOkCount,
            failed: proxyProbeFailCount,
            detail: ev.addressKey,
          });
          set({ probeProgress: ev });
        }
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
              unreadActivities: state.activityDrawerOpen ? 0 : state.bootstrap.unreadActivities + 1,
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
        const resolved = resolveThemeMode('system');
        const reduce = Boolean(get().bootstrap?.prefs.reduceTransparency);
        applyThemeAttr(resolved, reduce);
        set({ resolvedTheme: resolved, resolvedDark: resolved === 'dark' });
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

  refreshProfiles: () =>
    profiles(async (valid) => {
      const old = get().bootstrap?.profiles;
      try {
        const next = await api.listProfiles(),
          b = get().bootstrap;
        if (valid() && b && b.profiles === old)
          set({ bootstrap: { ...b, profiles: share(b.profiles, next) } });
      } catch {
        if (valid()) await get().refreshState();
      }
    }),
  refreshAccounts: () =>
    accounts(async (valid) => {
      const old = get().bootstrap?.accounts;
      try {
        const next = await api.listAccounts(),
          b = get().bootstrap;
        if (valid() && b && b.accounts === old) {
          const list = share(b.accounts, next);
          prewarmTotpCache(list, true);
          set({
            bootstrap: {
              ...b,
              accounts: list,
              dpapi: {
                ...b.dpapi,
                encryptedAccounts: list.filter((a) => a.hasPassword || a.hasTotp).length,
              },
            },
          });
        }
      } catch {
        if (valid()) await get().refreshState();
      }
    }),
  refreshState: () =>
    full(async (valid) => {
      try {
        const base = get().bootstrap;
        const response = await api.getBootstrapState();
        if (!valid()) return;
        const current = get().bootstrap;
        const data = base && current ? reconcile(current, base, response) : response;
        const resolved = resolveThemeMode(data.prefs.theme);
        const reduce = Boolean(data.prefs.reduceTransparency);
        applyThemeAttr(resolved, reduce);
        useTelemetryStore.getState().syncFromRunning(data.running);
        prewarmTotpCache(data.accounts);
        set({
          bootstrap: data,
          resolvedTheme: resolved,
          resolvedDark: resolved === 'dark',
          reduceTransparency: reduce,
          error: null,
        });
      } catch (e) {
        set({ error: String(e) });
      }
    }),

  setSpace: (space) => set({ space }),

  setWorkbenchView: (workbenchView) => set({ space: 'workbench', workbenchView }),

  openWorkbench: (view) =>
    set((state) => ({
      space: 'workbench',
      workbenchView: view ?? state.workbenchView,
    })),

  setPage: (page) => set({ space: 'browser', page }),

  openCreateProfile: () =>
    set({ space: 'browser', editingProfileId: 0, page: 'create', quickCreateOpen: false }),

  openEditProfile: (profileId) =>
    set({ space: 'browser', editingProfileId: profileId, page: 'create', quickCreateOpen: false }),

  setQuickCreateOpen: (open) => set({ quickCreateOpen: open }),

  openQuickCreate: () => set({ quickCreateOpen: true }),

  setSelectedProfileIds: (ids) => set({ selectedProfileIds: ids }),

  setInspectorProfileId: (id, tab) =>
    set((state) => ({
      inspectorProfileId: id,
      inspectorTab: id === null ? 'overview' : tab ?? state.inspectorTab ?? 'overview',
    })),

  setObserverProfileId: (observerProfileId) => set({ observerProfileId }),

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
    const resolved = resolveThemeMode(mode);
    const reduce = get().reduceTransparency;
    applyThemeAttr(resolved, reduce);
    set((state) => ({
      resolvedTheme: resolved,
      resolvedDark: resolved === 'dark',
      bootstrap: state.bootstrap
        ? {
            ...state.bootstrap,
            prefs: { ...state.bootstrap.prefs, theme: mode },
          }
        : null,
    }));
    markSelfMutation('appearance');
    markSelfMutation('theme');
    await api.setWindowAppearance(mode, reduce).catch(() => api.windowSetTheme(mode).catch(() => {}));
  },

  setReduceTransparency: async (reduce) => {
    const mode = get().bootstrap?.prefs.theme ?? 'light';
    const resolved = resolveThemeMode(mode);
    applyThemeAttr(resolved, reduce);
    set((state) => ({
      reduceTransparency: reduce,
      bootstrap: state.bootstrap
        ? {
            ...state.bootstrap,
            prefs: { ...state.bootstrap.prefs, reduceTransparency: reduce },
          }
        : null,
    }));
    markSelfMutation('appearance');
    await api.setWindowAppearance(mode, reduce).catch(() => {});
  },

  savePreferences: async (patch) => {
    const cur = get().bootstrap?.prefs;
    if (!cur) return;
    const next: Preferences = { ...cur, ...patch };
    const nextResolved = resolveThemeMode(next.theme);
    const nextReduce = Boolean(next.reduceTransparency);
    applyThemeAttr(nextResolved, nextReduce);
    set((state) => ({
      resolvedTheme: nextResolved,
      resolvedDark: nextResolved === 'dark',
      reduceTransparency: nextReduce,
      bootstrap: state.bootstrap ? { ...state.bootstrap, prefs: next } : null,
    }));
    markSelfMutation('save_prefs');
    try {
      const saved = await api.savePrefs(next);
      if (saved && get().bootstrap?.prefs === next) {
        if (patch.perPage !== undefined) rememberTable(saved.perPage);
        const resolved = resolveThemeMode(saved.theme);
        const reduce = Boolean(saved.reduceTransparency);
        applyThemeAttr(resolved, reduce);
        set((state) => ({
          resolvedTheme: resolved,
          resolvedDark: resolved === 'dark',
          reduceTransparency: reduce,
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

  optimisticInlineUpdate: async (payload) => {
    const current = mutation(payload.id);
    const prevBoot = get().bootstrap;
    const prevProfiles = prevBoot?.profiles;
    const prevTags = prevBoot?.prefs.tags;
    if (prevBoot) {
      const nowSec = Math.floor(Date.now() / 1000);
      const nextTagsMap = payload.tags ? { ...prevBoot.prefs.tags } : prevBoot.prefs.tags;
      if (payload.tags) {
        for (const t of payload.tags) {
          const clean = t.trim();
          if (clean && !(clean in nextTagsMap)) {
            nextTagsMap[clean] = (Object.keys(nextTagsMap).length % 6) + 1;
          }
        }
      }
      const nextProfiles = prevBoot.profiles.map((p) => {
        if (p.id !== payload.id) return p;
        return {
          ...p,
          favorite: payload.favorite !== undefined ? payload.favorite : p.favorite,
          pinned: payload.pinned !== undefined ? payload.pinned : p.pinned,
          color: payload.color !== undefined ? payload.color : p.color,
          modified: nowSec,
          config: {
            ...p.config,
            name: payload.name !== undefined ? payload.name : p.config.name,
            note: payload.note !== undefined ? payload.note : p.config.note,
            group:
              payload.group !== undefined
                ? payload.group === '默认项目'
                  ? ''
                  : payload.group
                : p.config.group,
            tags: payload.tags !== undefined ? payload.tags : p.config.tags,
          },
        };
      });
      set({
        bootstrap: {
          ...prevBoot,
          profiles: nextProfiles,
          prefs: payload.tags ? { ...prevBoot.prefs, tags: nextTagsMap } : prevBoot.prefs,
        },
      });
    }
    markSelfMutation('inline_update');
    try {
      const updated = await api.inlineUpdateProfile(payload);
      if (current() && updated) {
        set((state) => {
          if (!state.bootstrap) return state;
          return {
            bootstrap: {
              ...state.bootstrap,
              profiles: state.bootstrap.profiles.map((p) => (p.id === updated.id ? updated : p)),
            },
          };
        });
      }
      return updated;
    } catch (err) {
      bumpRollbackCounter();
      if (current() && prevProfiles) {
        set((state) => {
          if (!state.bootstrap) return state;
          return {
            bootstrap: {
              ...state.bootstrap,
              profiles: state.bootstrap.profiles.map((p) =>
                p.id === payload.id ? prevProfiles.find((x) => x.id === p.id) ?? p : p
              ),
              prefs: prevTags ? { ...state.bootstrap.prefs, tags: prevTags } : state.bootstrap.prefs,
            },
          };
        });
      }
      throw err;
    }
  },

  optimisticReorderProfiles: async (orderedIds) => {
    const prevBoot = get().bootstrap;
    const prevProfiles = prevBoot?.profiles;
    if (prevBoot) {
      const order = new Map<number, number>();
      orderedIds.forEach((id, idx) => order.set(id, idx));
      const nextProfiles = [...prevBoot.profiles].sort(
        (a, b) =>
          (order.get(a.id) ?? Number.MAX_SAFE_INTEGER) - (order.get(b.id) ?? Number.MAX_SAFE_INTEGER)
      );
      set({ bootstrap: { ...prevBoot, profiles: nextProfiles } });
    }
    markSelfMutation('reorder_profiles');
    try {
      await api.reorderProfiles(orderedIds);
    } catch (err) {
      bumpRollbackCounter();
      if (prevProfiles) {
        set((state) =>
          state.bootstrap ? { bootstrap: { ...state.bootstrap, profiles: prevProfiles } } : state
        );
      }
      throw err;
    }
  },

  optimisticTrashProfiles: async (ids) => {
    const idSet = new Set(ids);
    const prevBoot = get().bootstrap;
    const prevProfiles = prevBoot?.profiles;
    const prevSelected = get().selectedProfileIds;
    if (prevBoot) {
      const ts = Math.floor(Date.now() / 1000);
      const nextProfiles = prevBoot.profiles.map((p) =>
        idSet.has(p.id) ? { ...p, archived: true, trashed: ts, pinned: false } : p
      );
      set({
        bootstrap: { ...prevBoot, profiles: nextProfiles },
        selectedProfileIds: prevSelected.filter((id) => !idSet.has(id)),
      });
    }
    markSelfMutation('delete_profiles');
    try {
      await api.deleteProfiles(ids, false);
    } catch (err) {
      bumpRollbackCounter();
      if (prevProfiles) {
        set((state) =>
          state.bootstrap
            ? {
                bootstrap: { ...state.bootstrap, profiles: prevProfiles },
                selectedProfileIds: prevSelected,
              }
            : state
        );
      }
      throw err;
    }
  },

  optimisticRestoreProfiles: async (ids) => {
    const idSet = new Set(ids);
    const prevBoot = get().bootstrap;
    const prevProfiles = prevBoot?.profiles;
    const prevSelected = get().selectedProfileIds;
    if (prevBoot) {
      const ts = Math.floor(Date.now() / 1000);
      const nextProfiles = prevBoot.profiles.map((p) =>
        idSet.has(p.id) ? { ...p, archived: false, trashed: 0, modified: ts } : p
      );
      set({
        bootstrap: { ...prevBoot, profiles: nextProfiles },
        selectedProfileIds: prevSelected.filter((id) => !idSet.has(id)),
      });
    }
    markSelfMutation('restore_profiles');
    try {
      await api.restoreProfiles(ids);
    } catch (err) {
      bumpRollbackCounter();
      if (prevProfiles) {
        set((state) =>
          state.bootstrap
            ? {
                bootstrap: { ...state.bootstrap, profiles: prevProfiles },
                selectedProfileIds: prevSelected,
              }
            : state
        );
      }
      throw err;
    }
  },

  optimisticSaveRoute: async (input) => {
    markSelfMutation('save_route');
    const saved = await api.saveRoute(input);
    if (saved) {
      set((state) => {
        if (!state.bootstrap) return state;
        const exists = state.bootstrap.routes.some((r) => r.id === saved.id);
        const nextRoutes = exists
          ? state.bootstrap.routes.map((r) => (r.id === saved.id ? saved : r))
          : [...state.bootstrap.routes, saved];
        return { bootstrap: { ...state.bootstrap, routes: nextRoutes } };
      });
    }
    return saved;
  },

  optimisticDeleteRoutes: async (ids) => {
    const idSet = new Set(ids);
    const prevRoutes = get().bootstrap?.routes;
    set((state) =>
      state.bootstrap
        ? {
            bootstrap: {
              ...state.bootstrap,
              routes: state.bootstrap.routes.filter((r) => !idSet.has(r.id)),
            },
          }
        : state
    );
    markSelfMutation('delete_routes');
    try {
      await api.deleteRoutes(ids);
    } catch (err) {
      bumpRollbackCounter();
      if (prevRoutes) {
        set((state) =>
          state.bootstrap ? { bootstrap: { ...state.bootstrap, routes: prevRoutes } } : state
        );
      }
      throw err;
    }
  },

  optimisticBatchUpdateRouteGroup: async (ids, group) => {
    const idSet = new Set(ids);
    const prevRoutes = get().bootstrap?.routes;
    set((state) =>
      state.bootstrap
        ? {
            bootstrap: {
              ...state.bootstrap,
              routes: state.bootstrap.routes.map((r) => (idSet.has(r.id) ? { ...r, group } : r)),
            },
          }
        : state
    );
    markSelfMutation('batch_update_route_group');
    try {
      return await api.batchUpdateRouteGroup(ids, group);
    } catch (err) {
      bumpRollbackCounter();
      if (prevRoutes) {
        set((state) =>
          state.bootstrap ? { bootstrap: { ...state.bootstrap, routes: prevRoutes } } : state
        );
      }
      throw err;
    }
  },

  optimisticSaveAccount: async (input) => {
    markSelfMutation('save_account');
    const saved = await api.saveAccount(input);
    if (saved) {
      set((state) => {
        if (!state.bootstrap) return state;
        const exists = state.bootstrap.accounts.some((a) => a.id === saved.id);
        const nextAccounts = exists
          ? state.bootstrap.accounts.map((a) => (a.id === saved.id ? saved : a))
          : [...state.bootstrap.accounts, saved];
        return { bootstrap: { ...state.bootstrap, accounts: nextAccounts } };
      });
    }
    return saved;
  },

  optimisticDeleteAccount: async (id) => {
    const prevAccounts = get().bootstrap?.accounts;
    set((state) =>
      state.bootstrap
        ? {
            bootstrap: {
              ...state.bootstrap,
              accounts: state.bootstrap.accounts.filter((a) => a.id !== id),
            },
          }
        : state
    );
    markSelfMutation('delete_account');
    try {
      await api.deleteAccount(id);
    } catch (err) {
      bumpRollbackCounter();
      if (prevAccounts) {
        set((state) =>
          state.bootstrap ? { bootstrap: { ...state.bootstrap, accounts: prevAccounts } } : state
        );
      }
      throw err;
    }
  },
}));
