import { observe } from '../runtime/lifecycle';
import { coordinator } from './bootstrap/coordinator';
const overviewSlot = coordinator<WorkbenchOverview | null>();
import { create } from 'zustand';
import { api, type UnlistenFn } from '../api/client';
import type {
  CloudBookmark,
  CustomWebPluginInput,
  DirectDownloadInput,
  MediaDownloadInput,
  MediaEngineStatus,
  TransferRecord,
  WorkbenchOverview,
  WorkbenchPluginView,
  WorkbenchToolProgressEvent,
} from '../api/types';
import { markSelfMutation, useAppStore } from './useAppStore';
import { useWorkbenchCanvasStore } from './useWorkbenchCanvasStore';

export const PLUGIN_MEDIA_DOWNLOADER = 'builtin.media-downloader';
export const PLUGIN_CLOUD_DRIVE_HUB = 'builtin.cloud-drive-hub';

export interface WorkbenchStoreState {
  overview: WorkbenchOverview | null;
  loading: boolean;
  error: string | null;
  toolProgress: WorkbenchToolProgressEvent | null;
  transferDrawerOpen: boolean;

  subscribeEvents: () => Promise<UnlistenFn>;
  loadOverview: (silent?: boolean, forceCanvasSync?: boolean) => Promise<WorkbenchOverview | null>;
  refreshMediaEngine: () => Promise<MediaEngineStatus | null>;
  setTransferDrawerOpen: (open: boolean) => void;

  setPluginEnabled: (pluginId: string, enabled: boolean) => Promise<void>;
  setPluginPinned: (pluginId: string, pinned: boolean) => Promise<void>;
  saveCustomPlugin: (input: CustomWebPluginInput) => Promise<WorkbenchPluginView>;
  importLocalPlugin: (folderPath: string) => Promise<WorkbenchPluginView>;
  removePlugin: (pluginId: string) => Promise<void>;
  setDownloadDir: (dir: string) => Promise<string>;

  saveCloudBookmark: (bookmark: CloudBookmark) => Promise<CloudBookmark>;
  deleteCloudBookmark: (id: string) => Promise<void>;
  setCloudDriveProfile: (providerId: string, profileId: number) => Promise<void>;

  startMediaDownload: (input: MediaDownloadInput) => Promise<TransferRecord>;
  startDirectDownload: (input: DirectDownloadInput) => Promise<TransferRecord>;
  cancelTransfer: (id: string) => Promise<void>;
  retryTransfer: (id: string) => Promise<void>;
  removeTransfer: (id: string) => Promise<void>;
  clearFinishedTransfers: () => Promise<number>;
  openTransferLocation: (id: string) => Promise<void>;
}

function syncBootstrapPlugins(plugins: WorkbenchPluginView[]) {
  useAppStore.setState((state) =>
    state.bootstrap ? { bootstrap: { ...state.bootstrap, workbenchPlugins: plugins } } : state
  );
}

const TRANSFER_STATUS_RANK: Record<string, number> = {
  queued: 0,
  running: 1,
  completed: 2,
  failed: 2,
  cancelled: 2,
};

function upsertTransferList(
  list: TransferRecord[],
  rec: TransferRecord,
  allowRegress = true
): TransferRecord[] {
  const idx = list.findIndex((t) => t.id === rec.id);
  if (idx >= 0) {
    if (!allowRegress) {
      const curRank = TRANSFER_STATUS_RANK[list[idx].status] ?? 0;
      const nextRank = TRANSFER_STATUS_RANK[rec.status] ?? 0;
      if (nextRank < curRank) {
        return list;
      }
    }
    const next = [...list];
    next[idx] = rec;
    return next;
  }
  return [rec, ...list].slice(0, 100);
}

function updateOverview(change: (current: WorkbenchOverview) => Partial<WorkbenchOverview>) {
  useWorkbenchStore.setState((state) => state.overview
    ? { overview: { ...state.overview, ...change(state.overview) } } : state);
}

function recordTransfer(rec: TransferRecord, allowRegress = false) {
  updateOverview((current) => ({
    transfers: upsertTransferList(current.transfers, rec, allowRegress),
  }));
}

async function updatePlugins(save: () => Promise<WorkbenchPluginView[]>) {
  markSelfMutation('workbench_plugins');
  const before = useWorkbenchStore.getState().overview?.plugins;
  const plugins = await save();
  if (!plugins) return;
  if (before !== useWorkbenchStore.getState().overview?.plugins) {
    await useWorkbenchStore.getState().loadOverview(true);
    return;
  }
  syncBootstrapPlugins(plugins);
  updateOverview(() => ({ plugins }));
}

export const useWorkbenchStore = create<WorkbenchStoreState>((set, get) => ({
  overview: null,
  loading: false,
  error: null,
  toolProgress: null,
  transferDrawerOpen: false,

  subscribeEvents: async () => {
    const un1 = observe(api.onWorkbenchTransferUpdated, (rec) => recordTransfer(rec, true));
    const un2 = observe(api.onWorkbenchToolProgress, (ev) => {
      set({ toolProgress: ev.done ? null : ev });
      if (ev.done) {
        void get().refreshMediaEngine();
      }
    });
    const un3 = observe(api.onStateChanged, (payload) => {
      if (payload?.reason?.startsWith('workbench_')) {
        void get().loadOverview(true);
      }
    });
    return () => {
      un1();
      un2();
      un3();
    };
  },

  loadOverview: (silent = false, forceCanvasSync = false) =>
    overviewSlot(async (valid) => {
      const base = get().overview;
      const layout = useWorkbenchCanvasStore.getState().layout;
      if (!silent) set({ loading: true, error: null });
      try {
        const data = await api.getWorkbenchState();
        if (!valid()) return get().overview;
        if (data) {
          const current = get().overview;
          if (current !== base && current) {
            for (const field of [
              'transfers', 'plugins', 'cloudDriveProfiles', 'cloudBookmarks', 'downloadDir', 'mediaEngine',
            ] as const) {
              if (base?.[field] !== current[field]) Object.assign(data, { [field]: current[field] });
            }
          }
          syncBootstrapPlugins(data.plugins);
          const canvas = useWorkbenchCanvasStore.getState();
          if (canvas.layout === layout) canvas.hydrateFromBackend(data.canvasLayout, forceCanvasSync);
          set({ overview: data, loading: false, error: null });
        }
        return data ?? null;
      } catch (e) {
        if (valid()) set({ loading: false, error: String(e) });
        return null;
      }
    }),

  refreshMediaEngine: async () => {
    const previous = get().overview?.mediaEngine;
    try {
      const status = await api.detectMediaEngine();
      if (status && previous === get().overview?.mediaEngine)
        updateOverview(() => ({ mediaEngine: status }));
      return status ?? null;
    } catch {
      return null;
    }
  },

  setTransferDrawerOpen: (open) => {
    set({ transferDrawerOpen: open });
    if (open && !get().overview) {
      void get().loadOverview();
    }
  },

  setPluginEnabled: (pluginId, enabled) => updatePlugins(() => api.setWorkbenchPluginEnabled(pluginId, enabled)),

  setPluginPinned: (pluginId, pinned) => updatePlugins(() => api.setWorkbenchPluginPinned(pluginId, pinned)),

  saveCustomPlugin: async (input) => {
    markSelfMutation('workbench_plugins');
    const view = await api.saveCustomWorkbenchPlugin(input);
    await get().loadOverview(true);
    return view;
  },

  importLocalPlugin: async (folderPath) => {
    markSelfMutation('workbench_plugins');
    const view = await api.importLocalWorkbenchPlugin(folderPath);
    await get().loadOverview(true);
    return view;
  },

  removePlugin: (pluginId) => updatePlugins(() => api.removeWorkbenchPlugin(pluginId)),

  setDownloadDir: async (dir) => {
    markSelfMutation('workbench_download_dir');
    const nextDir = await api.setWorkbenchDownloadDir(dir);
    updateOverview((current) => ({
      downloadDir: nextDir,
      mediaEngine: { ...current.mediaEngine, downloadDir: nextDir },
    }));
    return nextDir;
  },

  saveCloudBookmark: async (bookmark) => {
    markSelfMutation('workbench_bookmarks');
    const saved = await api.saveCloudBookmark(bookmark);
    set((state) => {
      if (!state.overview) return state;
      const list = state.overview.cloudBookmarks;
      const exists = list.some((b) => b.id === saved.id);
      const next = exists ? list.map((b) => (b.id === saved.id ? saved : b)) : [saved, ...list];
      return { overview: { ...state.overview, cloudBookmarks: next } };
    });
    return saved;
  },

  deleteCloudBookmark: async (id) => {
    markSelfMutation('workbench_bookmarks');
    await api.deleteCloudBookmark(id);
    updateOverview((current) => ({ cloudBookmarks: current.cloudBookmarks.filter((b) => b.id !== id) }));
  },

  setCloudDriveProfile: async (providerId, profileId) => {
    markSelfMutation('workbench_drive_profiles');
    const before = get().overview?.cloudDriveProfiles;
    const map = await api.setCloudDriveProfile(providerId, profileId);
    if (before === get().overview?.cloudDriveProfiles) updateOverview(() => ({ cloudDriveProfiles: map }));
    else await get().loadOverview(true);
  },

  startMediaDownload: async (input) => {
    const rec = await api.startMediaDownload(input);
    recordTransfer(rec);
    return rec;
  },

  startDirectDownload: async (input) => {
    const rec = await api.startDirectDownload(input);
    recordTransfer(rec);
    return rec;
  },

  cancelTransfer: async (id) => {
    await api.cancelTransfer(id);
  },

  retryTransfer: async (id) => {
    const previous = get().overview?.transfers.find((row) => row.id === id);
    const rec = await api.retryTransfer(id);
    recordTransfer(rec, previous === get().overview?.transfers.find((row) => row.id === id));
  },

  removeTransfer: async (id) => {
    markSelfMutation('workbench_transfers');
    await api.removeTransfer(id);
    updateOverview(({ transfers }) => ({ transfers: transfers.filter((t) => t.id !== id) }));
  },

  clearFinishedTransfers: async () => {
    markSelfMutation('workbench_transfers');
    const before = get().overview?.transfers;
    const count = await api.clearFinishedTransfers();
    if (before !== get().overview?.transfers) await get().loadOverview(true);
    else updateOverview(({ transfers }) => ({
      transfers: transfers.filter((t) => t.status === 'running' || t.status === 'queued'),
    }));
    return count;
  },

  openTransferLocation: async (id) => {
    await api.openTransferLocation(id);
  },
}));
