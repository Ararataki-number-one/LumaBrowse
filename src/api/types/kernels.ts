import type { EngineFamily } from './common';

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
