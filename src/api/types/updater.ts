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
