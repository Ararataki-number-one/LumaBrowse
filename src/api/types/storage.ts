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
