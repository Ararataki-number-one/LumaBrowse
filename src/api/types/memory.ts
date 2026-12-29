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
