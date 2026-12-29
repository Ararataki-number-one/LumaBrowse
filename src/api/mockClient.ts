import type { AiProfileSummary, BootstrapState, FingerprintConfig, ProfileConfig, TotpPreview } from './types';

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
    deviceMemory: 8,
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
    fonts: os === 'macos' ? ['Arial', 'Menlo', 'SF Pro Text'] : ['Arial', 'Segoe UI', 'Microsoft YaHei', 'Verdana'],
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
  version: '5.2.0',
  dataDir: 'D:\\Apps\\LumaBrowse-v2',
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
      syncUuid: '550e8400-e29b-41d4-a716-446655440001',
      syncToPhone: true,
      syncRevision: 3,
      lastSyncedFromPhoneAt: null,
      phoneHandoffPending: false,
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
      syncUuid: '550e8400-e29b-41d4-a716-446655440002',
      syncToPhone: false,
      syncRevision: 1,
      lastSyncedFromPhoneAt: null,
      phoneHandoffPending: false,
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
      recentLatencies: [54, 49, 46, 51, 44, 42],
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
      path: 'D:\\Apps\\LumaBrowse-v2\\engines\\fp-chromium-148.0.7778.215\\chrome.exe',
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
    {
      family: 'servo',
      name: 'Servo (Rust 并行渲染 + 46 项指纹)',
      available: false,
      version: '',
      path: '',
      customPath: '',
      detectedName: '',
      isFingerprintPatched: false,
      capabilities: ['Rust 并行排版 / WebRender GPU', '46 项指纹注入 (--userscripts)', '原生 prefs.json 区域/地理/WebRTC', '本地代理桥热切', '轻量无头模式', '定时拉取更新与自检维修'],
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
    reduceTransparency: false,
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
    autoCheckUpdates: true,
    skippedUpdateVersion: '',
    lastUpdateCheckAt: 0,
    kernelAutoCheckUpdates: true,
    kernelUpdateIntervalHours: 24,
    kernelAutoPullServo: false,
    lastKernelCheckAt: 0,
    autoFreezeIdleTabs: false,
    autoFreezeIdleMins: 10,
  },
  running: [],
  activities: [
    {
      id: 1,
      at: MOCK_NOW - 30,
      level: 'info',
      message: 'lulu浏览器 v5.2.0 预览模式已就绪',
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
  workbenchPlugins: [
    {
      id: 'builtin.media-downloader',
      name: '视频下载',
      version: '1.0.0',
      description: '万能链接解析 · yt-dlp / ffmpeg · 复用隔离环境 Cookie 与代理',
      category: 'media',
      kind: 'builtin',
      icon: 'video',
      author: 'lulu浏览器 官方内置',
      permissions: ['隔离 Cookie', '独立代理', 'yt-dlp / FFmpeg'],
      entryUrl: '',
      defaultProfileId: 0,
      manifestDir: '',
      installedAt: 0,
      enabled: true,
      pinned: true,
      builtin: true,
    },
    {
      id: 'builtin.cloud-drive-hub',
      name: '网盘下载',
      version: '1.0.0',
      description: '17 家主流网盘解析 · 原生直链下载 · 环境账号隔离',
      category: 'cloud',
      kind: 'builtin',
      icon: 'cloud',
      author: 'lulu浏览器 官方内置',
      permissions: ['17 家网盘识别', '原生直链下载', '环境账号隔离'],
      entryUrl: '',
      defaultProfileId: 0,
      manifestDir: '',
      installedAt: 0,
      enabled: true,
      pinned: true,
      builtin: true,
    },
  ],
};

const previewLocks = new Map<number, number>();
function previewActivity(profileId: number): AiProfileSummary {
  const seconds = Math.max(0, (previewLocks.get(profileId) ?? 0) - Math.floor(Date.now() / 1000));
  return {
    profileId,
    status: seconds ? 'human_takeover' : 'idle',
    humanTakeover: seconds > 0,
    takeoverUntil: seconds ? previewLocks.get(profileId) ?? null : null,
    takeoverRemainingSecs: seconds,
    takeoverReason: null,
    alertReason: null,
    lastAction: null,
    lastActionAt: null,
    recentEvents: [],
  };
}

export async function mockInvoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  switch (cmd) {
    case 'get_bootstrap_state':
      return structuredClone(mockState) as T;
    case 'save_prefs':
      Object.assign(mockState.prefs, structuredClone(args?.prefs));
      return structuredClone(mockState.prefs) as T;
    case 'get_prefs':
      return structuredClone(mockState.prefs) as T;
    case 'list_profiles':
      return structuredClone(mockState.profiles) as T;
    case 'generate_fingerprint':
      if (args?.scope === 'coherence') return structuredClone(args.current) as T;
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
    case 'list_all_running_tabs':
      return [] as T;
    case 'get_ai_activity_overview':
      return mockState.running.map((s) => previewActivity(s.profileId)) as T;
    case 'get_profile_ai_timeline':
      return previewActivity(Number(args?.profileId)) as T;
    case 'set_profile_human_takeover': {
      const id = Number(args?.profileId);
      if (args?.active) previewLocks.set(id, Math.floor(Date.now() / 1000) + Number(args.durationSecs));
      else previewLocks.delete(id);
      return previewActivity(id) as T;
    }
    case 'scan_browser_caches':
      return { totalReclaimableBytes: 0, totalFiles: 0, runningSkipped: 0, profiles: [] } as T;
    case 'clean_browser_caches':
      return { profilesScanned: 0, profilesCleaned: 0, runningSkipped: 0, filesRemoved: 0, reclaimedBytes: 0 } as T;
    case 'freeze_profile_background_tabs':
      return { profileId: args?.profileId, totalTabs: 0, keptTargetId: null, frozenCount: 0, skippedCount: 0 } as T;
    case 'get_memory_telemetry':
      return {
        sampledAt: Math.floor(Date.now() / 1000),
        systemTotalBytes: 16 * 1024 * 1024 * 1024,
        systemAvailBytes: 8 * 1024 * 1024 * 1024,
        systemUsedPercent: 50,
        managerPrivateBytes: 96 * 1024 * 1024,
        managerWorkingSetBytes: 128 * 1024 * 1024,
        managerProcessCount: 5,
        totalBrowsersPrivateBytes: 0,
        totalBrowsersWorkingSetBytes: 0,
        totalBrowserProcesses: 0,
        profiles: [],
      } as T;
    case 'stop_profile_screencast':
      return true as T;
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
    case 'run_integrity_health_check':
      return {
        checkedAt: MOCK_NOW,
        healthy: true,
        redbOk: true,
        profilesCount: mockState.profiles.length,
        routesCount: mockState.routes.length,
        accountsCount: mockState.accounts.length,
        extensionsCount: mockState.extensions.length,
        dpapiChecked: 2,
        dpapiHealthy: 2,
        dpapiCorrupted: 0,
        missingExtensionsCount: 0,
        danglingRefsCount: 0,
        orphanSessionDirsCount: 0,
        orphanSessionBytes: 0,
        issues: [],
      } as T;
    case 'repair_integrity_issues':
      return {
        removedMissingExtensions: 0,
        cleanedDanglingRefs: 0,
        removedOrphanDirs: 0,
        freedBytes: 0,
        reportAfter: {
          checkedAt: MOCK_NOW,
          healthy: true,
          redbOk: true,
          profilesCount: mockState.profiles.length,
          routesCount: mockState.routes.length,
          accountsCount: mockState.accounts.length,
          extensionsCount: mockState.extensions.length,
          dpapiChecked: 2,
          dpapiHealthy: 2,
          dpapiCorrupted: 0,
          missingExtensionsCount: 0,
          danglingRefsCount: 0,
          orphanSessionDirsCount: 0,
          orphanSessionBytes: 0,
          issues: [],
        },
      } as T;
    case 'compact_database':
      return {
        beforeBytes: 2_621_440,
        afterBytes: 1_048_576,
        freedBytes: 1_572_864,
        compacted: true,
        redbOk: true,
        dpapiChecked: 5,
        dpapiHealthy: 5,
        dpapiCorrupted: 0,
      } as T;
    case 'copy_cookies_between_profiles':
      return {
        sourceId: Number(args?.sourceId || 1),
        sourceLive: true,
        totalSourceCookies: 4,
        matchedCount: 2,
        liveSyncedTargets: 1,
        queuedOfflineTargets: 0,
        targetIds: Array.isArray(args?.targetIds) ? args.targetIds : [2],
        domainFilters: args?.domainFilter ? [String(args.domainFilter)] : [],
      } as T;
    case 'export_activity_logs':
      return JSON.stringify(
        {
          format: 'LumaBrowse/activity-log-v1',
          sanitized: true,
          exportedAt: MOCK_NOW,
          count: mockState.activities.length,
          entries: mockState.activities,
        },
        null,
        2
      ) as T;
    case 'window_is_maximized':
      return false as T;
    case 'window_set_theme':
      if (args?.theme) mockState.prefs.theme = args.theme as BootstrapState['prefs']['theme'];
      return undefined as T;
    case 'set_window_appearance':
      if (args?.theme) mockState.prefs.theme = args.theme as BootstrapState['prefs']['theme'];
      if (typeof args?.reduceTransparency === 'boolean') {
        mockState.prefs.reduceTransparency = args.reduceTransparency;
      }
      return undefined as T;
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
        {
          id: 'servo-0.9.0',
          family: 'servo',
          name: 'Servo (Rust 原生并行渲染 + 46 项指纹内核)',
          version: '0.9.0',
          url: 'https://github.com/servo/servo/releases/download/v0.9.0/servo-x86_64-windows-msvc.zip',
          sha256: '138a9150ede0c7a0fd14c0fb2ba51742c02939d1a14600763a4fe58046722c57',
          sizeHint: '99 MiB',
          notes: 'Windows x64 · Linux Foundation 100% Rust 并行排版与 WebRender GPU 内核（已打通 46 项指纹 --userscripts 注入、原生 prefs.json 区域/地理/WebRTC/代理桥、无头模式、定时更新与受损自检维修）',
          recommended: false,
          source: 'builtin-fallback',
        },
      ] as T;
    case 'inspect_kernels_health':
    case 'check_kernel_updates_now':
      return {
        checkedAt: MOCK_NOW,
        totalInstalled: 0,
        healthyCount: 0,
        brokenCount: 0,
        updatesAvailable: 0,
        orphanTempCount: 0,
        orphanTempBytes: 0,
        brokenActiveFamilies: [],
        items: [],
      } as T;
    case 'repair_kernel_storage':
      return {
        removedOrphanEntries: 0,
        reclaimedBytes: 0,
        prunedManifestEntries: 0,
        clearedActiveFamilies: [],
        remainingInstalled: 0,
      } as T;
    case 'audit_profile_environment':
    case 'fix_profile_environment':
      return {
        auditedAt: MOCK_NOW,
        score: 96,
        grade: 'A+',
        summary: '综合评分 96/100 (A+)：防关联配置高度一致',
        liveVerified: false,
        fixableCount: 0,
        checks: [],
      } as T;
    case 'update_profile_network_rules':
      return (args?.rules ?? {}) as T;
    case 'get_profile_network_logs':
      return [] as T;
    case 'clear_profile_network_logs':
      return true as T;
    case 'get_workbench_state':
      return {
        plugins: structuredClone(mockState.workbenchPlugins),
        downloadDir: 'Downloads\\LumaBrowse',
        cloudWorkspaces: [
          {
            providerId: 'baidu',
            name: '百度网盘',
            homeUrl: 'https://pan.baidu.com/',
            accent: '#2563EB',
            desc: '支持分享链接与提取码识别',
          },
          {
            providerId: 'quark',
            name: '夸克网盘',
            homeUrl: 'https://pan.quark.cn/',
            accent: '#4F46E5',
            desc: '支持隔离窗持久登录',
          },
        ],
        cloudBookmarks: [],
        cloudDriveProfiles: {},
        transfers: [],
        mediaEngine: {
          installed: false,
          path: '',
          version: '',
          managed: false,
          downloadDir: 'Downloads\\LumaBrowse',
          installing: false,
          ytDlp: { installed: false, path: '', version: '', managed: false },
          ffmpeg: { installed: false, path: '', version: '', managed: false },
          node: { installed: true, path: 'node.exe', version: 'v22.0.0', managed: false },
        },
      } as T;
    case 'list_transfers':
    case 'parse_cloud_links':
      return [] as T;
    case 'ai_quota_command':
      if ((args?.input as { action?: string })?.action === 'self_test') {
        return {
          ok: false, gatewayRunning: false, gatewayPort: 17892, strategy: 'priority',
          readyCount: 0, cooldownCount: 0, errorCount: 0, exhaustedCount: 0,
          selected: { openai: null, anthropic: null }, accounts: [],
        } as T;
      }
      return {accounts:[],strategy:'priority',gatewayRunning:false,gatewayPort:17892,activeAccountId:'',recentSwitches:[]} as T;
    case 'sync_get_companion_status':
      return { apollo:{ installed:false, running:false, serviceName:'Apollo', hostAddresses:[], httpsPort:47984 }, scrcpy:{installed:false,adbInstalled:false},recentRemoteControls:[] } as T;
    case 'cloud_sync_get_config':
      return {enabled:false,provider:'webdav',endpoint:'',prefix:'/lumapocket-sync/',region:'auto',bucket:'',pathStyle:true,username:'',accessKeyId:'',bearer:false,lastSyncAtMs:0,lastSnapshotSha256:''} as T;
    case 'sync_install_scrcpy':
    case 'sync_open_external_url':
    case 'cloud_sync_save_config':
      throw new Error('请在桌面客户端中操作');
    case 'sync_get_status':
      return {
        running: true,
        starting: false,
        nodeId: 'mocknode1234567890abcdef1234567890abcdef1234567890abcdef12345678',
        deviceName: 'lulu浏览器 · DemoPC',
        relayUrl: 'https://relay.iroh.network/',
        directAddrs: ['192.168.1.88:54210'],
        trustedPeers: [],
        activePairing: null,
        pendingPairRequests: [],
        syncedProfilesCount: mockState.profiles.filter((p) => p.syncToPhone).length,
        handoffPendingProfileIds: mockState.profiles
          .filter((p) => p.phoneHandoffPending)
          .map((p) => p.id),
        lastError: null,
      } as T;
    case 'sync_set_profile_enabled': {
      const pid = Number(args?.profileId || 0);
      const p = mockState.profiles.find((x) => x.id === pid);
      if (p) {
        p.syncToPhone = Boolean(args?.enabled);
        p.syncRevision += 1;
      }
      return structuredClone(p) as T;
    }
    case 'sync_list_inbox':
    case 'sync_fetch_remote_tabs':
      return [] as T;
    case 'sync_dismiss_inbox_item':
      return true as T;
    case 'sync_workbench_with_peer':
      return {
        serverNowMs: Date.now(),
        memos: [],
        cloudBookmarks: [],
        webTools: [],
        stats: { memosMerged: 0, bookmarksMerged: 0, toolsMerged: 0 },
      } as T;
    case 'sync_send_file_to_peer':
      return {
        ok: true,
        accepted: true,
        autoPullStarted: true,
        savedName: 'sample.bin',
        ticketId: 'mock-ticket-1',
        fileName: 'sample.bin',
        sizeBytes: 1024,
        sha256: '0'.repeat(64),
        mime: 'application/octet-stream',
        targetScope: String(args?.targetScope || 'workbench'),
      } as T;
    case 'sync_send_inbox_to_peer':
      return {
        id: 'mock-inbox-1',
        delivered: true,
        scope: String(args?.scope || 'clipboard'),
      } as T;
    case 'updater_get_status':
    case 'updater_check_now':
      return {
        currentVersion: '5.2.0',
        lastCheckedAt: MOCK_NOW,
        autoCheckUpdates: mockState.prefs.autoCheckUpdates ?? true,
        skippedVersion: mockState.prefs.skippedUpdateVersion ?? '',
        availableUpdate: null,
        updateAvailable: false,
        hasUnskippedUpdate: false,
        downloadState: 'idle',
        progress: null,
        stagedPath: null,
        stagedVersion: null,
        installDirWritable: true,
        justUpdatedFrom: null,
        runningProfilesCount: 0,
        lastError: null,
      } as T;
    default:
      return undefined as T;
  }
}
