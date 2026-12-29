import type { LaunchMode } from './common';

export interface HibernatedProfile {
  profileId: number;
  profileName: string;
  hibernatedAt: number;
  urls: string[];
  launchMode: LaunchMode;
  freedMemoryBytes: number;
  reason: string;
}

export interface GeoAlignReport {
  profileId: number;
  source: 'cached_route' | 'live_probe';
  exitIp: string;
  countryCode: string;
  timezone: string;
  languages: string[];
  latitude: number | null;
  longitude: number | null;
  webrtcMode: string;
  snapshotId: string | null;
  changedFields: string[];
}

export interface ProfileSnapshotMeta {
  id: string;
  profileId: number;
  label: string;
  createdAt: number;
  runtime: string;
  os: string;
  seed: number;
  hasProxy: boolean;
  cookieCount: number;
  tabCount: number;
  sha256: string;
}

export interface DesktopShortcutResult {
  profileId: number;
  shortcutPath: string;
  targetExe: string;
  arguments: string;
}

export interface GridWallTile {
  profileId: number;
  profileName: string;
  engineFamily: string;
  launchMode: LaunchMode;
  pid: number;
  url: string;
  title: string;
  format: string;
  imageBase64?: string | null;
  privateBytes: number;
  processCount: number;
  error: string;
}

export type SyncBroadcastAction =
  | { type: 'openUrl'; url: string }
  | { type: 'click'; selector?: string; text?: string; x?: number; y?: number }
  | {
      type: 'type';
      selector: string;
      text: string;
      splitLines?: boolean;
      clear?: boolean;
      pressEnter?: boolean;
    }
  | { type: 'scroll'; deltaX?: number; deltaY?: number }
  | { type: 'reload' }
  | { type: 'history'; delta: number }
  | { type: 'newTab'; url: string };

export interface SyncProfileOutcome {
  profileId: number;
  ok: boolean;
  delayMs: number;
  detail: string;
  error: string;
}

export interface SyncBroadcastReport {
  total: number;
  succeeded: number;
  failed: number;
  elapsedMs: number;
  outcomes: SyncProfileOutcome[];
}

export type RpaStep =
  | { type: 'openUrl'; url: string; waitMs?: number }
  | { type: 'wait'; selector?: string; text?: string; timeoutMs?: number }
  | { type: 'click'; selector?: string; text?: string; x?: number; y?: number }
  | { type: 'type'; selector: string; text: string; clear?: boolean; pressEnter?: boolean }
  | { type: 'eval'; expression: string }
  | { type: 'sleep'; ms: number };

export interface RpaMacro {
  id: string;
  name: string;
  description: string;
  steps: RpaStep[];
  updatedAt: number;
}

export interface RpaProfileRunOutcome {
  profileId: number;
  ok: boolean;
  completedSteps: number;
  totalSteps: number;
  elapsedMs: number;
  lastResult: unknown;
  error: string;
}

export interface RpaRunReport {
  macroId: string;
  macroName: string;
  total: number;
  succeeded: number;
  failed: number;
  elapsedMs: number;
  outcomes: RpaProfileRunOutcome[];
}

export interface FleetAuditProfileItem {
  profileId: number;
  name: string;
  score: number;
  grade: string;
  fixableCount: number;
}

export interface FleetAuditSummary {
  auditedAt: number;
  totalProfiles: number;
  averageScore: number;
  needsFixCount: number;
  aPlusCount: number;
  items: FleetAuditProfileItem[];
}

export interface FleetAutoFixReport {
  fixedProfiles: number;
  totalFixesApplied: number;
  snapshotsCreated: number;
  beforeAverageScore: number;
  afterAverageScore: number;
  summary: FleetAuditSummary;
}

export interface MemoryTrimReport {
  trimmedProcesses: number;
  cdpPurgedTargets: number;
  ecoQosProcesses: number;
  beforeWorkingSetBytes: number;
  afterWorkingSetBytes: number;
  reclaimedWorkingSetBytes: number;
  beforePrivateBytes: number;
  afterPrivateBytes: number;
  reclaimedPrivateBytes: number;
}
