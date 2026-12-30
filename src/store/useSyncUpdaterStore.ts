import { observe } from '../runtime/lifecycle';
import { coordinator } from './bootstrap/coordinator';
const refreshSyncStatusSlot = coordinator<SyncStatusView | null>();
const remoteTabsSlot = coordinator<RemotePeerTab[]>();
const refreshInboxSlot = coordinator<InboxItem[]>();
const refreshUpdateStatusSlot = coordinator<AppUpdateStatus | null>();
let checkId = 0;
import { create } from 'zustand';
import { api } from '../api/client';
import type {
  ActivePairingView,
  AppUpdateStatus,
  InboxItem,
  PendingPairView,
  RemotePeerTab,
  SyncSendFileResult,
  SyncSendInboxResult,
  SyncStatusView,
  UpdateDownloadProgress,
  WorkbenchSyncResponse,
} from '../api/types';
import { toast } from '../components/ui';
import { useWorkbenchStore } from './useWorkbenchStore';

export interface SyncUpdaterStoreState {
  phoneSection: string;
  setPhoneSection: (id: string) => void;
  syncStatus: SyncStatusView | null;
  syncLoading: boolean;
  activePairRequest: PendingPairView | null;

  // Phase 2: Scoped Inbox, Remote Phone Tabs, Workbench Sync & AirDrop Send
  inboxItems: InboxItem[];
  remoteTabs: RemotePeerTab[];
  remoteTabsLoading: boolean;
  syncingWorkbench: boolean;
  sendingFile: boolean;

  updateStatus: AppUpdateStatus | null;
  updateChecking: boolean;
  updateError: string | null;
  justUpdatedToastShown: boolean;

  subscribeEvents: (onProfilesDirty?: () => void) => Promise<() => void>;
  refreshSyncStatus: (passive?: boolean) => Promise<SyncStatusView | null>;
  startPairing: () => Promise<ActivePairingView>;
  cancelPairing: () => Promise<void>;
  respondPairRequest: (requestId: string, approve: boolean) => Promise<void>;
  removeTrustedPeer: (nodeId: string) => Promise<boolean>;
  setActivePairRequest: (req: PendingPairView | null) => void;

  refreshInbox: () => Promise<InboxItem[]>;
  dismissInboxItem: (id: string) => Promise<boolean>;
  sendInboxToPeer: (
    nodeId: string,
    scope: string,
    kind: 'url' | 'text' | 'totp',
    content: string,
    title?: string
  ) => Promise<SyncSendInboxResult>;
  syncWorkbenchWithPeer: (nodeId: string) => Promise<WorkbenchSyncResponse>;
  sendFileToPeer: (
    filePath: string,
    nodeId: string,
    targetScope?: string
  ) => Promise<SyncSendFileResult>;
  fetchRemoteTabs: () => Promise<RemotePeerTab[]>;

  refreshUpdateStatus: () => Promise<AppUpdateStatus | null>;
  checkForUpdates: (silent?: boolean) => Promise<AppUpdateStatus | null>;
  startUpdateDownload: () => Promise<AppUpdateStatus | null>;
  cancelUpdateDownload: () => Promise<void>;
  skipUpdateVersion: (version: string) => Promise<AppUpdateStatus | null>;
  markJustUpdatedToastShown: () => void;
}

export const useSyncUpdaterStore = create<SyncUpdaterStoreState>((set, get) => ({
  syncStatus: null,
  phoneSection: '',
  setPhoneSection: (phoneSection) => set({ phoneSection }),
  syncLoading: false,
  activePairRequest: null,

  inboxItems: [],
  remoteTabs: [],
  remoteTabsLoading: false,
  syncingWorkbench: false,
  sendingFile: false,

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

    const unlisteners = [
      observe(api.onQuota, ({ kind, payload }) => {
        if (kind === 'account_switched') toast.info('AI 主账号已切换', payload.toName);
      }),
      observe(api.onPeerEvent, ({ topic, nodeId }) => {
        scheduleSyncRefresh();
        if (topic === 'workbench' && !get().syncingWorkbench)
          void get()
            .syncWorkbenchWithPeer(nodeId)
            .catch(() => {});
        if (topic === 'env') onProfilesDirty?.();
        if (topic === 'inbox') void get().refreshInbox();
      }),
      observe(api.onSyncPairRequest, (req) => {
        set({ activePairRequest: req });
        scheduleSyncRefresh();
      }),
      observe(api.onSyncStateChanged, (ev) => {
        scheduleSyncRefresh();
        const reason = ev?.reason || '';
        if ([
          'profile_pulled', 'profile_pushed', 'lpenv_imported', 'handoff_dismissed',
          'env_pushed', 'handoff_acquired', 'sync_env_push', 'sync_handoff_acquire',
        ].includes(reason)) onProfilesDirty?.();
      }),
      observe(api.onSyncInboxReceived, (item) => {
        if (!item?.id) return;
        set((state) => ({
          inboxItems: [item, ...state.inboxItems.filter((x) => x.id !== item.id)].slice(0, 50),
        }));
        if (item.scope !== 'clipboard') {
          const targetLabel = item.profileName || item.scope.slice(0, 8);
          toast.info(
            `收到定向投送（已隔离，未写系统剪贴板）· ${targetLabel}`,
            item.kind === 'totp' ? '已安全放入隔离收件箱（掩码保护）' : item.title || undefined,
            3400
          );
        } else {
          const safePreview =
            item.kind === 'totp'
              ? item.title || '手机验证码'
              : item.title ||
                (item.content.length > 42 ? `${item.content.slice(0, 42)}…` : item.content);
          toast.info(`收到手机剪贴板雷达 · ${safePreview}`, undefined, 3000);
        }
      }),
      observe(api.onSyncInboxUpdated, () => {
        void get().refreshInbox();
      }),
      observe(api.onSyncWorkbenchUpdated, () => {
        void useWorkbenchStore.getState().loadOverview(true, true);
      }),
      observe(api.onSyncFileReceived, (ev) => {
        if (ev?.fileName) {
          toast.success(`已收到手机隔空快传文件：${ev.fileName}`, undefined, 3200);
        }
        void useWorkbenchStore.getState().loadOverview(true, false);
      }),
      observe(api.onAppUpdateProgress, (prog: UpdateDownloadProgress) => {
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
    ];

    return () => {
      if (syncRefreshTimer !== null) window.clearTimeout(syncRefreshTimer);
      unlisteners.forEach((fn) => fn());
    };
  },

  refreshSyncStatus: (passive = false) =>
    refreshSyncStatusSlot(async (valid) => {
      const base = get().syncStatus;
      const request = get().activePairRequest;
      set({ syncLoading: true });
      try {
        const status = await api.syncGetStatus(passive);
        if (!valid()) return get().syncStatus;
        if (base !== get().syncStatus) {
          set({ syncLoading: false });
          return get().syncStatus;
        }
        if (status) {
          set((state) => ({
            syncStatus: status,
            syncLoading: false,
            activePairRequest: request !== state.activePairRequest ? state.activePairRequest :
              state.activePairRequest &&
              status.pendingPairRequests.some((r) => r.requestId === state.activePairRequest?.requestId)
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
    }),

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

  refreshInbox: () =>
    refreshInboxSlot(async (valid) => {
      const base = get().inboxItems;
      try {
        const items = await api.syncListInbox();
        const list = Array.isArray(items) ? items : [];
        if (valid() && base === get().inboxItems) set({ inboxItems: list });
        return list;
      } catch {
        return get().inboxItems;
      }
    }),

  dismissInboxItem: async (id) => {
    const initial = get().inboxItems;
    const removed = await api.syncDismissInboxItem(id);
    if (id === '*') {
      if (initial === get().inboxItems) set({ inboxItems: [] });
      else await get().refreshInbox();
    } else if (removed) {
      set((state) => ({ inboxItems: state.inboxItems.filter((x) => x.id !== id) }));
    }
    return removed;
  },

  sendInboxToPeer: async (nodeId, scope, kind, content, title) => {
    return api.syncSendInboxToPeer(nodeId, scope, kind, content, title);
  },

  syncWorkbenchWithPeer: async (nodeId) => {
    set({ syncingWorkbench: true });
    try {
      const res = await api.syncWorkbenchWithPeer(nodeId);
      await useWorkbenchStore.getState().loadOverview(true, true);
      return res;
    } finally {
      set({ syncingWorkbench: false });
    }
  },

  sendFileToPeer: async (filePath, nodeId, targetScope) => {
    set({ sendingFile: true });
    try {
      return await api.syncSendFileToPeer(filePath, nodeId, targetScope);
    } finally {
      set({ sendingFile: false });
    }
  },

  fetchRemoteTabs: () => remoteTabsSlot(async (valid) => {
    set({ remoteTabsLoading: true });
    try {
      const tabs = await api.syncFetchRemoteTabs();
      const list = Array.isArray(tabs) ? tabs : [];
      if (valid()) set({ remoteTabs: list, remoteTabsLoading: false });
      return list;
    } catch {
      if (valid()) set({ remoteTabs: [], remoteTabsLoading: false });
      return [];
    }
  }),

  refreshUpdateStatus: () =>
    refreshUpdateStatusSlot(async (valid) => {
      const base = get().updateStatus;
      try {
        const status = await api.updaterGetStatus();
        if (!valid() || base !== get().updateStatus) return get().updateStatus;
        if (status) {
          set({ updateStatus: status, updateError: status.lastError ?? null });
        }
        return status ?? null;
      } catch {
        return null;
      }
    }),

  checkForUpdates: async (silent = false) => {
    const ticket = ++checkId;
    const before = get().updateStatus;
    set({ updateChecking: true, ...(silent ? {} : { updateError: null }) });
    try {
      const status = await api.updaterCheckNow();
      if (ticket !== checkId) return get().updateStatus;
      if (before !== get().updateStatus) {
        set({ updateChecking: false });
        return get().refreshUpdateStatus();
      }
      set({
        updateStatus: status ?? get().updateStatus,
        updateChecking: false,
        updateError: null,
      });
      return status ?? null;
    } catch (e) {
      if (ticket !== checkId) return get().updateStatus;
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
    const before = get().updateStatus;
    const status = await api.updaterDownloadUpdate();
    if (before !== get().updateStatus) return get().refreshUpdateStatus();
    if (status) set({ updateStatus: status });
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
