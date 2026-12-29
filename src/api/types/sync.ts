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
