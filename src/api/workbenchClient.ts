import { tauriInvoke } from './transport';
import type {
  CloudBookmark,
  CustomWebPluginInput,
  DirectDownloadInput,
  DirectLinkProbe,
  MediaDownloadInput,
  MediaEngineStatus,
  ParsedCloudLink,
  ParsedMediaInfo,
  TransferRecord,
  WorkbenchOverview,
  WorkbenchPluginView,
} from './types';

export const workbenchClient = {
  // Personal Workbench Plugin Center, Video Downloader, Cloud Drive Hub & Unified Transfers
  getWorkbenchState: () => tauriInvoke<WorkbenchOverview>('get_workbench_state'),
  setWorkbenchPluginEnabled: (pluginId: string, enabled: boolean) =>
    tauriInvoke<WorkbenchPluginView[]>('set_workbench_plugin_enabled', { pluginId, enabled }),
  setWorkbenchPluginPinned: (pluginId: string, pinned: boolean) =>
    tauriInvoke<WorkbenchPluginView[]>('set_workbench_plugin_pinned', { pluginId, pinned }),
  saveCustomWorkbenchPlugin: (input: CustomWebPluginInput) =>
    tauriInvoke<WorkbenchPluginView>('save_custom_workbench_plugin', { input }),
  importLocalWorkbenchPlugin: (folderPath: string) =>
    tauriInvoke<WorkbenchPluginView>('import_local_workbench_plugin', { folderPath }),
  removeWorkbenchPlugin: (pluginId: string) =>
    tauriInvoke<WorkbenchPluginView[]>('remove_workbench_plugin', { pluginId }),
  setWorkbenchDownloadDir: (dir: string) =>
    tauriInvoke<string>('set_workbench_download_dir', { dir }),
  openWorkbenchPluginUrl: (url: string, profileId: number, copyCode?: string) =>
    tauriInvoke<number>('open_workbench_plugin_url', {
      url,
      profileId,
      copyCode: copyCode ?? null,
    }),
  detectMediaEngine: () => tauriInvoke<MediaEngineStatus>('detect_media_engine'),
  installOrUpdateYtDlp: () => tauriInvoke<MediaEngineStatus>('install_or_update_yt_dlp'),
  cancelYtDlpInstall: () => tauriInvoke<boolean>('cancel_yt_dlp_install'),
  parseMediaUrl: (url: string, profileId: number) =>
    tauriInvoke<ParsedMediaInfo>('parse_media_url', { url, profileId }),
  startMediaDownload: (input: MediaDownloadInput) =>
    tauriInvoke<TransferRecord>('start_media_download', { input }),
  parseCloudLinks: (rawText: string) =>
    tauriInvoke<ParsedCloudLink[]>('parse_cloud_links', { rawText }),
  probeCloudDirectLink: (url: string, profileId: number) =>
    tauriInvoke<DirectLinkProbe>('probe_cloud_direct_link', { url, profileId }),
  saveCloudBookmark: (bookmark: CloudBookmark) =>
    tauriInvoke<CloudBookmark>('save_cloud_bookmark', { bookmark }),
  deleteCloudBookmark: (id: string) =>
    tauriInvoke<CloudBookmark[]>('delete_cloud_bookmark', { id }),
  setCloudDriveProfile: (providerId: string, profileId: number) =>
    tauriInvoke<Record<string, number>>('set_cloud_drive_profile', { providerId, profileId }),
  startDirectDownload: (input: DirectDownloadInput) =>
    tauriInvoke<TransferRecord>('start_direct_download', { input }),
  cancelTransfer: (id: string) => tauriInvoke<boolean>('cancel_transfer', { id }),
  retryTransfer: (id: string) => tauriInvoke<TransferRecord>('retry_transfer', { id }),
  removeTransfer: (id: string) => tauriInvoke<boolean>('remove_transfer', { id }),
  clearFinishedTransfers: () => tauriInvoke<number>('clear_finished_transfers'),
  openTransferLocation: (id: string) => tauriInvoke<void>('open_transfer_location', { id }),
  saveWorkbenchCanvasLayout: (layout: unknown) =>
    tauriInvoke<void>('save_workbench_canvas_layout', { layout }),
};
