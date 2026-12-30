import { create } from 'zustand';
import { api } from '../api/client';
import type { Preferences } from '../api/types';
import { warmTable, rememberTable, type TableLoader } from '../runtime/tablePreference';
import { prewarmTotpCache } from '../runtime/totp';
import { resolveThemeMode } from '../theme/tokens';
import { coordinator, serialWrites } from './bootstrap/coordinator';
import { reportError } from '../runtime/actions';
import { share, reconcile } from './bootstrap/reconcile';
import { useTelemetryStore } from './useTelemetryStore';
import { applyAppearance, applyThemeAttr } from './app/appearance';
import { markSelfMutation } from './app/mutations';
import { loadDefaultStartChoice, loadDefaultStartPage, loadDefaultStartSpace } from './app/navigation';
import { optimisticActions } from './app/optimistic';
import { subscribe } from './app/subscriptions';
import type { AppStoreState } from './app/types';

export * from './app/navigation';
export { markSelfMutation };
export type { AppStoreState };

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
    const appearance = applyAppearance(data.prefs);
    useTelemetryStore.getState().syncFromRunning(data.running);
    prewarmTotpCache(data.accounts);
    useAppStore.setState({ bootstrap: data, loading: false, ...appearance });
  } catch (e) {
    useAppStore.setState({ loading: false, error: String(e) });
  }
}

const persist = serialWrites();
const full = coordinator<void>(),
  profiles = coordinator<void>(),
  accounts = coordinator<void>();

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

  init: async () => {
    await prepareInitialState();
    return subscribe(set, get);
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
        const appearance = applyAppearance(data.prefs);
        useTelemetryStore.getState().syncFromRunning(data.running);
        prewarmTotpCache(data.accounts);
        set({ bootstrap: data, ...appearance, error: null });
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

  openCreateProfile: () => get().openEditProfile(0),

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
    await persist(() => {
      markSelfMutation('appearance');
      return api.setWindowAppearance(mode, reduce).catch(() => {
        markSelfMutation('theme');
        return api.windowSetTheme(mode).catch(reportError);
      });
    });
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
    await persist(() => api.setWindowAppearance(mode, reduce)).catch(reportError);
  },

  savePreferences: async (patch) => {
    const cur = get().bootstrap?.prefs;
    if (!cur) return;
    const next: Preferences = { ...cur, ...patch };
    const apply = (prefs: Preferences) => {
      const appearance = applyAppearance(prefs);
      set((state) => ({
        ...appearance,
        bootstrap: state.bootstrap ? { ...state.bootstrap, prefs } : null,
      }));
    };
    apply(next);
    markSelfMutation('save_prefs');
    try {
      const saved = await persist(() => api.savePrefs(next));
      if (saved && get().bootstrap?.prefs === next) {
        if (patch.perPage !== undefined) rememberTable(saved.perPage);
        apply(saved);
      }
    } catch (error) {
      reportError(error);
      if (get().bootstrap?.prefs === next) await get().refreshState();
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

  ...optimisticActions(set, get),
}));
