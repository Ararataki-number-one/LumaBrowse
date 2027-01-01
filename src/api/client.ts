import { tauriInvoke } from './transport';
import { getPerfCounters } from '../runtime/perfCounters';
import { events } from './events';
import { syncClient } from './syncClient';
import { workbenchClient } from './workbenchClient';
export { isTauriRuntime, type UnlistenFn } from './transport';

import type {
  AiProfileSummary,
  BackupPreview,
  BatchCloneProfilePayload,
  BatchProfileEditPayload,
  BookmarkItem,
  BootstrapState,
  BridgeSnapshot,
  CacheCleanReport,
  CacheScanReport,
  CatalogKernel,
  CdpTarget,
  CompactDatabaseReport,
  ControlApiStatus,
  CookieParsePreview,
  CookieTransferReport,
  DeduplicateRoutesReport,
  DetectedEngine,
  EngineFamily,
  EnvironmentAuditReport,
  ExtensionEntry,
  FingerprintConfig,
  FreezeTabsReport,
  InlineProfileUpdatePayload,
  InstalledKernel,
  IntegrityHealthReport,
  IntegrityRepairReport,
  KernelMaintenanceReport,
  KernelStorageRepairReport,
  LaunchMode,
  LayoutMode,
  MemoryTelemetrySnapshot,
  MigrationReport,
  NetworkLogEntry,
  NetworkRulesConfig,
  PageRecovery,
  ParsedProxyPreview,
  PlatformAccountInput,
  PlatformAccountView,
  Preferences,
  ProbeResult,
  ProfileConfig,
  ProfileCookiesView,
  ProfileView,
  PruneCachesReport,
  PurgeTrashReport,
  RadarHealth,
  RadarView,
  RouteInput,
  RouteView,
  RunningSessionView,
  RunningTabItem,
  ScreencastInput,
  ScreencastSessionInfo,
  StorageUsageReport,
  ThemeMode,
  TotpPreview,
} from './types';

export const api = {
  ...events,
  ...syncClient,
  ...workbenchClient,

  // System & Window
  getBootstrapState: () => {
    const first = ++getPerfCounters().bootstrapFetchCalls === 1;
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
  windowIsMaximized: () => tauriInvoke<boolean>('window_is_maximized'),
  windowSetTheme: (theme: ThemeMode) => tauriInvoke<void>('window_set_theme', { theme }),
  setWindowAppearance: (theme: ThemeMode, reduceTransparency: boolean) =>
    tauriInvoke<void>('set_window_appearance', { theme, reduceTransparency }),
  copyToClipboard: (text: string) => tauriInvoke<void>('copy_to_clipboard', { text }),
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
  parseFingerprintPreset: (rawText: string, current: FingerprintConfig) =>
    tauriInvoke<FingerprintConfig>('parse_fingerprint_preset', { rawText, current }),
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
  getMemoryTelemetry: (forceRefresh = false) =>
    tauriInvoke<MemoryTelemetrySnapshot>('get_memory_telemetry', { forceRefresh }),
  copyGuide: (kind: string) => tauriInvoke<void>('ai_copy_guide', { kind }),
  quota: (input: Record<string, unknown>) => tauriInvoke<RadarView>('ai_quota_command', { input }),
  quotaHealth: () => tauriInvoke<RadarHealth>('ai_quota_command', { input: { action: 'self_test' } }),
  getAiActivityOverview: () => tauriInvoke<AiProfileSummary[]>('get_ai_activity_overview'),
  getProfileAiTimeline: (profileId: number) =>
    tauriInvoke<AiProfileSummary>('get_profile_ai_timeline', { profileId }),
  setProfileHumanTakeover: (profileId: number, active: boolean, durationSecs = 120, reason?: string) =>
    tauriInvoke<AiProfileSummary>('set_profile_human_takeover', { profileId, active, durationSecs, reason }),
  recoverProfilePage: (profileId: number, url?: string, targetId?: string) =>
    tauriInvoke<PageRecovery>('recover_profile_page', { profileId, url, targetId }),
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
  updateProfileNetworkRules: (profileId: number, rules: NetworkRulesConfig) =>
    tauriInvoke<NetworkRulesConfig>('update_profile_network_rules', { profileId, rules }),
  getProfileNetworkLogs: (profileId: number) =>
    tauriInvoke<NetworkLogEntry[]>('get_profile_network_logs', { profileId }),
  clearProfileNetworkLogs: (profileId: number) =>
    tauriInvoke<boolean>('clear_profile_network_logs', { profileId }),
  closeProfile: (id: number) => tauriInvoke<void>('close_profile', { id }),
  closeAllProfiles: () => tauriInvoke<number>('close_all_profiles'),
  focusProfile: (id: number) => tauriInvoke<boolean>('focus_profile', { id }),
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
  dismissRecovery: () => tauriInvoke<void>('dismiss_recovery'),
  restoreRecoverySession: () => tauriInvoke<number[]>('restore_recovery_session'),

  // Proxies & Live Bridge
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

  // Kernels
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
  setControlApiEnabled: (enabled: boolean, port?: number) =>
    tauriInvoke<ControlApiStatus>('set_control_api_enabled', { enabled, port: port ?? null }),
  rotateControlApiToken: () => tauriInvoke<ControlApiStatus>('rotate_control_api_token'),
  copyControlApiToken: () => tauriInvoke<void>('copy_control_api_token'),
  getMcpConfigSnippet: () => tauriInvoke<string>('get_mcp_config_snippet'),
};
