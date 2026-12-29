import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type {
  ActivePairingView,
  ActivityEntry,
  AiProfileSummary,
  ClickArgs,
  PageDiagnostics,
  PageIdle,
  PageRecovery,
  PageSnapshot,
  SnapshotArgs,
  TypeArgs,
  WaitIdleArgs,
  AppUpdateStatus,
  BackupPreview,
  BatchCloneProfilePayload,
  BatchProfileEditPayload,
  BookmarkItem,
  BootstrapState,
  BridgeSnapshot,
  CatalogKernel,
  CdpTarget,
  CloudBookmark,
  ControlApiStatus,
  CookieParsePreview,
  CookieTransferReport,
  CompactDatabaseReport,
  CustomWebPluginInput,
  DeduplicateRoutesReport,
  DetectedEngine,
  DirectDownloadInput,
  DirectLinkProbe,
  EngineFamily,
  EnvironmentAuditReport,
  EnvMergeSummary,
  ExtensionEntry,
  FingerprintConfig,
  InboxItem,
  InlineProfileUpdatePayload,
  InstalledKernel,
  IntegrityHealthReport,
  IntegrityRepairReport,
  KernelDownloadProgressEvent,
  KernelMaintenanceReport,
  KernelStorageRepairReport,
  LaunchMode,
  LayoutMode,
  LinkReport,
  RadarHealth,
  RadarView,
  LpenvExportReport,
  LpenvImportReport,
  LpenvPreviewReport,
  MediaDownloadInput,
  MediaEngineStatus,
  MemoryTelemetrySnapshot,
  FreezeTabsReport,
  CacheScanReport,
  CacheCleanReport,
  MigrationReport,
  NetworkLogEntry,
  NetworkRulesConfig,
  PageScreenshot,
  ParsedCloudLink,
  ParsedMediaInfo,
  ParsedProxyPreview,
  PendingPairView,
  PlatformAccountInput,
  PlatformAccountView,
  Preferences,
  ProbeResult,
  ProfileConfig,
  ProfileCookiesView,
  ProfileStatusEvent,
  ProfileTabsEvent,
  ProfileView,
  ProxyProbeProgressEvent,
  ProxyTrafficEvent,
  PruneCachesReport,
  PurgeTrashReport,
  RemotePeerTab,
  RouteInput,
  RouteView,
  RunningSessionView,
  RunningTabItem,
  ScreencastFrameEvent,
  ScreencastInput,
  ScreencastSessionInfo,
  StorageUsageReport,
  SyncFileReceivedEvent,
  SyncInboxUpdatedEvent,
  SyncSendFileResult,
  SyncSendInboxResult,
  SyncStateChangedEvent,
  SyncStatusView,
  SyncWorkbenchUpdatedEvent,
  ThemeMode,
  TotpPreview,
  TransferRecord,
  UpdateDownloadProgress,
  WindowRectView,
  WorkbenchOverview,
  WorkbenchPluginView,
  WorkbenchSyncResponse,
  WorkbenchToolProgressEvent,
} from './types';

export type UnlistenFn = () => void;

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

async function tauriInvoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (!isTauriRuntime()) {
    const { mockInvoke } = await import('./mockClient');
    return mockInvoke<T>(cmd, args);
  }
  return invoke<T>(cmd, args);
}

async function tauriListen<T>(
  event: string,
  handler: (payload: T) => void
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  return listen<T>(event, (ev) => handler(ev.payload));
}

import type { AdbDevice, CompanionStatus, CloudSyncConfigView, CloudDiff, RemoteControlEvent } from './types';

export const api = {
  diagnostics:(reset=false)=>tauriInvoke<LinkReport>('sync_run_diagnostics',{reset}),
  copyGuide:(kind:string)=>tauriInvoke<void>('ai_copy_guide',{kind}),
  installOnExit:(enabled:boolean)=>tauriInvoke<AppUpdateStatus>('updater_set_install_on_exit',{enabled}),
  quota: (input: Record<string,unknown>)=>tauriInvoke<RadarView>('ai_quota_command',{input}),
  quotaHealth: () => tauriInvoke<RadarHealth>('ai_quota_command', { input: { action: 'self_test' } }),
  onQuota: (cb:(v:{kind:string;payload:{reason?:string;toName?:string}})=>void)=>tauriListen('ai-quota-changed',cb),
  onPeerEvent:(cb:(v:{nodeId:string;topic:string;kind:string})=>void)=>tauriListen('sync-peer-event',cb),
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
  onRemote: (cb: (v: RemoteControlEvent) => void) => tauriListen('sync-pc-control-event', cb),
  onScrcpy: (cb: (v: { percent: number }) => void) => tauriListen('companion-scrcpy-progress', cb),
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
    tauriInvoke<{status?: string;restoreId?:string}>('cloud_sync_pull_commit', { selectedUuids, includeWorkbench }),
  // System & Window
  getBootstrapState: () => {
    if (typeof window !== 'undefined') {
      if (!window.__LUMA_PERF__) {
        window.__LUMA_PERF__ = {
          tableRenders: 0,
          rowCellRenders: {},
          trafficCellRenders: {},
          bootstrapFetchCalls: 0,
          optimisticRollbacks: 0,
        };
      }
      window.__LUMA_PERF__.bootstrapFetchCalls += 1;
    }
    const first = window.__LUMA_PERF__?.bootstrapFetchCalls === 1;
    type Packed = BootstrapState & { compactProfiles?: boolean };
    const host = window as Window & { __lumaBoot?: Promise<Packed> };
    const pending = host.__lumaBoot;
    delete host.__lumaBoot;
    if (first && !pending) performance.mark('boot-send');
    const boot = pending ?? tauriInvoke<Packed>('get_bootstrap_state', { compact: true });
    return boot.then((b) => {
      if (first && !pending) performance.mark('boot-reply');
      if (b.compactProfiles) {
        const q = b.prefs.quick;
        const base = q.fingerprint;
        // Never share mutable arrays with preferences or a neighbouring profile.
        for (const p of b.profiles) {
          const d = p.config;
          const fp = d.fingerprint;
          p.config = {
            ...q,
            ...d,
            tags: d.tags ?? q.tags.slice(),
            pages: d.pages ?? q.pages.slice(),
            extensions: d.extensions ?? q.extensions.slice(),
            extensionIds: d.extensionIds ?? q.extensionIds.slice(),
            fingerprint: {
              ...base,
              ...fp,
              languages: fp.languages ?? base.languages.slice(),
              fonts: fp.fonts ?? base.fonts.slice(),
              portScanAllowlist: fp.portScanAllowlist ?? base.portScanAllowlist.slice(),
            },
          };
        }
        delete b.compactProfiles;
      }
      return b;
    });
  },
  getPrefs: () => tauriInvoke<Preferences>('get_prefs'),
  savePrefs: (prefs: Preferences) => tauriInvoke<Preferences>('save_prefs', { prefs }),
  suspendIdle: () => tauriInvoke<void>('window_suspend_idle'),
  windowMinimize: () => tauriInvoke<void>('window_minimize'),
  windowToggleMaximize: () => tauriInvoke<boolean>('window_toggle_maximize'),
  windowClose: () => tauriInvoke<void>('window_close'),
  windowHideToTray: () => tauriInvoke<boolean>('window_hide_to_tray'),
  windowStartDragging: () => tauriInvoke<void>('window_start_dragging'),
  windowIsMaximized: () => tauriInvoke<boolean>('window_is_maximized'),
  windowSetTheme: (theme: ThemeMode) => tauriInvoke<void>('window_set_theme', { theme }),
  setWindowAppearance: (theme: ThemeMode, reduceTransparency: boolean) =>
    tauriInvoke<void>('set_window_appearance', { theme, reduceTransparency }),
  copyToClipboard: (text: string) => tauriInvoke<void>('copy_to_clipboard', { text }),
  listActivities: () => tauriInvoke<ActivityEntry[]>('list_activities'),
  clearActivities: () => tauriInvoke<void>('clear_activities'),
  markActivitiesRead: () => tauriInvoke<void>('mark_activities_read'),
  openDataDir: () => tauriInvoke<void>('open_data_dir'),

  // Data, Backup & v1.2 Migration
  exportSettingsJson: (destPath: string) =>
    tauriInvoke<number>('export_settings_json', { destPath }),
  importSettingsPreview: (rawText: string) =>
    tauriInvoke<ProfileConfig[]>('import_settings_preview', { rawText }),
  importSettingsCommit: (rawText: string) =>
    tauriInvoke<number[]>('import_settings_commit', { rawText }),
  importV12Data: (sourcePath?: string) =>
    tauriInvoke<MigrationReport>('import_v12_data', { sourcePath: sourcePath ?? null }),
  exportProfileBackup: (profileId: number, destPath: string, encrypt: boolean) =>
    tauriInvoke<void>('export_profile_backup', { profileId, destPath, encrypt }),
  previewProfileBackup: (profileId: number, sourcePath: string) =>
    tauriInvoke<BackupPreview>('preview_profile_backup', { profileId, sourcePath }),
  restoreProfileBackup: (profileId: number, sourcePath: string) =>
    tauriInvoke<ProfileView>('restore_profile_backup', { profileId, sourcePath }),
  clearProfileData: (profileId: number, clearAll: boolean) =>
    tauriInvoke<void>('clear_profile_data', { profileId, clearAll }),
  analyzeStorageUsage: () => tauriInvoke<StorageUsageReport>('analyze_storage_usage'),
  pruneProfileCaches: (ids?: number[]) =>
    tauriInvoke<PruneCachesReport>('prune_profile_caches', { ids: ids ?? null }),
  compactDatabase: () => tauriInvoke<CompactDatabaseReport>('compact_database'),
  runIntegrityHealthCheck: () =>
    tauriInvoke<IntegrityHealthReport>('run_integrity_health_check'),
  repairIntegrityIssues: () =>
    tauriInvoke<IntegrityRepairReport>('repair_integrity_issues'),
  exportActivityLogs: (format: 'json' | 'csv', destPath?: string) =>
    tauriInvoke<string>('export_activity_logs', { format, destPath: destPath ?? null }),

  // Profiles, Projects, Templates, Tags, Live Tabs
  listProfiles: () => tauriInvoke<ProfileView[]>('list_profiles'),
  saveProfile: (id: number, config: ProfileConfig, count = 1) =>
    tauriInvoke<number[]>('save_profile', { id, config, count }),
  inlineUpdateProfile: (payload: InlineProfileUpdatePayload) =>
    tauriInvoke<ProfileView>('inline_update_profile', { payload }),
  cloneProfile: (id: number) => tauriInvoke<ProfileView>('clone_profile', { id }),
  batchCloneProfile: (payload: BatchCloneProfilePayload) =>
    tauriInvoke<ProfileView[]>('batch_clone_profile', { payload }),
  listProfileBookmarks: (profileId: number) =>
    tauriInvoke<BookmarkItem[]>('list_profile_bookmarks', { profileId }),
  saveProfileBookmarks: (profileId: number, items: BookmarkItem[]) =>
    tauriInvoke<BookmarkItem[]>('save_profile_bookmarks', { profileId, items }),
  batchApplyBookmarks: (profileIds: number[], items: BookmarkItem[]) =>
    tauriInvoke<number>('batch_apply_bookmarks', { profileIds, items }),
  deleteProfiles: (ids: number[], permanent = false) =>
    tauriInvoke<void>('delete_profiles', { ids, permanent }),
  restoreProfiles: (ids: number[]) => tauriInvoke<void>('restore_profiles', { ids }),
  purgeTrashedProfiles: (ids?: number[]) =>
    tauriInvoke<PurgeTrashReport>('purge_trashed_profiles', { ids: ids ?? null }),
  reorderProfiles: (orderedIds: number[]) =>
    tauriInvoke<void>('reorder_profiles', { orderedIds }),
  batchEditProfiles: (payload: BatchProfileEditPayload) =>
    tauriInvoke<number>('batch_edit_profiles', { payload }),
  generateFingerprint: (
    os?: FingerprintConfig['os'],
    current?: FingerprintConfig,
    scope = 'all',
    alignKernelMajor?: string
  ) =>
    tauriInvoke<FingerprintConfig>('generate_fingerprint', {
      os: os ?? null,
      current: current ?? null,
      scope,
      alignKernelMajor: alignKernelMajor ?? null,
    }),
  openProfile: (id: number, mode?: LaunchMode, urls?: string[]) =>
    tauriInvoke<RunningSessionView>('open_profile', {
      id,
      mode: mode ?? null,
      urls: urls ?? null,
    }),
  switchProfileMode: (id: number, mode: LaunchMode) =>
    tauriInvoke<RunningSessionView>('switch_profile_mode', { id, mode }),
  freezeProfileBackgroundTabs: (profileId: number, keepTargetId?: string) =>
    tauriInvoke<FreezeTabsReport>('freeze_profile_background_tabs', { profileId, keepTargetId }),
  scanBrowserCaches: () => tauriInvoke<CacheScanReport>('scan_browser_caches'),
  cleanBrowserCaches: (profileId?: number) =>
    tauriInvoke<CacheCleanReport>('clean_browser_caches', { profileId }),
  getMemoryTelemetry: () => tauriInvoke<MemoryTelemetrySnapshot>('get_memory_telemetry'),
  getAiActivityOverview: () => tauriInvoke<AiProfileSummary[]>('get_ai_activity_overview'),
  getProfileAiTimeline: (profileId: number) =>
    tauriInvoke<AiProfileSummary>('get_profile_ai_timeline', { profileId }),
  setProfileHumanTakeover: (profileId: number, active: boolean, durationSecs = 120, reason?: string) =>
    tauriInvoke<AiProfileSummary>('set_profile_human_takeover', { profileId, active, durationSecs, reason }),
  recoverProfilePage: (profileId: number, url?: string, targetId?: string) =>
    tauriInvoke<PageRecovery>('recover_profile_page', { profileId, url, targetId }),
  pageDiagnostics: (profileId: number) => tauriInvoke<PageDiagnostics>('page_diagnostics', { profileId }),
  pageSnapshot: (profileId: number, args: SnapshotArgs = {}) =>
    tauriInvoke<PageSnapshot>('page_snapshot', { profileId, args }),
  pageWaitIdle: (profileId: number, args: WaitIdleArgs = {}) =>
    tauriInvoke<PageIdle>('page_wait_idle', { profileId, args }),
  pageClick: (profileId: number, args: ClickArgs) =>
    tauriInvoke<{ matched: boolean; clicked: boolean }>('page_click', { profileId, args }),
  pageType: (profileId: number, args: TypeArgs) =>
    tauriInvoke<{ matched: boolean; typed: boolean }>('page_type', { profileId, args }),
  startProfileScreencast: (
    profileId: number,
    targetId?: string | null,
    maxWidth = 1280,
    maxHeight = 800,
    quality = 72
  ) =>
    tauriInvoke<ScreencastSessionInfo>('start_profile_screencast', {
      profileId,
      targetId: targetId ?? null,
      maxWidth,
      maxHeight,
      quality,
    }),
  stopProfileScreencast: (profileId: number) =>
    tauriInvoke<boolean>('stop_profile_screencast', { profileId }),
  sendScreencastInput: (profileId: number, input: ScreencastInput) =>
    tauriInvoke<void>('send_screencast_input', { profileId, input }),
  captureProfileScreenshot: (profileId: number, targetId?: string | null) =>
    tauriInvoke<PageScreenshot>('capture_profile_screenshot', {
      profileId,
      targetId: targetId ?? null,
    }),
  auditProfileEnvironment: (
    profileId?: number | null,
    config?: ProfileConfig | null,
    runLiveCheck = false
  ) =>
    tauriInvoke<EnvironmentAuditReport>('audit_profile_environment', {
      profileId: profileId ?? null,
      config: config ?? null,
      runLiveCheck,
    }),
  fixProfileEnvironment: (profileId: number) =>
    tauriInvoke<EnvironmentAuditReport>('fix_profile_environment', { profileId }),
  updateProfileNetworkRules: (profileId: number, rules: NetworkRulesConfig) =>
    tauriInvoke<NetworkRulesConfig>('update_profile_network_rules', { profileId, rules }),
  getProfileNetworkLogs: (profileId: number) =>
    tauriInvoke<NetworkLogEntry[]>('get_profile_network_logs', { profileId }),
  clearProfileNetworkLogs: (profileId: number) =>
    tauriInvoke<boolean>('clear_profile_network_logs', { profileId }),
  closeProfile: (id: number) => tauriInvoke<void>('close_profile', { id }),
  closeAllProfiles: () => tauriInvoke<number>('close_all_profiles'),
  focusProfile: (id: number) => tauriInvoke<boolean>('focus_profile', { id }),
  listRunningWindowRects: (ids?: number[]) =>
    tauriInvoke<WindowRectView[]>('list_running_window_rects', { ids: ids ?? null }),
  arrangeWindows: (mode: LayoutMode, ids?: number[], project?: string) =>
    tauriInvoke<number>('arrange_windows', {
      mode,
      ids: ids ?? null,
      project: project ?? null,
    }),
  listAllRunningTabs: () => tauriInvoke<RunningTabItem[]>('list_all_running_tabs'),
  listProfileTabs: (profileId: number) =>
    tauriInvoke<CdpTarget[]>('list_profile_tabs', { profileId }),
  createProfileTab: (profileId: number, url: string) =>
    tauriInvoke<CdpTarget>('create_profile_tab', { profileId, url }),
  activateProfileTab: (profileId: number, targetId: string) =>
    tauriInvoke<void>('activate_profile_tab', { profileId, targetId }),
  closeProfileTab: (profileId: number, targetId: string) =>
    tauriInvoke<void>('close_profile_tab', { profileId, targetId }),
  saveTemplate: (name: string, config: ProfileConfig) =>
    tauriInvoke<ProfileConfig[]>('save_template', { name, config }),
  deleteTemplate: (name: string) => tauriInvoke<ProfileConfig[]>('delete_template', { name }),
  saveProject: (name: string) => tauriInvoke<void>('save_project', { name }),
  renameProject: (oldName: string, newName: string) =>
    tauriInvoke<void>('rename_project', { oldName, newName }),
  deleteProject: (name: string) => tauriInvoke<void>('delete_project', { name }),
  toggleFavoriteProject: (name: string) =>
    tauriInvoke<void>('toggle_favorite_project', { name }),
  setProjectLayout: (name: string, layout: LayoutMode) =>
    tauriInvoke<void>('set_project_layout', { name, layout }),
  openProjectProfiles: (name: string) =>
    tauriInvoke<number[]>('open_project_profiles', { name }),
  closeProjectProfiles: (name: string) =>
    tauriInvoke<number>('close_project_profiles', { name }),
  saveTag: (oldName: string, newName: string, color: number) =>
    tauriInvoke<void>('save_tag', { oldName, newName, color }),
  deleteTag: (name: string) => tauriInvoke<void>('delete_tag', { name }),
  dismissRecovery: () => tauriInvoke<void>('dismiss_recovery'),
  restoreRecoverySession: () => tauriInvoke<number[]>('restore_recovery_session'),

  // Proxies & Live Bridge
  listRoutes: () => tauriInvoke<RouteView[]>('list_routes'),
  saveRoute: (input: RouteInput) => tauriInvoke<RouteView>('save_route', { input }),
  deleteRoutes: (ids: string[]) => tauriInvoke<void>('delete_routes', { ids }),
  deduplicateRoutes: () => tauriInvoke<DeduplicateRoutesReport>('deduplicate_routes'),
  batchUpdateRouteGroup: (ids: string[], group: string) =>
    tauriInvoke<number>('batch_update_route_group', { ids, group }),
  smartParseProxies: (rawText: string) =>
    tauriInvoke<ParsedProxyPreview[]>('smart_parse_proxies', { rawText }),
  batchImportRoutes: (rawText: string, group: string) =>
    tauriInvoke<number>('batch_import_routes', { rawText, group }),
  assignProxiesToProfiles: (
    profileIds: number[],
    routeIds: string[],
    distinct: boolean,
    syncGeo: boolean,
    fastestHealthy = false
  ) =>
    tauriInvoke<number>('assign_proxies_to_profiles', {
      profileIds,
      routeIds,
      distinct,
      syncGeo,
      fastestHealthy,
    }),
  probeProxies: (routeIds: string[]) =>
    tauriInvoke<ProbeResult[]>('probe_proxies', { routeIds }),
  probeLocalNetwork: () => tauriInvoke<ProbeResult>('probe_local_network'),
  probeProxyAddress: (proxy: string) =>
    tauriInvoke<ProbeResult>('probe_proxy_address', { proxy }),
  syncRouteGeoToBoundProfiles: (routeId: string) =>
    tauriInvoke<number>('sync_route_geo_to_bound_profiles', { routeId }),
  hotSwapProxy: (profileId: number, proxyOrRouteId: string, isRouteId = false) =>
    tauriInvoke<BridgeSnapshot>('hot_swap_proxy', {
      profileId,
      proxyOrRouteId,
      isRouteId,
    }),
  syncProfileGeoFromProxy: (profileId: number) =>
    tauriInvoke<ProfileView>('sync_profile_geo_from_proxy', { profileId }),
  getBridgeSnapshot: (profileId: number) =>
    tauriInvoke<BridgeSnapshot | null>('get_bridge_snapshot', { profileId }),

  // Kernels
  listDetectedEngines: () => tauriInvoke<DetectedEngine[]>('list_detected_engines'),
  listInstalledKernels: () => tauriInvoke<InstalledKernel[]>('list_installed_kernels'),
  fetchKernelCatalog: (forceRefresh = false) =>
    tauriInvoke<CatalogKernel[]>('fetch_kernel_catalog', { forceRefresh }),
  installKernelFromCatalog: (kernel: CatalogKernel) =>
    tauriInvoke<InstalledKernel>('install_kernel_from_catalog', { kernel }),
  cancelKernelDownload: (kernelId: string) =>
    tauriInvoke<boolean>('cancel_kernel_download', { kernelId }),
  installKernelFromZip: (
    family: EngineFamily,
    name: string,
    version: string,
    zipPath: string,
    expectedSha256 = ''
  ) =>
    tauriInvoke<InstalledKernel>('install_kernel_from_zip', {
      family,
      name,
      version,
      zipPath,
      expectedSha256,
    }),
  removeInstalledKernel: (kernelId: string) =>
    tauriInvoke<void>('remove_installed_kernel', { kernelId }),
  setActiveKernel: (family: EngineFamily, kernelId: string) =>
    tauriInvoke<void>('set_active_kernel', { family, kernelId }),
  setCustomEnginePath: (family: EngineFamily, path: string) =>
    tauriInvoke<DetectedEngine[]>('set_custom_engine_path', { family, path }),
  inspectKernelsHealth: (forceRefresh = false) =>
    tauriInvoke<KernelMaintenanceReport>('inspect_kernels_health', { forceRefresh }),
  repairKernelStorage: () =>
    tauriInvoke<KernelStorageRepairReport>('repair_kernel_storage'),
  repairOrUpdateKernel: (kernel: CatalogKernel) =>
    tauriInvoke<InstalledKernel>('repair_or_update_kernel', { kernel }),
  checkKernelUpdatesNow: (autoPullServo?: boolean) =>
    tauriInvoke<KernelMaintenanceReport>('check_kernel_updates_now', {
      autoPullServo: autoPullServo ?? null,
    }),

  // Extensions
  listExtensions: () => tauriInvoke<ExtensionEntry[]>('list_extensions'),
  importExtensionFolder: (folderPath: string, group: string, copy: boolean) =>
    tauriInvoke<ExtensionEntry>('import_extension_folder', { folderPath, group, copy }),
  importExtensionCrx: (crxPath: string, group: string) =>
    tauriInvoke<ExtensionEntry>('import_extension_crx', { crxPath, group }),
  updateExtensionGroup: (id: string, group: string) =>
    tauriInvoke<ExtensionEntry>('update_extension_group', { id, group }),
  attachExtensionToProfiles: (extensionId: string, profileIds: number[], syncExact = true) =>
    tauriInvoke<number>('attach_extension_to_profiles', { extensionId, profileIds, syncExact }),
  removeExtension: (id: string) => tauriInvoke<void>('remove_extension', { id }),

  // Platform Accounts & RFC 6238 TOTP
  listAccounts: () => tauriInvoke<PlatformAccountView[]>('list_accounts'),
  saveAccount: (input: PlatformAccountInput) =>
    tauriInvoke<PlatformAccountView>('save_account', { input }),
  batchSaveAccounts: (inputs: PlatformAccountInput[]) =>
    tauriInvoke<PlatformAccountView[]>('batch_save_accounts', { inputs }),
  deleteAccount: (id: string) => tauriInvoke<void>('delete_account', { id }),
  copyAccountPassword: (id: string) => tauriInvoke<void>('copy_account_password', { id }),
  previewAccountTotp: (id: string) => tauriInvoke<TotpPreview>('preview_account_totp', { id }),
  batchPreviewTotp: (ids: string[]) =>
    tauriInvoke<Record<string, TotpPreview>>('batch_preview_totp', { ids }),
  copyAccountTotp: (id: string) => tauriInvoke<TotpPreview>('copy_account_totp', { id }),
  openAccountInProfile: (id: string) => tauriInvoke<void>('open_account_in_profile', { id }),

  // Cookies
  listProfileCookies: (profileId: number) =>
    tauriInvoke<ProfileCookiesView>('list_profile_cookies', { profileId }),
  previewImportCookies: (profileId: number, rawText: string, defaultDomain = '') =>
    tauriInvoke<CookieParsePreview>('preview_import_cookies', {
      profileId,
      rawText,
      defaultDomain,
    }),
  importProfileCookies: (profileId: number, rawText: string, defaultDomain = '') =>
    tauriInvoke<number>('import_profile_cookies', { profileId, rawText, defaultDomain }),
  exportProfileCookies: (profileId: number, format: 'json' | 'netscape', destPath: string) =>
    tauriInvoke<number>('export_profile_cookies', { profileId, format, destPath }),
  clearProfileCookies: (profileId: number) =>
    tauriInvoke<void>('clear_profile_cookies', { profileId }),
  copyCookiesBetweenProfiles: (
    sourceId: number,
    targetIds: number[],
    domainFilter?: string
  ) =>
    tauriInvoke<CookieTransferReport>('copy_cookies_between_profiles', {
      sourceId,
      targetIds,
      domainFilter: domainFilter ?? null,
    }),

  // Local Control API & MCP
  getControlApiStatus: () => tauriInvoke<ControlApiStatus>('get_control_api_status'),
  setControlApiEnabled: (enabled: boolean, port?: number) =>
    tauriInvoke<ControlApiStatus>('set_control_api_enabled', { enabled, port: port ?? null }),
  rotateControlApiToken: () => tauriInvoke<ControlApiStatus>('rotate_control_api_token'),
  copyControlApiToken: () => tauriInvoke<void>('copy_control_api_token'),
  getMcpConfigSnippet: () => tauriInvoke<string>('get_mcp_config_snippet'),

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
  listTransfers: () => tauriInvoke<TransferRecord[]>('list_transfers'),
  cancelTransfer: (id: string) => tauriInvoke<boolean>('cancel_transfer', { id }),
  retryTransfer: (id: string) => tauriInvoke<TransferRecord>('retry_transfer', { id }),
  removeTransfer: (id: string) => tauriInvoke<boolean>('remove_transfer', { id }),
  clearFinishedTransfers: () => tauriInvoke<number>('clear_finished_transfers'),
  openTransferLocation: (id: string) => tauriInvoke<void>('open_transfer_location', { id }),
  saveWorkbenchCanvasLayout: (layout: unknown) =>
    tauriInvoke<void>('save_workbench_canvas_layout', { layout }),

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
  updaterGetStatus: () => tauriInvoke<AppUpdateStatus>('updater_get_status'),
  updaterCheckNow: () => tauriInvoke<AppUpdateStatus>('updater_check_now'),
  updaterDownloadUpdate: () => tauriInvoke<AppUpdateStatus>('updater_download_update'),
  updaterCancelDownload: () => tauriInvoke<boolean>('updater_cancel_download'),
  updaterSkipVersion: (version: string) =>
    tauriInvoke<AppUpdateStatus>('updater_skip_version', { version }),
  updaterInstallAndRestart: (closeRunningProfiles: boolean) =>
    tauriInvoke<void>('updater_install_and_restart', { closeRunningProfiles }),
  updaterOpenStagedDir: () => tauriInvoke<void>('updater_open_staged_dir'),

  // Events
  onStateChanged: (cb: (payload: { reason: string }) => void) =>
    tauriListen<{ reason: string }>('state-changed', cb),
  onProfileStatusChanged: (cb: (payload: ProfileStatusEvent) => void) =>
    tauriListen<ProfileStatusEvent>('profile-status-changed', cb),
  onTrafficBatch:(cb:(payload:ProxyTrafficEvent[])=>void)=>tauriListen<ProxyTrafficEvent[]>('proxy-traffic-batch',cb),
  onMemoryTelemetry: (cb: (payload: MemoryTelemetrySnapshot) => void) =>
    tauriListen<MemoryTelemetrySnapshot>('memory-telemetry', cb),
  onAiActivityUpdated: (cb: (payload: { profileId: number }) => void) =>
    tauriListen<{ profileId: number }>('ai-activity-updated', cb),
  onScreencastFrame: (cb: (payload: ScreencastFrameEvent) => void) =>
    tauriListen<ScreencastFrameEvent>('browser-screencast-frame', cb),
  onScreencastEnded: (cb: (payload: { profileId: number; targetId: string }) => void) =>
    tauriListen<{ profileId: number; targetId: string }>('browser-screencast-ended', cb),
  onProxyTraffic: (cb: (payload: ProxyTrafficEvent) => void) =>
    tauriListen<ProxyTrafficEvent>('proxy-traffic', cb),
  onProfileTabsUpdated: (cb: (payload: ProfileTabsEvent) => void) =>
    tauriListen<ProfileTabsEvent>('profile-tabs-updated', cb),
  onProxyProbeProgress: (cb: (payload: ProxyProbeProgressEvent) => void) =>
    tauriListen<ProxyProbeProgressEvent>('proxy-probe-progress', cb),
  onKernelDownloadProgress: (cb: (payload: KernelDownloadProgressEvent) => void) =>
    tauriListen<KernelDownloadProgressEvent>('kernel-download-progress', cb),
  onKernelMaintenanceUpdated: (cb: (payload: KernelMaintenanceReport) => void) =>
    tauriListen<KernelMaintenanceReport>('kernel-maintenance-updated', cb),
  onActivityLogged: (cb: (payload: ActivityEntry) => void) =>
    tauriListen<ActivityEntry>('activity-logged', cb),
  onManagerBackground: (cb: (hidden: boolean) => void) => tauriListen<boolean>('manager-background', cb),
  onWindowMaximizedChanged: (cb: (payload: { maximized: boolean }) => void) =>
    tauriListen<{ maximized: boolean }>('window-maximized-changed', cb),
  onCloseRequestedGuard: (cb: (payload: { runningCount: number }) => void) =>
    tauriListen<{ runningCount: number }>('close-requested-guard', cb),
  onWorkbenchTransferUpdated: (cb: (payload: TransferRecord) => void) =>
    tauriListen<TransferRecord>('workbench-transfer-updated', cb),
  onWorkbenchToolProgress: (cb: (payload: WorkbenchToolProgressEvent) => void) =>
    tauriListen<WorkbenchToolProgressEvent>('workbench-tool-progress', cb),
  onSyncPairRequest: (cb: (payload: PendingPairView) => void) =>
    tauriListen<PendingPairView>('sync-pair-request', cb),
  onSyncStateChanged: (cb: (payload: SyncStateChangedEvent) => void) =>
    tauriListen<SyncStateChangedEvent>('sync-state-changed', cb),
  onSyncInboxReceived: (cb: (payload: InboxItem) => void) =>
    tauriListen<InboxItem>('sync-inbox-received', cb),
  onSyncInboxUpdated: (cb: (payload: SyncInboxUpdatedEvent) => void) =>
    tauriListen<SyncInboxUpdatedEvent>('sync-inbox-updated', cb),
  onSyncWorkbenchUpdated: (cb: (payload: SyncWorkbenchUpdatedEvent) => void) =>
    tauriListen<SyncWorkbenchUpdatedEvent>('sync-workbench-updated', cb),
  onSyncFileReceived: (cb: (payload: SyncFileReceivedEvent) => void) =>
    tauriListen<SyncFileReceivedEvent>('sync-file-received', cb),
  onAppUpdateProgress: (cb: (payload: UpdateDownloadProgress) => void) =>
    tauriListen<UpdateDownloadProgress>('app-update-progress', cb),
};
