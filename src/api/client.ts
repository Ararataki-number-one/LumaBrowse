import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type {
  ActivityEntry,
  BackupPreview,
  BatchCloneProfilePayload,
  BatchProfileEditPayload,
  BookmarkItem,
  BootstrapState,
  BridgeSnapshot,
  CatalogKernel,
  CdpTarget,
  ControlApiStatus,
  CookieParsePreview,
  DeduplicateRoutesReport,
  DetectedEngine,
  EngineFamily,
  ExtensionEntry,
  FingerprintConfig,
  InlineProfileUpdatePayload,
  InstalledKernel,
  KernelDownloadProgressEvent,
  LayoutMode,
  MigrationReport,
  ParsedProxyPreview,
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
  RouteInput,
  RouteView,
  StorageUsageReport,
  ThemeMode,
  TotpPreview,
  WindowRectView,
} from './types';

export type UnlistenFn = () => void;

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

async function tauriInvoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (!isTauriRuntime()) {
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

// ---------- Built-in high-fidelity mock fallback for browser preview & UI unit tests ----------
const MOCK_NOW = Math.floor(Date.now() / 1000);

function defaultMockFingerprint(
  os: FingerprintConfig['os'] = 'windows',
  tz = 'Asia/Tokyo',
  lang = ['ja-JP', 'ja']
): FingerprintConfig {
  return {
    enabled: true,
    seed: 1024881123,
    os,
    osVersion: os === 'macos' ? '15.2' : '11',
    browserVersion: '148',
    userAgentMode: 'auto',
    userAgent:
      os === 'macos'
        ? 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/148.0.0.0 Safari/537.36'
        : 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/148.0.0.0 Safari/537.36',
    platform: os === 'macos' ? 'MacIntel' : 'Win32',
    languageMode: 'custom',
    languages: lang,
    timezoneMode: 'custom',
    timezone: tz,
    geolocationMode: 'prompt',
    geoLatitude: 35.6762,
    geoLongitude: 139.6503,
    geoAccuracy: 35,
    webrtc: 'disabled',
    webrtcPublicIp: '',
    webrtcLocalIp: '',
    screenMode: 'custom',
    screenWidth: 1920,
    screenHeight: 1080,
    colorDepth: 24,
    devicePixelRatio: os === 'macos' ? 2 : 1,
    cpuCores: 8,
    deviceMemory: 16,
    canvas: 'noise',
    webglImage: 'noise',
    webglMetadata: 'custom',
    webglVendor: os === 'macos' ? 'Google Inc. (Apple)' : 'Google Inc. (NVIDIA)',
    webglRenderer:
      os === 'macos'
        ? 'ANGLE (Apple, ANGLE Metal Renderer: Apple M3, Unspecified Version)'
        : 'ANGLE (NVIDIA, NVIDIA GeForce RTX 4060 Direct3D11 vs_5_0 ps_5_0, D3D11)',
    audio: 'noise',
    clientRects: 'noise',
    fontsMode: 'custom',
    fonts: ['Arial', 'Segoe UI', 'Microsoft YaHei', 'Verdana'],
    mediaDevices: 'noise',
    mediaMicrophones: 1,
    mediaCameras: 1,
    mediaSpeakers: 1,
    speechVoices: 'noise',
    doNotTrack: 'default',
    portScanProtection: true,
    portScanAllowlist: [],
    hardwareAcceleration: true,
    deviceName: 'DESKTOP-LUMA01',
    macAddress: '02:A1:4C:9E:12:08',
  };
}

function defaultMockProfileConfig(
  name: string,
  os: FingerprintConfig['os'] = 'windows',
  tz = 'Asia/Tokyo',
  lang = ['ja-JP', 'ja']
): ProfileConfig {
  return {
    fingerprint: defaultMockFingerprint(os, tz, lang),
    runtime: 'chromium',
    runtimeVersion: '',
    extensionIds: [],
    extensions: [],
    bridgeAlways: true,
    name,
    group: '',
    note: '',
    tags: [],
    home: '',
    pages: [],
    proxy: '',
    engine: 'google',
    restore: false,
    mute: false,
    restricted: false,
    blockImages: false,
    blockMedia: false,
    zoom: 100,
    width: 1280,
    height: 840,
    theme: 'system',
    placement: 'default',
  };
}

const mockState: BootstrapState = {
  version: '2.10.0',
  dataDir: 'C:\\Users\\Demo\\AppData\\Local\\LumaBrowse-v2',
  backgroundTestMode: false,
  profiles: [
    {
      id: 1,
      config: {
        ...defaultMockProfileConfig('日本旗舰店 · 01', 'windows', 'Asia/Tokyo', ['ja-JP', 'ja']),
        note: 'Amazon JP 主店铺运营',
        tags: ['Amazon', 'VIP'],
      },
      proxyDisplay: 'SOCKS5 · jp-edge.luma.test:1080 (已认证)',
      hasProxyAuth: true,
      archived: false,
      pinned: true,
      favorite: true,
      color: 1,
      lastUsed: MOCK_NOW - 120,
      created: MOCK_NOW - 86400,
      modified: MOCK_NOW - 120,
      trashed: 0,
      bookmarksCount: 4,
    },
    {
      id: 2,
      config: {
        ...defaultMockProfileConfig('美西投放 · 02', 'macos', 'America/Los_Angeles', [
          'en-US',
          'en',
        ]),
        note: 'TikTok Ads 美区投放',
        tags: ['US', 'Ads'],
      },
      proxyDisplay: 'HTTP · us-west.luma.test:8080 (已认证)',
      hasProxyAuth: true,
      archived: false,
      pinned: false,
      favorite: false,
      color: 2,
      lastUsed: MOCK_NOW - 3600,
      created: MOCK_NOW - 172800,
      modified: MOCK_NOW - 3600,
      trashed: 0,
      bookmarksCount: 2,
    },
  ],
  projects: [
    {
      name: '',
      label: '默认项目',
      count: 2,
      running: 0,
      favorite: false,
      layout: 'grid',
    },
  ],
  routes: [
    {
      id: 'route-demo-jp',
      name: '东京住宅静态 01',
      addressDisplay: 'SOCKS5 · jp-edge.luma.test:1080 (已认证)',
      scheme: 'socks5',
      hostPort: 'jp-edge.luma.test:1080',
      hasAuth: true,
      note: '独享住宅 IP',
      group: '日本线路',
      country: 'Japan',
      countryCode: 'JP',
      city: 'Tokyo',
      timezone: 'Asia/Tokyo',
      asn: 'AS2516',
      isp: 'KDDI Corporation',
      lastIp: '38.47.105.48',
      lastLatencyMs: 42,
      lastError: '',
      lastCheckedAt: MOCK_NOW - 60,
      created: MOCK_NOW - 86400,
    },
  ],
  accounts: [
    {
      id: 'acc-demo-1',
      profileId: 1,
      platform: 'Amazon JP Seller',
      url: 'https://sellercentral.amazon.co.jp/',
      username: 'seller-jp@lumabrowse.dev',
      hasPassword: true,
      hasTotp: true,
      note: 'DPAPI 加密主账号',
      updated: MOCK_NOW - 600,
    },
  ],
  extensions: [],
  templates: [],
  installedKernels: [],
  detectedEngines: [
    {
      family: 'chromium',
      name: 'Fingerprint-Chromium / Chrome',
      available: true,
      version: '148.0.7778.215',
      path: 'C:\\Users\\Demo\\AppData\\Local\\LumaBrowse-v2\\engines\\fp-chromium-148.0.7778.215\\chrome.exe',
      customPath: '',
      detectedName: 'Fingerprint-Chromium',
      isFingerprintPatched: true,
      capabilities: ['C++ 底层指纹核', '持久 CDP', '原生扩展加载', 'SOCKS5 认证', '运行中热切代理'],
    },
    {
      family: 'camoucat',
      name: 'Camoucat (Gecko C++ 指纹)',
      available: false,
      version: '',
      path: '',
      customPath: '',
      detectedName: '',
      isFingerprintPatched: true,
      capabilities: ['Gecko C++ 底层指纹', '高风控抗检测', 'SOCKS5 认证', '运行中热切代理'],
    },
  ],
  prefs: {
    compact: false,
    hideNotes: false,
    hiddenColumns: ['created', 'modified'],
    columnWidths: {},
    perPage: 20,
    quick: defaultMockProfileConfig('快捷窗口'),
    tags: { Amazon: 1, VIP: 2, US: 3, Ads: 4 },
    projects: [],
    projectLayouts: {},
    favoriteProjects: [],
    checkProxyBeforeOpen: false,
    defaultEngine: 'chromium',
    enginePaths: {},
    activeKernels: {},
    filters: [],
    apiEnabled: false,
    apiPort: 17890,
    theme: 'light',
    workspace: '本地工作区',
    closeBehavior: 'ask',
    shortcuts: {
      commandPalette: 'Ctrl+K',
      newProfile: 'Ctrl+N',
      toggleTheme: 'Ctrl+Shift+D',
      focusSearch: '/',
      arrangeGrid: 'Ctrl+Shift+G',
      shortcutsHelp: 'Shift+?',
    },
  },
  running: [],
  activities: [
    {
      id: 1,
      at: MOCK_NOW - 30,
      level: 'info',
      message: 'LumaBrowse v2.0.0 预览模式已就绪',
      detail: 'Mock Fallback Active',
    },
  ],
  unreadActivities: 1,
  controlApi: {
    enabled: false,
    running: false,
    port: 17890,
    endpoint: 'http://127.0.0.1:17890/api/v1',
    hasToken: false,
  },
  dpapi: {
    enabled: true,
    encryptedProxies: 1,
    encryptedAccounts: 1,
    encryptedApiToken: false,
  },
  recovery: null,
  fingerprintPresets: {},
};

async function mockInvoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  switch (cmd) {
    case 'get_bootstrap_state':
      return structuredClone(mockState) as T;
    case 'list_profiles':
      return structuredClone(mockState.profiles) as T;
    case 'generate_fingerprint':
      return defaultMockFingerprint((args?.os as FingerprintConfig['os']) || 'windows') as T;
    case 'preview_account_totp':
    case 'copy_account_totp':
      return { code: '482916', remaining: 24, period: 30 } as T;
    case 'batch_preview_totp': {
      const ids = Array.isArray(args?.ids) ? (args.ids as string[]) : [];
      const out: Record<string, TotpPreview> = {};
      for (const id of ids) {
        out[id] = { code: '482916', remaining: 24, period: 30 };
      }
      return out as T;
    }
    case 'list_profile_bookmarks':
      return [] as T;
    case 'deduplicate_routes':
      return { removed: 0, kept: mockState.routes.length, remappedProfiles: 0 } as T;
    case 'purge_trashed_profiles':
      return { purgedCount: 0, freedBytes: 0 } as T;
    case 'analyze_storage_usage':
      return {
        dataDir: mockState.dataDir,
        totalBytes: 245 * 1024 * 1024,
        databaseBytes: 180 * 1024,
        kernelsBytes: 189 * 1024 * 1024,
        extensionsBytes: 12 * 1024 * 1024,
        profilesStateBytes: 14 * 1024 * 1024,
        prunableCacheBytes: 30 * 1024 * 1024,
        runningCacheBytes: 0,
        profileCount: 2,
        topProfiles: [
          {
            profileId: 1,
            profileName: '日本旗舰店 · 01',
            running: false,
            trashed: false,
            totalBytes: 28 * 1024 * 1024,
            cacheBytes: 20 * 1024 * 1024,
            stateBytes: 8 * 1024 * 1024,
          },
          {
            profileId: 2,
            profileName: '美西投放 · 02',
            running: false,
            trashed: false,
            totalBytes: 16 * 1024 * 1024,
            cacheBytes: 10 * 1024 * 1024,
            stateBytes: 6 * 1024 * 1024,
          },
        ],
      } as T;
    case 'prune_profile_caches':
      return { cleanedProfiles: 2, skippedRunning: 0, freedBytes: 30 * 1024 * 1024 } as T;
    case 'window_is_maximized':
      return false as T;
    case 'fetch_kernel_catalog':
      return [
        {
          id: 'fp-chromium-148.0.7778.215',
          family: 'chromium',
          name: 'Fingerprint-Chromium (默认推荐 · C++ 稳定指纹内核)',
          version: '148.0.7778.215',
          url: 'https://github.com/adryfish/fingerprint-chromium/releases/download/148.0.7778.215/ungoogled-chromium_148.0.7778.215-1.1_windows_x64.zip',
          sha256: '9ef3f471b7a6641b4224532522b29141ce3746e27d55788d88e2fd951f362579',
          sizeHint: '181 MiB',
          notes: 'Windows x64 · Chromium 148 C++ 底层全量指纹核（Canvas/WebGL/Audio/Fonts/Rects 全稳零崩溃）',
          recommended: true,
          source: 'builtin-fallback',
        },
        {
          id: 'camoucat-159.0-beta.52',
          family: 'camoucat',
          name: 'Camoucat (高风控推荐 · Gecko C++ 底层指纹)',
          version: '159.0-beta.52',
          url: 'https://github.com/daijro/camoucat/releases/download/v159.0-beta.52/camoucat-159.0-beta.52-win.x86_64.zip',
          sha256: '',
          sizeHint: '1.67 GiB',
          notes: 'Windows x64 · Gecko C++ 底层防关联内核（原 Camoufox）',
          recommended: true,
          source: 'builtin-fallback',
        },
      ] as T;
    default:
      return undefined as T;
  }
}

export const api = {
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
    return tauriInvoke<BootstrapState>('get_bootstrap_state');
  },
  getPrefs: () => tauriInvoke<Preferences>('get_prefs'),
  savePrefs: (prefs: Preferences) => tauriInvoke<Preferences>('save_prefs', { prefs }),
  windowMinimize: () => tauriInvoke<void>('window_minimize'),
  windowToggleMaximize: () => tauriInvoke<boolean>('window_toggle_maximize'),
  windowClose: () => tauriInvoke<void>('window_close'),
  windowHideToTray: () => tauriInvoke<boolean>('window_hide_to_tray'),
  windowStartDragging: () => tauriInvoke<void>('window_start_dragging'),
  windowIsMaximized: () => tauriInvoke<boolean>('window_is_maximized'),
  windowSetTheme: (theme: ThemeMode) => tauriInvoke<void>('window_set_theme', { theme }),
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
  openProfile: (id: number) => tauriInvoke<void>('open_profile', { id }),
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
    syncGeo: boolean
  ) =>
    tauriInvoke<number>('assign_proxies_to_profiles', {
      profileIds,
      routeIds,
      distinct,
      syncGeo,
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

  // Local Control API & MCP
  getControlApiStatus: () => tauriInvoke<ControlApiStatus>('get_control_api_status'),
  setControlApiEnabled: (enabled: boolean, port?: number) =>
    tauriInvoke<ControlApiStatus>('set_control_api_enabled', { enabled, port: port ?? null }),
  rotateControlApiToken: () => tauriInvoke<ControlApiStatus>('rotate_control_api_token'),
  copyControlApiToken: () => tauriInvoke<void>('copy_control_api_token'),
  getMcpConfigSnippet: () => tauriInvoke<string>('get_mcp_config_snippet'),

  // Events
  onStateChanged: (cb: (payload: { reason: string }) => void) =>
    tauriListen<{ reason: string }>('state-changed', cb),
  onProfileStatusChanged: (cb: (payload: ProfileStatusEvent) => void) =>
    tauriListen<ProfileStatusEvent>('profile-status-changed', cb),
  onProxyTraffic: (cb: (payload: ProxyTrafficEvent) => void) =>
    tauriListen<ProxyTrafficEvent>('proxy-traffic', cb),
  onProfileTabsUpdated: (cb: (payload: ProfileTabsEvent) => void) =>
    tauriListen<ProfileTabsEvent>('profile-tabs-updated', cb),
  onProxyProbeProgress: (cb: (payload: ProxyProbeProgressEvent) => void) =>
    tauriListen<ProxyProbeProgressEvent>('proxy-probe-progress', cb),
  onKernelDownloadProgress: (cb: (payload: KernelDownloadProgressEvent) => void) =>
    tauriListen<KernelDownloadProgressEvent>('kernel-download-progress', cb),
  onActivityLogged: (cb: (payload: ActivityEntry) => void) =>
    tauriListen<ActivityEntry>('activity-logged', cb),
  onWindowMaximizedChanged: (cb: (payload: { maximized: boolean }) => void) =>
    tauriListen<{ maximized: boolean }>('window-maximized-changed', cb),
  onCloseRequestedGuard: (cb: (payload: { runningCount: number }) => void) =>
    tauriListen<{ runningCount: number }>('close-requested-guard', cb),
};
