export type ThemeMode = 'light' | 'dark' | 'warm' | 'system';
export type ResolvedTheme = 'light' | 'dark' | 'warm';
export type EngineFamily = 'chromium' | 'camoucat' | 'servo';
export type LaunchMode = 'visible' | 'headless' | 'stealth';
export type LayoutMode = 'grid' | 'cascade' | 'split' | 'free';
export type TagPatchMode = 'append' | 'remove' | 'replace';
export type CloseBehavior = 'ask' | 'tray' | 'exit';

export interface FingerprintConfig {
  enabled: boolean;
  seed: number;
  os: 'windows' | 'macos' | 'linux' | 'android' | 'ios';
  osVersion: string;
  browserVersion: string;
  userAgentMode: 'auto' | 'custom';
  userAgent: string;
  platform: string;
  languageMode: 'ip' | 'custom' | 'system';
  languages: string[];
  timezoneMode: 'ip' | 'custom' | 'system';
  timezone: string;
  geolocationMode: 'ip' | 'custom' | 'block' | 'prompt';
  geoLatitude: number;
  geoLongitude: number;
  geoAccuracy: number;
  webrtc: 'disabled' | 'replace' | 'proxy_only' | 'real';
  webrtcPublicIp: string;
  webrtcLocalIp: string;
  screenMode: 'custom' | 'real';
  screenWidth: number;
  screenHeight: number;
  colorDepth: number;
  devicePixelRatio: number;
  cpuCores: number;
  deviceMemory: number;
  canvas: 'noise' | 'real' | 'block';
  webglImage: 'noise' | 'real';
  webglMetadata: 'custom' | 'real';
  webglVendor: string;
  webglRenderer: string;
  audio: 'noise' | 'real';
  clientRects: 'noise' | 'real';
  fontsMode: 'custom' | 'real';
  fonts: string[];
  mediaDevices: 'noise' | 'real' | 'block';
  mediaMicrophones: number;
  mediaCameras: number;
  mediaSpeakers: number;
  speechVoices: 'noise' | 'real';
  doNotTrack: 'default' | 'on' | 'off';
  portScanProtection: boolean;
  portScanAllowlist: number[];
  hardwareAcceleration: boolean;
  deviceName: string;
  macAddress: string;
}

export interface HostMappingRule {
  host: string;
  target: string;
  enabled: boolean;
}

export interface MockRule {
  urlPattern: string;
  status: number;
  contentType: string;
  body: string;
  enabled: boolean;
}

export interface NetworkRulesConfig {
  enabled: boolean;
  blockTrackers: boolean;
  blockDomains: string[];
  hosts: HostMappingRule[];
  mocks: MockRule[];
  captureRequests: boolean;
}

export interface NetworkLogEntry {
  id: number;
  at: number;
  method: string;
  host: string;
  port: number;
  path: string;
  action: 'allow' | 'blocked' | 'mocked' | 'host_mapped' | string;
  detail: string;
}

export interface EnvironmentAuditItem {
  id: string;
  category: string;
  title: string;
  status: 'pass' | 'warn' | 'fail';
  score: number;
  maxScore: number;
  detail: string;
  fixHint: string;
  autoFixable: boolean;
}

export interface EnvironmentAuditReport {
  auditedAt: number;
  score: number;
  grade: string;
  summary: string;
  liveVerified: boolean;
  fixableCount: number;
  checks: EnvironmentAuditItem[];
}

export interface ProfileConfig {
  fingerprint: FingerprintConfig;
  runtime: EngineFamily;
  runtimeVersion: string;
  extensionIds: string[];
  extensions: string[];
  bridgeAlways: boolean;
  name: string;
  group: string;
  note: string;
  tags: string[];
  home: string;
  pages: string[];
  proxy: string;
  engine: 'bing' | 'baidu' | 'duckduckgo' | 'google' | 'yahoo' | 'yandex';
  restore: boolean;
  mute: boolean;
  restricted: boolean;
  blockImages: boolean;
  blockMedia: boolean;
  zoom: number;
  width: number;
  height: number;
  theme: ThemeMode;
  placement: 'default' | 'center' | 'maximized' | 'left' | 'right';
  networkRules?: NetworkRulesConfig;
}

export interface ProfileView {
  id: number;
  config: ProfileConfig;
  proxyDisplay: string;
  hasProxyAuth: boolean;
  archived: boolean;
  pinned: boolean;
  favorite: boolean;
  color: number;
  lastUsed: number;
  created: number;
  modified: number;
  trashed: number;
  bookmarksCount: number;
  syncUuid: string;
  syncToPhone: boolean;
  syncRevision: number;
  lastSyncedFromPhoneAt?: number | null;
  phoneHandoffPending: boolean;
}

export interface RouteView {
  id: string;
  name: string;
  addressDisplay: string;
  scheme: 'http' | 'socks5';
  hostPort: string;
  hasAuth: boolean;
  note: string;
  group: string;
  country: string;
  countryCode: string;
  city: string;
  timezone: string;
  asn: string;
  isp: string;
  lastIp: string;
  lastLatencyMs: number | null;
  recentLatencies?: number[];
  lastError: string;
  lastCheckedAt: number;
  created: number;
}

export interface RouteInput {
  id?: string;
  name: string;
  address: string;
  note?: string;
  group?: string;
}

export interface ParsedProxyPreview {
  raw: string;
  valid: boolean;
  name: string;
  normalized: string;
  display: string;
  scheme: string;
  hasAuth: boolean;
  error?: string;
}

export interface ProbeResult {
  addressKey: string;
  ok: boolean;
  ip: string;
  country: string;
  countryCode: string;
  region?: string;
  city: string;
  postal?: string;
  timezone: string;
  isp: string;
  org?: string;
  asn: string;
  latitude: number | null;
  longitude: number | null;
  languages: string[];
  isDatacenter?: boolean;
  riskScore?: number;
  ipTypeLabel?: string;
  source?: string;
  ms: number;
  at: number;
  error: string;
}

export interface PlatformAccountView {
  id: string;
  profileId: number;
  platform: string;
  url: string;
  username: string;
  hasPassword: boolean;
  hasTotp: boolean;
  note: string;
  updated: number;
}

export interface PlatformAccountInput {
  id?: string;
  profileId: number;
  platform: string;
  url: string;
  username: string;
  password?: string;
  totpSecret?: string;
  keepPassword?: boolean;
  keepTotp?: boolean;
  note: string;
}

export interface TotpPreview {
  code: string;
  remaining: number;
  period: number;
}

export interface ExtensionEntry {
  id: string;
  name: string;
  version: string;
  description: string;
  path: string;
  group: string;
  source: 'folder' | 'crx' | string;
  added: number;
}

export interface InstalledKernel {
  id: string;
  family: EngineFamily;
  name: string;
  version: string;
  executable: string;
  sha256: string;
  isFingerprintPatched: boolean;
  installedAt: number;
  diskSizeBytes?: number;
}

export interface CatalogKernel {
  id: string;
  family: EngineFamily;
  name: string;
  version: string;
  url: string;
  sha256: string;
  sizeHint: string;
  notes: string;
  recommended: boolean;
  source: 'github-live' | 'builtin-fallback';
}

export interface KernelHealthItem {
  id: string;
  family: EngineFamily;
  name: string;
  version: string;
  executable: string;
  diskSizeBytes: number;
  active: boolean;
  healthy: boolean;
  issues: string[];
  repairable: boolean;
  updateAvailable: boolean;
  latestVersion?: string | null;
  latestCatalogId?: string | null;
}

export interface KernelMaintenanceReport {
  checkedAt: number;
  totalInstalled: number;
  healthyCount: number;
  brokenCount: number;
  updatesAvailable: number;
  orphanTempCount: number;
  orphanTempBytes: number;
  brokenActiveFamilies: string[];
  items: KernelHealthItem[];
}

export interface KernelStorageRepairReport {
  removedOrphanEntries: number;
  reclaimedBytes: number;
  prunedManifestEntries: number;
  clearedActiveFamilies: string[];
  remainingInstalled: number;
}

export interface DetectedEngine {
  family: EngineFamily;
  name: string;
  available: boolean;
  version: string;
  path: string;
  customPath: string;
  detectedName: string;
  isFingerprintPatched: boolean;
  capabilities: string[];
  activeKernelId?: string;
  systemPath?: string;
  systemName?: string;
  systemVersion?: string;
  fallbackNotice?: string;
}

export interface WindowRectView {
  profileId: number;
  pid: number;
  hwnd: number;
  left: number;
  top: number;
  right: number;
  bottom: number;
  width: number;
  height: number;
}

export interface BridgeSnapshot {
  port: number;
  mode: 'direct' | 'http' | 'socks5';
  target: string;
  connections: number;
  active: number;
  bytesUp: number;
  bytesDown: number;
  blockedCount?: number;
  mockedCount?: number;
  hostMappedCount?: number;
  lastError: string;
}

export interface CdpTarget {
  id: string;
  title: string;
  url: string;
  wsUrl: string;
}

export interface RunningSessionView {
  profileId: number;
  engineFamily: EngineFamily;
  engineLabel: string;
  pid: number;
  cdpPort: number | null;
  webdriverPort?: number | null;
  bridgePort: number | null;
  bridge: BridgeSnapshot | null;
  tabsCount: number;
  startedAt: number;
  launchMs?: number | null;
  launchMode?: LaunchMode;
}

export interface ProfileMemoryStats {
  profileId: number;
  rootPid: number;
  privateBytes: number;
  workingSetBytes: number;
  privateWorkingSetBytes?: number;
  processCount: number;
}

export interface FreezeTabsReport {
  profileId: number;
  totalTabs: number;
  keptTargetId: string | null;
  frozenCount: number;
  skippedCount: number;
}

export interface ProfileCacheSummary {
  profileId: number;
  profileName: string;
  running: boolean;
  reclaimableBytes: number;
  fileCount: number;
}

export interface CacheScanReport {
  totalReclaimableBytes: number;
  totalFiles: number;
  runningSkipped: number;
  profiles: ProfileCacheSummary[];
}

export interface CacheCleanReport {
  profilesScanned: number;
  profilesCleaned: number;
  runningSkipped: number;
  filesRemoved: number;
  reclaimedBytes: number;
}

export interface MemoryTelemetrySnapshot {
  sampledAt: number;
  systemTotalBytes: number;
  systemAvailBytes: number;
  systemUsedPercent: number;
  managerPrivateBytes: number;
  managerWorkingSetBytes: number;
  managerPrivateWorkingSetBytes?: number;
  managerProcessCount: number;
  totalBrowsersPrivateBytes: number;
  totalBrowsersWorkingSetBytes: number;
  totalBrowsersPrivateWorkingSetBytes?: number;
  totalBrowserProcesses: number;
  profiles: ProfileMemoryStats[];
}

export interface PageScreenshot {
  profileId: number;
  targetId: string;
  url: string;
  title: string;
  format: string;
  dataBase64: string;
}

export interface AiActivityEvent {
  id: number;
  timestamp: number;
  kind: 'mcp' | 'navigation' | 'alert' | 'takeover' | 'recovery' | 'system';
  summary: string;
  detail: string | null;
  url: string | null;
  durationMs: number | null;
  ok: boolean;
  severity: 'info' | 'warn' | 'error';
}

export interface AiProfileSummary {
  profileId: number;
  status: 'idle' | 'ai_working' | 'needs_human' | 'human_takeover';
  lastAction: string | null;
  lastActionAt: number | null;
  alertReason: string | null;
  humanTakeover: boolean;
  takeoverUntil: number | null;
  takeoverRemainingSecs: number;
  takeoverReason: string | null;
  recentEvents: AiActivityEvent[];
}

export interface SnapshotArgs {
  selector?: string;
  maxElements?: number;
  maxChars?: number;
  targetId?: string;
}
export interface WaitIdleArgs {
  quietMs?: number;
  timeoutMs?: number;
  targetId?: string;
}
export interface PageSnapshot {
  url: string;
  title: string;
  readyState: string;
  scrollY: number;
  scrollHeight: number;
  viewport: { width: number; height: number };
  compactTree: string;
  excerpt: string;
  elements: Array<{
    ref: string;
    tag: string;
    role: string;
    type: string;
    text: string;
    value: string;
    href: string;
    disabled: boolean;
    checked: boolean;
  }>;
}
export interface PageIdle {
  idle: boolean;
  timedOut?: boolean;
  elapsedMs: number;
  url: string | null;
  title: string | null;
  readyState: string | null;
}
export interface PageDiagnostics {
  responsive: boolean;
  healthy: boolean;
  readyState: string | null;
  url: string | null;
  title: string | null;
  interactiveCount: number;
  attentionCue: string | null;
  needsHuman: boolean;
  activity: AiProfileSummary;
}
export interface PageRecovery {
  recovered: boolean;
  action: 'navigate' | 'reload' | 'newTab';
  targetId: string;
  url: string;
}
type ElementAddress = { selector: string } | { ref: string } | { refId: string };
export type ClickArgs = { targetId?: string } & (ElementAddress | { text: string } | { x: number; y: number });
export type TypeArgs = ElementAddress & { text: string; clear?: boolean; pressEnter?: boolean; targetId?: string };

export interface ScreencastSessionInfo {
  profileId: number;
  targetId: string;
  url: string;
  title: string;
  format?: string;
  initialFrame?: string | null;
}

export interface ScreencastFrameEvent {
  profileId: number;
  targetId: string;
  format?: string;
  dataBase64: string;
  deviceWidth: number;
  deviceHeight: number;
  timestamp: number;
  url: string;
  title: string;
}

export type ScreencastInput =
  | {
      type: 'mouse';
      eventType: 'mousePressed' | 'mouseReleased' | 'mouseMoved' | 'mouseWheel';
      x: number;
      y: number;
      button?: 'none' | 'left' | 'middle' | 'right';
      clickCount?: number;
      deltaX?: number;
      deltaY?: number;
      modifiers?: number;
    }
  | {
      type: 'key';
      eventType: 'keyDown' | 'keyUp' | 'rawKeyDown' | 'char';
      key: string;
      code?: string;
      text?: string;
      modifiers?: number;
    }
  | { type: 'insertText'; text: string }
  | { type: 'navigate'; url: string }
  | { type: 'reload' }
  | { type: 'history'; delta: number }
  | { type: 'stop' };

export interface RunningTabItem {
  profileId: number;
  profileName: string;
  serial: string;
  targetId: string;
  title: string;
  url: string;
}

export interface SavedFilter {
  name: string;
  fields: Record<string, string>;
}

export interface Preferences {
  compact: boolean;
  hideNotes: boolean;
  hiddenColumns: string[];
  columnWidths: Record<string, number>;
  perPage: number;
  quick: ProfileConfig;
  tags: Record<string, number>;
  projects: string[];
  projectLayouts: Record<string, LayoutMode>;
  favoriteProjects: string[];
  checkProxyBeforeOpen: boolean;
  defaultEngine: EngineFamily;
  enginePaths: Record<string, string>;
  activeKernels: Record<string, string>;
  filters: SavedFilter[];
  apiEnabled: boolean;
  apiPort: number;
  theme: ThemeMode;
  reduceTransparency?: boolean;
  workspace: string;
  closeBehavior: CloseBehavior;
  shortcuts: Record<string, string>;
  autoCheckUpdates?: boolean;
  skippedUpdateVersion?: string;
  lastUpdateCheckAt?: number;
  showStartupDashboard?: boolean;
  kernelAutoCheckUpdates?: boolean;
  kernelUpdateIntervalHours?: number;
  kernelAutoPullServo?: boolean;
  lastKernelCheckAt?: number;
  autoHibernateEnabled?: boolean;
  autoHibernateRamPercent?: number;
  autoHibernateIdleMins?: number;
  autoFreezeIdleTabs?: boolean;
  autoFreezeIdleMins?: number;
  browserPerformanceMode?: 'balanced' | 'eco' | 'ultra';
}

export interface ProjectSummary {
  name: string;
  label: string;
  count: number;
  running: number;
  favorite: boolean;
  layout: LayoutMode;
}

export interface ActivityEntry {
  id: number;
  at: number;
  level: 'info' | 'success' | 'warn' | 'error';
  message: string;
  detail: string;
}

export interface CookieSummaryItem {
  name: string;
  maskedValue: string;
  domain: string;
  path: string;
  expires: number | null;
  httpOnly: boolean;
  secure: boolean;
  sameSite: string;
}

export interface ProfileCookiesView {
  profileId: number;
  live: boolean;
  count: number;
  domains: Array<[string, number]>;
  items: CookieSummaryItem[];
}

export interface CookieParsePreview {
  format: 'json' | 'netscape' | 'header' | string;
  count: number;
  domains: Array<[string, number]>;
  sampleNames: string[];
}

export interface CookieTransferReport {
  sourceId: number;
  sourceLive: boolean;
  totalSourceCookies: number;
  matchedCount: number;
  liveSyncedTargets: number;
  queuedOfflineTargets: number;
  targetIds: number[];
  domainFilters: string[];
}

export interface CompactDatabaseReport {
  beforeBytes: number;
  afterBytes: number;
  freedBytes: number;
  compacted: boolean;
  redbOk: boolean;
  dpapiChecked: number;
  dpapiHealthy: number;
  dpapiCorrupted: number;
}

export interface BackupDiffItem {
  field: string;
  label: string;
  before: string;
  after: string;
}

export interface BackupPreview {
  encrypted: boolean;
  exportedAt: number;
  profileName: string;
  changes: BackupDiffItem[];
}

export interface ControlApiStatus {
  enabled: boolean;
  running: boolean;
  port: number;
  endpoint: string;
  hasToken: boolean;
}

export interface DpapiStatus {
  enabled: boolean;
  encryptedProxies: number;
  encryptedAccounts: number;
  encryptedApiToken: boolean;
}

export interface LiveRecoveryWindow {
  id: number;
  name: string;
  tabs: string[];
  active: number;
}

export interface LiveRecoverySession {
  at: number;
  windows: LiveRecoveryWindow[];
}

export interface MigrationReport {
  sourcePath: string;
  importedProfiles: number;
  importedRoutes: number;
  importedAccounts: number;
  importedExtensions: number;
  importedProjects: number;
  migratedWebview2Count: number;
}

export interface BootstrapState {
  version: string;
  dataDir: string;
  backgroundTestMode: boolean;
  profiles: ProfileView[];
  projects: ProjectSummary[];
  routes: RouteView[];
  accounts: PlatformAccountView[];
  extensions: ExtensionEntry[];
  templates: ProfileConfig[];
  installedKernels: InstalledKernel[];
  detectedEngines: DetectedEngine[];
  prefs: Preferences;
  running: RunningSessionView[];
  activities: ActivityEntry[];
  unreadActivities: number;
  controlApi: ControlApiStatus;
  dpapi: DpapiStatus;
  recovery: LiveRecoverySession | null;
  fingerprintPresets: Record<string, unknown>;
  workbenchPlugins: WorkbenchPluginView[];
}

// ============================================================================
// v3.1.0 Personal Workbench Plugin Center, Video Downloader & Cloud Drive Hub
// ============================================================================

export type WorkbenchPluginCategory = 'media' | 'cloud' | 'tool';
export type WorkbenchPluginKind = 'builtin' | 'web_tool' | 'local_manifest';
export type TransferSource = 'video' | 'cloud';
export type TransferStatus = 'queued' | 'running' | 'completed' | 'failed' | 'cancelled';

export interface WorkbenchPlugin {
  id: string;
  name: string;
  version: string;
  description: string;
  category: WorkbenchPluginCategory | string;
  kind: WorkbenchPluginKind | string;
  icon: string;
  author: string;
  permissions: string[];
  entryUrl: string;
  defaultProfileId: number;
  manifestDir: string;
  installedAt: number;
}

export interface WorkbenchPluginView extends WorkbenchPlugin {
  enabled: boolean;
  pinned: boolean;
  builtin: boolean;
}

export interface CustomWebPluginInput {
  id?: string;
  name: string;
  description: string;
  category?: string;
  icon?: string;
  entryUrl: string;
  defaultProfileId?: number;
  pinToSidebar?: boolean;
}

export interface ToolStatus {
  installed: boolean;
  path: string;
  version: string;
  managed: boolean;
}

export interface MediaEngineStatus {
  installed: boolean;
  path: string;
  version: string;
  managed: boolean;
  downloadDir: string;
  installing: boolean;
  ytDlp: ToolStatus;
  ffmpeg: ToolStatus;
  node: ToolStatus;
}

export interface MediaFormatOption {
  id: string;
  label: string;
  formatSpec: string;
  ext: string;
  resolution: string;
  filesizeBytes: number | null;
  audioOnly: boolean;
  withSubtitles: boolean;
}

export interface ParsedMediaInfo {
  url: string;
  title: string;
  uploader: string;
  extractor: string;
  durationSecs: number | null;
  thumbnail: string;
  webpageUrl: string;
  hasSubtitles: boolean;
  subtitleLangs: string[];
  formatOptions: MediaFormatOption[];
}

export interface MediaDownloadInput {
  url: string;
  title?: string;
  profileId: number;
  formatId: string;
  qualityLabel?: string;
  subtitles?: boolean;
  saveDir?: string;
}

export interface CloudWorkspaceDef {
  providerId: string;
  name: string;
  homeUrl: string;
  accent: string;
  desc: string;
}

export interface ParsedCloudLink {
  id: string;
  rawSnippet: string;
  providerId: string;
  providerName: string;
  cleanUrl: string;
  extractCode: string;
  linkKind: 'cloud_share' | 'direct_http' | 'magnet' | string;
  supportsDirectDownload: boolean;
  homeUrl: string;
}

export interface DirectLinkProbe {
  url: string;
  ok: boolean;
  status: number;
  fileName: string;
  contentLength: number | null;
  contentType: string;
  supportsRange: boolean;
  error: string;
}

export interface CloudBookmark {
  id: string;
  title: string;
  providerId: string;
  providerName: string;
  cleanUrl: string;
  extractCode: string;
  note: string;
  tags: string[];
  profileId: number;
  createdAt: number;
}

export interface DirectDownloadInput {
  url: string;
  title?: string;
  fileName?: string;
  profileId: number;
  referer?: string;
  userAgent?: string;
  saveDir?: string;
}

export interface TransferRecord {
  id: string;
  source: TransferSource | string;
  title: string;
  url: string;
  profileId: number;
  profileName: string;
  syncUuid?: string;
  quality: string;
  formatId: string;
  subtitles: boolean;
  fileName: string;
  referer: string;
  saveDir: string;
  outputPath: string;
  status: TransferStatus | string;
  percent: number;
  downloadedBytes: number;
  totalBytes: number | null;
  speedBytesPerSec: number;
  speedText: string;
  etaText: string;
  error: string;
  createdAt: number;
  updatedAt: number;
}

export interface WorkbenchOverview {
  plugins: WorkbenchPluginView[];
  downloadDir: string;
  cloudWorkspaces: CloudWorkspaceDef[];
  cloudBookmarks: CloudBookmark[];
  cloudDriveProfiles: Record<string, number>;
  transfers: TransferRecord[];
  mediaEngine: MediaEngineStatus;
  canvasLayout?: unknown;
}

export interface WorkbenchToolProgressEvent {
  tool: string;
  percent: number;
  downloadedBytes: number;
  totalBytes: number | null;
  speedBytesPerSec: number;
  stage: string;
  done: boolean;
  cancelled: boolean;
  error: string;
}

export interface ProfileStatusEvent {
  lastUsed?:number;
  profileId: number;
  running: boolean;
  cdpPort?: number | null;
  webdriverPort?: number | null;
  bridgePort?: number | null;
  pid?: number;
  tabsCount?: number;
  engineLabel?: string;
  launchMs?: number | null;
  launchMode?: LaunchMode;
  error?: string;
}

export interface KernelDownloadProgressEvent {
  kernelId: string;
  percent: number;
  stage: string;
  downloadedBytes: number;
  totalBytes: number | null;
  speedBytesPerSec?: number;
  etaSeconds?: number | null;
  cancelled?: boolean;
  done: boolean;
  error?: string;
}

export interface ProxyProbeProgressEvent {
  addressKey: string;
  done: number;
  total: number;
  result: ProbeResult;
}

export interface ProxyTrafficEvent {
  profileId: number;
  snapshot: BridgeSnapshot;
}

export interface ProfileTabsEvent {
  profileId: number;
  tabs: CdpTarget[];
}

export interface BatchProfileEditPayload {
  ids: number[];
  group?: string | null;
  tags?: string[] | null;
  tagMode?: TagPatchMode;
  proxy?: string | null;
  runtime?: EngineFamily | null;
  runtimeVersion?: string | null;
  rerollFingerprint?: boolean;
  os?: FingerprintConfig['os'] | null;
  browserVersion?: string | null;
}

export interface InlineProfileUpdatePayload {
  id: number;
  name?: string;
  note?: string;
  group?: string;
  tags?: string[];
  favorite?: boolean;
  pinned?: boolean;
  color?: number;
}

export interface BookmarkItem {
  title: string;
  url: string;
}

export interface BatchCloneProfilePayload {
  sourceId: number;
  count: number;
  namePrefix: string;
  startIndex: number;
  uniqueFingerprints: boolean;
  proxyGroup?: string | null;
  uniqueProxyOnly: boolean;
  fastestHealthyOnly?: boolean;
}

export interface DeduplicateRoutesReport {
  removed: number;
  kept: number;
  remappedProfiles: number;
}

export interface PurgeTrashReport {
  purgedCount: number;
  freedBytes: number;
}

export interface ProfileStorageItem {
  profileId: number;
  profileName: string;
  running: boolean;
  trashed: boolean;
  totalBytes: number;
  cacheBytes: number;
  stateBytes: number;
}

export interface StorageUsageReport {
  dataDir: string;
  totalBytes: number;
  databaseBytes: number;
  kernelsBytes: number;
  extensionsBytes: number;
  profilesStateBytes: number;
  prunableCacheBytes: number;
  runningCacheBytes: number;
  profileCount: number;
  topProfiles: ProfileStorageItem[];
}

export interface PruneCachesReport {
  cleanedProfiles: number;
  skippedRunning: number;
  freedBytes: number;
}

export interface IntegrityIssue {
  id: string;
  category: string;
  severity: 'error' | 'warn' | 'info' | string;
  title: string;
  detail: string;
  repairable: boolean;
}

export interface IntegrityHealthReport {
  checkedAt: number;
  healthy: boolean;
  redbOk: boolean;
  profilesCount: number;
  routesCount: number;
  accountsCount: number;
  extensionsCount: number;
  dpapiChecked: number;
  dpapiHealthy: number;
  dpapiCorrupted: number;
  missingExtensionsCount: number;
  danglingRefsCount: number;
  orphanSessionDirsCount: number;
  orphanSessionBytes: number;
  issues: IntegrityIssue[];
}

export interface IntegrityRepairReport {
  removedMissingExtensions: number;
  cleanedDanglingRefs: number;
  removedOrphanDirs: number;
  freedBytes: number;
  reportAfter: IntegrityHealthReport;
}

// ============================================================================
// v3.2.0 LumaPocket Sync v2.0 (Iroh P2P, Pairing, Proxy Tunnel & age .lpenv)
// ============================================================================

export interface TrustedPeer {
  nodeId: string;
  name: string;
  platform: string;
  pairedAtMs: number;
  lastSeenMs: number;
  relayUrl?: string | null;
  directAddrs?: string[];
}

export interface PendingPairView {
  requestId: string;
  nodeId: string;
  deviceName: string;
  platform: string;
  expiresAtSec: number;
}

export interface ActivePairingView {
  uri: string;
  qrSvg: string;
  expiresAtSec: number;
  nodeId: string;
  relayUrl?: string | null;
  directAddrs: string[];
}

export interface SyncStatusView {
  running: boolean;
  starting: boolean;
  nodeId: string;
  deviceName: string;
  relayUrl?: string | null;
  directAddrs: string[];
  trustedPeers: TrustedPeer[];
  activePairing?: ActivePairingView | null;
  pendingPairRequests: PendingPairView[];
  syncedProfilesCount: number;
  handoffPendingProfileIds: number[];
  lastError?: string | null;
}

export interface SyncStateChangedEvent {
  reason: string;
  profileId?: number;
  syncUuid?: string;
}

export interface VaultMergeStats {
  added: number;
  updated: number;
  deleted: number;
  conflicts: number;
  ignoredStale: number;
}

export interface EnvMergeSummary {
  syncUuid: string;
  profileId: number;
  revision: number;
  addedCookies: number;
  updatedCookies: number;
  totalCookies: number;
  bookmarksAdded: number;
  vault: VaultMergeStats;
  desktopFingerprintPreserved: boolean;
}

export interface LpenvExportReport {
  outputPath: string;
  environmentCount: number;
  totalCookies: number;
  totalVaultEntries: number;
  bytesWritten: number;
  armored: boolean;
}

export interface LpenvPreviewEnv {
  syncUuid: string;
  name: string;
  group: string;
  action: 'new' | 'update' | string;
  existingProfileId?: number | null;
  existingName?: string | null;
  cookieCount: number;
  vaultCount: number;
  bookmarkCount: number;
  tabCount: number;
  hasProxy: boolean;
  hasDesktopFingerprint: boolean;
  hasMobileFingerprint: boolean;
  desktopFingerprintPreserved: boolean;
}

export interface LpenvPreviewReport {
  schema: string;
  exportedAtMs: number;
  totalEnvironments: number;
  newCount: number;
  updateCount: number;
  environments: LpenvPreviewEnv[];
}

export interface LpenvImportReport {
  createdProfiles: number;
  updatedProfiles: number;
  cookiesStaged: number;
  bookmarksAdded: number;
  vault: VaultMergeStats;
  profileIds: number[];
}

// ============================================================================
// v3.3.0 LumaPocket Sync v2.0 Phase 2 (Blob AirDrop, Bento Sync, Scoped Inbox, Remote Tabs)
// ============================================================================

export interface InboxItem {
  id: string;
  scope: string;
  kind: 'url' | 'text' | 'totp' | string;
  content: string;
  title: string;
  createdAtMs: number;
  fromNodeId: string;
  profileId?: number | null;
  profileName: string;
  clipboardWritten: boolean;
}

export interface RemotePeerTab {
  peerNodeId: string;
  peerName: string;
  syncUuid: string;
  envName: string;
  title: string;
  url: string;
  active: boolean;
}

export interface SyncedMemoCheckItem {
  id: string;
  text: string;
  done: boolean;
}

export interface SyncedMemo {
  id: string;
  title: string;
  content: string;
  items: SyncedMemoCheckItem[];
  updatedAtMs: number;
  deleted: boolean;
}

export interface SyncedCloudBookmark {
  id: string;
  title: string;
  providerId: string;
  providerName: string;
  cleanUrl: string;
  extractCode: string;
  note: string;
  updatedAtMs: number;
  deleted: boolean;
}

export interface SyncedWebTool {
  id: string;
  title: string;
  url: string;
  description: string;
  accentHex: string;
  icon: string;
  updatedAtMs: number;
  deleted: boolean;
}

export interface WorkbenchSyncStats {
  memosMerged: number;
  bookmarksMerged: number;
  toolsMerged: number;
}

export interface WorkbenchSyncResponse {
  serverNowMs: number;
  memos: SyncedMemo[];
  cloudBookmarks: SyncedCloudBookmark[];
  webTools: SyncedWebTool[];
  stats: WorkbenchSyncStats;
}

export interface SyncSendFileResult {
  ok: boolean;
  accepted: boolean;
  autoPullStarted: boolean;
  savedName: string;
  ticketId: string;
  fileName: string;
  sizeBytes: number;
  sha256: string;
  mime: string;
  targetScope: string;
}

export interface SyncSendInboxResult {
  id: string;
  delivered: boolean;
  scope: string;
}

export interface SyncWorkbenchUpdatedEvent {
  serverNowMs: number;
  stats: WorkbenchSyncStats;
}

export interface SyncFileReceivedEvent {
  taskId: string;
  fileName: string;
  savedPath: string;
  sizeBytes: number;
  sha256: string;
  mime: string;
  targetScope: string;
  syncUuid: string;
  fromNodeId: string;
  resumed: boolean;
}

export interface SyncInboxUpdatedEvent {
  dismissedId: string;
}

// ============================================================================
// v3.2.0 Portable In-App Auto-Updater
// ============================================================================

export interface UpdateManifest {
  version: string;
  tag: string;
  publishedAt: string;
  notes: string;
  downloadUrl: string;
  sha256: string;
  sizeBytes: number;
}

export interface UpdateDownloadProgress {
  downloadedBytes: number;
  totalBytes: number | null;
  speedBytesPerSec: number;
  percent: number;
  stage: 'downloading' | 'verifying' | 'ready' | 'cancelled' | 'error' | string;
  error?: string;
}

export interface AppUpdateStatus {
  installOnExit?:boolean;
  currentVersion: string;
  lastCheckedAt: number;
  autoCheckUpdates: boolean;
  skippedVersion: string;
  availableUpdate?: UpdateManifest | null;
  updateAvailable: boolean;
  hasUnskippedUpdate: boolean;
  downloadState: 'idle' | 'checking' | 'downloading' | 'verifying' | 'ready' | 'error' | string;
  progress?: UpdateDownloadProgress | null;
  stagedPath?: string | null;
  stagedVersion?: string | null;
  installDirWritable: boolean;
  justUpdatedFrom?: string | null;
  runningProfilesCount: number;
  lastError?: string | null;
}

export interface CompanionStatus {
  apollo: {
    installed: boolean;
    running: boolean;
    serviceName: string;
    version: string;
    hostAddresses: string[];
    networkEndpoints?: {address:string;kind:string;label:string;priority:number}[];
    httpsPort: number;
    httpPort: number;
    webUiUrl: string;
    downloadUrl: string;
    artemisDownloadUrl: string;
    moonlightDownloadUrl: string;
    virtualDisplayRecommended: boolean;
    guidance: string;
    apps: { name: string; virtualDisplay: boolean }[];
  };
  scrcpy: { installed: boolean; version: string; adbInstalled: boolean; adbVersion: string };
  recentRemoteControls: RemoteControlEvent[];
}
export interface RemoteControlEvent {
  action: string;
  message: string;
  atMs: number;
}
export interface AdbDevice {
  serial: string;
  model: string;
  state: string;
  transport: string;
}
export interface CloudSyncConfigView {
  autoSyncEnabled?: boolean;
  includeAiPool?:boolean;
  enabled: boolean;
  provider: 's3' | 'webdav';
  endpoint: string;
  prefix: string;
  bucket: string;
  region: string;
  username: string;
  accessKeyId: string;
  pathStyle: boolean;
  bearer: boolean;
  hasPassword: boolean;
  hasSecretAccessKey: boolean;
  hasPassphrase: boolean;
  lastSyncAtMs: number;
  lastDirection: string;
  lastSnapshotSha256: string;
  lastError: string;
}
export interface CloudDiff {
  fallback?:boolean;hasAiPool?:boolean;aiPoolCount?:number;
  vaultCount?:number;
  profiles: LpenvPreviewReport;
  changes: WorkbenchSyncStats;
  workbench: { memos: number; cloudBookmarks: number; webTools: number };
  snapshotSha256: string;
}

export type DiagnosticChannel = {
  alpn: string;
  ok: boolean;
  path: string;
  rttMs: number | null;
  durationMs: number;
  error: string;
};
export type LinkReport = {
  nodeRunning: boolean;
  nodeSummary: string;
  localOnly: boolean;
  relayStatus: 'disabled' | 'connected' | 'unavailable';
  relayRttMs: number | null;
  paired: boolean;
  path: string;
  rttMs: number | null;
  channels: DiagnosticChannel[];
  systemProxy: boolean;
  tunDetected: boolean;
  reset: boolean;
};

export type RadarAccount = {
  healthScore: number;
  consecutiveErrors: number;
  nextResetSecs: number;
  providerRetryUntilMs?: number;
  modelFilter: string;
  todayRequests: number;
  todayTokens: number;
  avgLatencyMs: number;
  id: string;
  name: string;
  provider: string;
  mode: string;
  maskedKey: string;
  profileId: number;
  status: 'ready' | 'low' | 'cooldown' | 'error' | 'exhausted';
  remainingPercent: number | null;
  balanceText: string;
  cooldownUntilMs: number;
  resetAtMs: number;
  priority: number;
  enabled: boolean;
  lastCheckedMs: number;
  lastError: string;
  group: string;
  lowThresholdPercent: number;
  windowSec: number;
  running: boolean;
};
export type RadarHealth = {
  ok: boolean;
  gatewayRunning: boolean;
  gatewayPort: number;
  strategy: string;
  readyCount: number;
  cooldownCount: number;
  errorCount: number;
  exhaustedCount: number;
  selected: { openai: string | null; anthropic: string | null };
  accounts: Pick<RadarAccount, 'id' | 'provider' | 'enabled' | 'status' | 'healthScore' |
    'avgLatencyMs' | 'consecutiveErrors' | 'nextResetSecs'>[];
};
export type RadarView = {
  todayRequests: number;
  todayFailovers: number;
  todayTokens: number;
  gatewayRunning: boolean;
  gatewayPort: number;
  activeAccountId: string;
  strategy: string;
  accounts: RadarAccount[];
  recentSwitches: { fromName: string; toName: string; atMs: number; reason: string }[];
};
