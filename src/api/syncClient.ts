import { tauriInvoke } from './transport';
import type {
  ActivePairingView,
  AdbDevice,
  AppUpdateStatus,
  CloudDiff,
  CloudSyncConfigView,
  CompanionStatus,
  EnvMergeSummary,
  InboxItem,
  LinkReport,
  LpenvExportReport,
  LpenvImportReport,
  LpenvPreviewReport,
  ProfileView,
  RemotePeerTab,
  SyncSendFileResult,
  SyncSendInboxResult,
  SyncStatusView,
  WorkbenchSyncResponse,
} from './types';

export const syncClient = {
  diagnostics: (reset = false) => tauriInvoke<LinkReport>('sync_run_diagnostics', { reset }),
  companionStatus: () => tauriInvoke<CompanionStatus>('sync_get_companion_status'),
  installScrcpy: () => tauriInvoke<void>('sync_install_scrcpy'),
  cancelScrcpy: () => tauriInvoke<void>('sync_cancel_scrcpy_install'),
  listAdb: () => tauriInvoke<AdbDevice[]>('sync_list_adb_devices'),
  connectAdb: (hostPort: string) => tauriInvoke<void>('sync_connect_adb_wireless', { hostPort }),
  launchScrcpy: (input: {
    serial?: string;
    maxSize?: number;
    bitRate?: string;
    turnScreenOff?: boolean;
    stayAwake?: boolean;
  }) => tauriInvoke<void>('sync_launch_scrcpy', { input }),
  openCompanion: (url: string) => tauriInvoke<void>('sync_open_external_url', { url }),
  cloudConfig: () => tauriInvoke<CloudSyncConfigView>('cloud_sync_get_config'),
  saveCloud: (
    input: CloudSyncConfigView & {
      password?: string;
      secretAccessKey?: string;
      passphrase?: string;
    }
  ) => tauriInvoke<CloudSyncConfigView>('cloud_sync_save_config', { input }),
  testCloud: () => tauriInvoke('cloud_sync_test_connection'),
  pushCloud: () => tauriInvoke('cloud_sync_push_now'),
  previewCloud: () => tauriInvoke<CloudDiff>('cloud_sync_preview_pull'),
  restoreCloud: (selectedUuids: string[], includeWorkbench: boolean) =>
    tauriInvoke<{ status?: string; restoreId?: string }>('cloud_sync_pull_commit', { selectedUuids, includeWorkbench }),

  // LumaPocket Sync v2.0 (Iroh P2P, Pairing, Proxy Tunnel & age .lpenv)
  syncGetStatus: (passive = false) => tauriInvoke<SyncStatusView>('sync_get_status', { passive }),
  syncStartPairing: () => tauriInvoke<ActivePairingView>('sync_start_pairing'),
  syncCancelPairing: () => tauriInvoke<void>('sync_cancel_pairing'),
  syncRespondPairRequest: (requestId: string, approve: boolean) =>
    tauriInvoke<void>('sync_respond_pair_request', { requestId, approve }),
  syncRemoveTrustedPeer: (nodeId: string) =>
    tauriInvoke<boolean>('sync_remove_trusted_peer', { nodeId }),
  syncSetProfileEnabled: (profileId: number, enabled: boolean) =>
    tauriInvoke<ProfileView>('sync_set_profile_enabled', { profileId, enabled }),
  syncDismissHandoffNotice: (profileId: number) =>
    tauriInvoke<ProfileView>('sync_dismiss_handoff_notice', { profileId }),
  syncPullProfileFromPeer: (profileId: number, nodeId: string) =>
    tauriInvoke<EnvMergeSummary>('sync_pull_profile_from_peer', { profileId, nodeId }),
  syncPushProfileToPeer: (profileId: number, nodeId: string, handoff: boolean) =>
    tauriInvoke<Record<string, unknown>>('sync_push_profile_to_peer', {
      profileId,
      nodeId,
      handoff,
    }),
  syncExportLpenv: (
    profileIds: number[],
    outputPath: string,
    passphrase?: string | null,
    recipientX25519?: string | null,
    armored = false
  ) =>
    tauriInvoke<LpenvExportReport>('sync_export_lpenv', {
      profileIds,
      outputPath,
      passphrase: passphrase || null,
      recipientX25519: recipientX25519 || null,
      armored,
    }),
  syncPreviewLpenv: (
    inputPath: string,
    passphrase?: string | null,
    identityX25519?: string | null
  ) =>
    tauriInvoke<LpenvPreviewReport>('sync_preview_lpenv', {
      inputPath,
      passphrase: passphrase || null,
      identityX25519: identityX25519 || null,
    }),
  syncImportLpenv: (
    inputPath: string,
    selectedUuids: string[],
    passphrase?: string | null,
    identityX25519?: string | null
  ) =>
    tauriInvoke<LpenvImportReport>('sync_import_lpenv', {
      inputPath,
      passphrase: passphrase || null,
      identityX25519: identityX25519 || null,
      selectedUuids,
    }),
  syncSendFileToPeer: (filePath: string, nodeId: string, targetScope?: string | null) =>
    tauriInvoke<SyncSendFileResult>('sync_send_file_to_peer', {
      filePath,
      nodeId,
      targetScope: targetScope ?? null,
    }),
  syncWorkbenchWithPeer: (nodeId: string) =>
    tauriInvoke<WorkbenchSyncResponse>('sync_workbench_with_peer', { nodeId }),
  syncSendInboxToPeer: (
    nodeId: string,
    scope: string,
    kind: string,
    content: string,
    title?: string | null
  ) =>
    tauriInvoke<SyncSendInboxResult>('sync_send_inbox_to_peer', {
      nodeId,
      scope,
      kind,
      content,
      title: title ?? null,
    }),
  syncListInbox: () => tauriInvoke<InboxItem[]>('sync_list_inbox'),
  syncDismissInboxItem: (id: string) => tauriInvoke<boolean>('sync_dismiss_inbox_item', { id }),
  syncFetchRemoteTabs: () => tauriInvoke<RemotePeerTab[]>('sync_fetch_remote_tabs'),

  // Portable In-App Auto-Updater
  installOnExit: (enabled: boolean) =>
    tauriInvoke<AppUpdateStatus>('updater_set_install_on_exit', { enabled }),
  updaterGetStatus: () => tauriInvoke<AppUpdateStatus>('updater_get_status'),
  updaterCheckNow: () => tauriInvoke<AppUpdateStatus>('updater_check_now'),
  updaterDownloadUpdate: () => tauriInvoke<AppUpdateStatus>('updater_download_update'),
  updaterCancelDownload: () => tauriInvoke<boolean>('updater_cancel_download'),
  updaterSkipVersion: (version: string) =>
    tauriInvoke<AppUpdateStatus>('updater_skip_version', { version }),
  updaterInstallAndRestart: (closeRunningProfiles: boolean) =>
    tauriInvoke<void>('updater_install_and_restart', { closeRunningProfiles }),
  updaterOpenStagedDir: () => tauriInvoke<void>('updater_open_staged_dir'),
};
