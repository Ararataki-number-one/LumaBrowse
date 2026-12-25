import { create } from 'zustand';
import { api, type UnlistenFn } from '../api/client';
import type {
  ActivePairingView,
  AppUpdateStatus,
  PendingPairView,
  SyncStatusView,
  UpdateDownloadProgress,
} from '../api/types';

export interface SyncUpdaterStoreState {
  syncStatus: SyncStatusView | null;
  syncLoading: boolean;
  activePairRequest: PendingPairView | null;

  updateStatus: AppUpdateStatus | null;
  updateChecking: boolean;
  updateError: string | null;
  justUpdatedToastShown: boolean;

  subscribeEvents: (onProfilesDirty?: () => void) => Promise<() => void>;
  refreshSyncStatus: () => Promise<SyncStatusView | null>;
  startPairing: () => Promise<ActivePairingView>;
  cancelPairing: () => Promise<void>;
  respondPairRequest: (requestId: string, approve: boolean) => Promise<void>;
  removeTrustedPeer: (nodeId: string) => Promise<boolean>;
  setActivePairRequest: (req: PendingPairView | null) => void;

  refreshUpdateStatus: () => Promise<AppUpdateStatus | null>;
  checkForUpdates: (silent?: boolean) => Promise<AppUpdateStatus | null>;
  startUpdateDownload: () => Promise<AppUpdateStatus | null>;
  cancelUpdateDownload: () => Promise<void>;
  skipUpdateVersion: (version: string) => Promise<AppUpdateStatus | null>;
  markJustUpdatedToastShown: () => void;
}

export const useSyncUpdaterStore = create<SyncUpdaterStoreState>((set, get) => ({
  syncStatus: null,
  syncLoading: false,
  activePairRequest: null,

  updateStatus: null,
  updateChecking: false,
  updateError: null,
  justUpdatedToastShown: false,

  subscribeEvents: async (onProfilesDirty) => {
    let syncRefreshTimer: number | null = null;
    const scheduleSyncRefresh = () => {
      if (syncRefreshTimer !== null) window.clearTimeout(syncRefreshTimer);
      syncRefreshTimer = window.setTimeout(() => {
        syncRefreshTimer = null;
        void get().refreshSyncStatus();
      }, 90);
    };

    const unlisteners: UnlistenFn[] = await Promise.all([
      api.onSyncPairRequest((req) => {
        set({ activePairRequest: req });
        scheduleSyncRefresh();
      }),
      api.onSyncStateChanged((ev) => {
        scheduleSyncRefresh();
        const reason = ev?.reason || '';
        if (
          onProfilesDirty &&
          (reason === 'profile_pulled' ||
            reason === 'profile_pushed' ||
            reason === 'lpenv_imported' ||
            reason === 'handoff_dismissed' ||
            reason === 'env_pushed' ||
            reason === 'handoff_acquired')
        ) {
          onProfilesDirty();
        }
      }),
      api.onAppUpdateProgress((prog: UpdateDownloadProgress) => {
        set((state) => {
          const cur = state.updateStatus;
          if (!cur) return state;
          const nextState =
            prog.stage === 'ready'
              ? 'ready'
              : prog.stage === 'verifying'
                ? 'verifying'
                : prog.stage === 'cancelled'
                  ? 'idle'
                  : prog.stage === 'error'
                    ? 'error'
                    : 'downloading';
          return {
            updateStatus: {
              ...cur,
              downloadState: nextState,
              progress: prog.stage === 'cancelled' || prog.stage === 'error' ? null : prog,
              lastError: prog.stage === 'error' ? prog.error || cur.lastError || null : null,
            },
            updateError: prog.stage === 'error' ? prog.error || '更新下载失败' : null,
          };
        });
        if (prog.stage === 'ready' || prog.stage === 'cancelled' || prog.stage === 'error') {
          void get().refreshUpdateStatus();
        }
      }),
    ]);

    return () => {
      if (syncRefreshTimer !== null) window.clearTimeout(syncRefreshTimer);
      unlisteners.forEach((fn) => fn());
    };
  },

  refreshSyncStatus: async () => {
    set({ syncLoading: true });
    try {
      const status = await api.syncGetStatus();
      if (status) {
        set((state) => ({
          syncStatus: status,
          syncLoading: false,
          activePairRequest:
            state.activePairRequest &&
            status.pendingPairRequests.some(
              (r) => r.requestId === state.activePairRequest?.requestId
            )
              ? state.activePairRequest
              : status.pendingPairRequests[0] ?? null,
        }));
      } else {
        set({ syncLoading: false });
      }
      return status ?? null;
    } catch {
      set({ syncLoading: false });
      return null;
    }
  },

  startPairing: async () => {
    const view = await api.syncStartPairing();
    await get().refreshSyncStatus();
    return view;
  },

  cancelPairing: async () => {
    await api.syncCancelPairing();
    await get().refreshSyncStatus();
  },

  respondPairRequest: async (requestId, approve) => {
    await api.syncRespondPairRequest(requestId, approve);
    set((state) => ({
      activePairRequest:
        state.activePairRequest?.requestId === requestId ? null : state.activePairRequest,
    }));
    await get().refreshSyncStatus();
  },

  removeTrustedPeer: async (nodeId) => {
    const removed = await api.syncRemoveTrustedPeer(nodeId);
    await get().refreshSyncStatus();
    return removed;
  },

  setActivePairRequest: (req) => set({ activePairRequest: req }),

  refreshUpdateStatus: async () => {
    try {
      const status = await api.updaterGetStatus();
      if (status) {
        set({ updateStatus: status, updateError: status.lastError ?? null });
      }
      return status ?? null;
    } catch {
      return null;
    }
  },

  checkForUpdates: async (silent = false) => {
    set({ updateChecking: true, ...(silent ? {} : { updateError: null }) });
    try {
      const status = await api.updaterCheckNow();
      set({
        updateStatus: status ?? get().updateStatus,
        updateChecking: false,
        updateError: null,
      });
      return status ?? null;
    } catch (e) {
      const msg = String(e);
      set({
        updateChecking: false,
        ...(silent ? {} : { updateError: msg }),
      });
      if (!silent) throw e;
      return null;
    }
  },

  startUpdateDownload: async () => {
    set({ updateError: null });
    const status = await api.updaterDownloadUpdate();
    if (status) {
      set({ updateStatus: status });
    }
    return status ?? null;
  },

  cancelUpdateDownload: async () => {
    await api.updaterCancelDownload();
    await get().refreshUpdateStatus();
  },

  skipUpdateVersion: async (version) => {
    const status = await api.updaterSkipVersion(version);
    if (status) {
      set({ updateStatus: status });
    }
    return status ?? null;
  },

  markJustUpdatedToastShown: () => set({ justUpdatedToastShown: true }),
}));
