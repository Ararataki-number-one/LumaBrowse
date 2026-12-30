import { observe } from '../../runtime/lifecycle';
import { api } from '../../api/client';
import type { ActivityEntry } from '../../api/types';
import { resolveThemeMode } from '../../theme/tokens';
import { useBatchTaskStore } from '../useBatchTaskStore';
import { useTelemetryStore } from '../useTelemetryStore';
import { applyThemeAttr } from './appearance';
import { consumeSelfMutation } from './mutations';
import type { GetApp, SetApp } from './types';

export async function subscribe(set: SetApp, get: GetApp) {
  let proxyProbeOkCount = 0;
  let proxyProbeFailCount = 0;
  let refreshTimer: number | null = null;
  const scheduleRefresh = () => {
    if (refreshTimer !== null) window.clearTimeout(refreshTimer);
    refreshTimer = window.setTimeout(() => {
      refreshTimer = null;
      void get().refreshState();
    }, 90);
  };

  let acceptInitialSize = true;
  void api
    .windowIsMaximized()
    .then((windowMaximized) => { if (acceptInitialSize) set({ windowMaximized }); })
    .catch(() => {});
  const unlisteners = [
    observe(api.onStateChanged, (payload) => {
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
    observe(api.onProfileStatusChanged, (ev) => {
      const session = get().bootstrap?.running.find((s) => s.profileId === ev.profileId);
      if (ev.running && ev.launchMs != null && ev.pid && session?.pid !== ev.pid) return;
      if (!ev.running || (session && ev.pid && ev.pid !== session.pid)) {
        useTelemetryStore.getState().clearProfile(ev.profileId);
      } else if (ev.tabsCount !== undefined) {
        useTelemetryStore.getState().setTabsCount(ev.profileId, ev.tabsCount);
      }
      set((state) => {
        if (!state.bootstrap) return state;
        const { profiles, projects } = state.bootstrap;
        const { lastUsed } = ev;
        const profile = profiles.find((p) => p.id === ev.profileId);
        const prev = state.bootstrap.running.filter((r) => r.profileId !== ev.profileId);
        const existing = session && (!ev.pid || session.pid === ev.pid) ? session : undefined;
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
              lastUsed && profile
                ? profiles.map((p) => (p === profile ? { ...p, lastUsed } : p))
                : profiles,
            projects:
              profile && Boolean(session) !== ev.running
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
    observe(api.onTrafficBatch, (batch) => useTelemetryStore.getState().setTrafficBatch(batch)),
    observe(api.onMemoryTelemetry, (snap) => useTelemetryStore.getState().setMemorySnapshot(snap)),
    observe(api.onProxyTraffic, (ev) => {
      useTelemetryStore.getState().setTraffic(ev.profileId, ev.snapshot);
    }),
    observe(api.onProfileTabsUpdated, (ev) => {
      const session = get().bootstrap?.running.find((s) => s.profileId === ev.profileId);
      if (!session || (session.cdpPort && ev.tabs.some((tab) =>
        tab.wsUrl && !tab.wsUrl.includes(':' + session.cdpPort + '/')))) return;
      useTelemetryStore.getState().setTabs(ev.profileId, ev.tabs);
    }),
    observe(api.onProxyProbeProgress, (ev) => {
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
    observe(api.onKernelDownloadProgress, (ev) => {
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
    observe(api.onActivityLogged, (entry: ActivityEntry) => {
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
    observe(api.onWindowMaximizedChanged, (ev) => {
      acceptInitialSize = false;
      set({ windowMaximized: ev.maximized });
    }),
    observe(api.onCloseRequestedGuard, () => {
      set({ closeGuardOpen: true });
    }),
  ];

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
    acceptInitialSize = false;
    if (refreshTimer !== null) window.clearTimeout(refreshTimer);
    unlisteners.forEach((fn) => fn());
    mediaQuery?.removeEventListener('change', handleMediaChange);
    window.removeEventListener('resize', handleResize);
  };
}
