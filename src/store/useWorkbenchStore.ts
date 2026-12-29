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

export const useWorkbenchStore = create<WorkbenchStoreState>((set, get) => ({
  overview: null,
  loading: false,
  error: null,
  toolProgress: null,
  transferDrawerOpen: false,

  subscribeEvents: async () => {
    const un1 = await api.onWorkbenchTransferUpdated((rec) => {
      set((state) => {
        if (!state.overview) return state;
        return {
          overview: {
            ...state.overview,
            transfers: upsertTransferList(state.overview.transfers, rec),
          },
        };
      });
    });
    const un2 = await api.onWorkbenchToolProgress((ev) => {
      set({ toolProgress: ev.done ? null : ev });
      if (ev.done) {
        void get().refreshMediaEngine();
      }
    });
    const un3 = await api.onStateChanged((payload) => {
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
      const initialTransfers = get().overview?.transfers;
      if (!silent) set({ loading: true, error: null });
      try {
        const data = await api.getWorkbenchState();
        if (!valid()) return get().overview;
        if (data && initialTransfers !== get().overview?.transfers)
          data.transfers = get().overview?.transfers ?? data.transfers;
        if (data) {
          syncBootstrapPlugins(data.plugins);
          useWorkbenchCanvasStore.getState().hydrateFromBackend(data.canvasLayout, forceCanvasSync);
          set({ overview: data, loading: false, error: null });
        }
        return data ?? null;
      } catch (e) {
        set({ loading: false, error: String(e) });
        return null;
      }
    }),

  refreshMediaEngine: async () => {
    try {
      const status = await api.detectMediaEngine();
      if (status) {
        set((state) =>
          state.overview ? { overview: { ...state.overview, mediaEngine: status } } : state
        );
      }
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

  setPluginEnabled: async (pluginId, enabled) => {
    markSelfMutation('workbench_plugins');
    const plugins = await api.setWorkbenchPluginEnabled(pluginId, enabled);
    if (plugins) {
      syncBootstrapPlugins(plugins);
      set((state) => (state.overview ? { overview: { ...state.overview, plugins } } : state));
    }
  },

  setPluginPinned: async (pluginId, pinned) => {
    markSelfMutation('workbench_plugins');
    const plugins = await api.setWorkbenchPluginPinned(pluginId, pinned);
    if (plugins) {
      syncBootstrapPlugins(plugins);
      set((state) => (state.overview ? { overview: { ...state.overview, plugins } } : state));
    }
  },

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

  removePlugin: async (pluginId) => {
    markSelfMutation('workbench_plugins');
    const plugins = await api.removeWorkbenchPlugin(pluginId);
    if (plugins) {
      syncBootstrapPlugins(plugins);
      set((state) => (state.overview ? { overview: { ...state.overview, plugins } } : state));
    }
  },

  setDownloadDir: async (dir) => {
    markSelfMutation('workbench_download_dir');
    const nextDir = await api.setWorkbenchDownloadDir(dir);
    set((state) =>
      state.overview
        ? {
            overview: {
              ...state.overview,
              downloadDir: nextDir,
              mediaEngine: { ...state.overview.mediaEngine, downloadDir: nextDir },
            },
          }
        : state
    );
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
    const list = await api.deleteCloudBookmark(id);
    set((state) =>
      state.overview ? { overview: { ...state.overview, cloudBookmarks: list } } : state
    );
  },

  setCloudDriveProfile: async (providerId, profileId) => {
    markSelfMutation('workbench_drive_profiles');
    const map = await api.setCloudDriveProfile(providerId, profileId);
    set((state) =>
      state.overview ? { overview: { ...state.overview, cloudDriveProfiles: map } } : state
    );
  },

  startMediaDownload: async (input) => {
    const rec = await api.startMediaDownload(input);
    set((state) =>
      state.overview
        ? {
            overview: {
              ...state.overview,
              transfers: upsertTransferList(state.overview.transfers, rec, false),
            },
          }
        : state
    );
    return rec;
  },

  startDirectDownload: async (input) => {
    const rec = await api.startDirectDownload(input);
    set((state) =>
      state.overview
        ? {
            overview: {
              ...state.overview,
              transfers: upsertTransferList(state.overview.transfers, rec, false),
            },
          }
        : state
    );
    return rec;
  },

  cancelTransfer: async (id) => {
    await api.cancelTransfer(id);
  },

  retryTransfer: async (id) => {
    const rec = await api.retryTransfer(id);
    set((state) =>
      state.overview
        ? {
            overview: {
              ...state.overview,
              transfers: upsertTransferList(state.overview.transfers, rec),
            },
          }
        : state
    );
  },

  removeTransfer: async (id) => {
    markSelfMutation('workbench_transfers');
    await api.removeTransfer(id);
    set((state) =>
      state.overview
        ? {
            overview: {
              ...state.overview,
              transfers: state.overview.transfers.filter((t) => t.id !== id),
            },
          }
        : state
    );
  },

  clearFinishedTransfers: async () => {
    markSelfMutation('workbench_transfers');
    const count = await api.clearFinishedTransfers();
    set((state) =>
      state.overview
        ? {
            overview: {
              ...state.overview,
              transfers: state.overview.transfers.filter(
                (t) => t.status === 'running' || t.status === 'queued'
              ),
            },
          }
        : state
    );
    return count;
  },

  openTransferLocation: async (id) => {
    await api.openTransferLocation(id);
  },
}));
