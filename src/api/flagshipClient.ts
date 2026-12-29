import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { isTauriRuntime, type UnlistenFn } from './client';
import type { LaunchMode, ProfileView, RunningSessionView } from './types';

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

async function call<T>(cmd: string, args?: Record<string, unknown>, fallback?: T): Promise<T> {
  if (!isTauriRuntime()) {
    if (fallback !== undefined) return fallback;
    throw new Error('请在桌面客户端中使用该功能');
  }
  return invoke<T>(cmd, args);
}

export const flagshipApi = {
  listHibernated: () => call<HibernatedProfile[]>('list_hibernated_profiles', undefined, []),
  hibernateProfile: (profileId: number, reason = 'manual') =>
    call<HibernatedProfile>('hibernate_profile', { profileId, reason }),
  wakeHibernated: (profileId: number, mode?: LaunchMode) =>
    call<RunningSessionView>('wake_hibernated_profile', { profileId, mode: mode ?? null }),
  discardHibernated: (profileId: number) =>
    call<boolean>('discard_hibernated_profile', { profileId }, true),
  onHibernatedUpdated: async (
    cb: (list: HibernatedProfile[]) => void
  ): Promise<UnlistenFn> => {
    if (!isTauriRuntime()) return () => {};
    return listen<HibernatedProfile[]>('hibernated-updated', (ev) => cb(ev.payload));
  },

  alignProfileGeo: (profileId: number, probeIfMissing = false) =>
    call<GeoAlignReport>('align_profile_to_proxy_geo', { profileId, probeIfMissing }),
  listSnapshots: (profileId: number) =>
    call<ProfileSnapshotMeta[]>('list_profile_snapshots', { profileId }, []),
  createSnapshot: (profileId: number, label: string) =>
    call<ProfileSnapshotMeta>('create_profile_snapshot', { profileId, label }),
  restoreSnapshot: (profileId: number, snapId: string) =>
    call<ProfileView>('restore_profile_snapshot', { profileId, snapId }),
  deleteSnapshot: (profileId: number, snapId: string) =>
    call<boolean>('delete_profile_snapshot', { profileId, snapId }, true),

  createDesktopShortcut: (profileId: number, destDir?: string) =>
    call<DesktopShortcutResult>('create_profile_desktop_shortcut', {
      profileId,
      destDir: destDir ?? null,
    }),

  captureGridWall: (profileIds?: number[]) =>
    call<GridWallTile[]>(
      'capture_grid_wall_snapshots',
      { profileIds: profileIds ?? null },
      []
    ),

  syncBroadcast: (profileIds: number[], action: SyncBroadcastAction, humanize = true) =>
    call<SyncBroadcastReport>('sync_broadcast_action', { profileIds, action, humanize }),

  listMacros: () => call<RpaMacro[]>('list_rpa_macros', undefined, []),
  saveMacro: (macroItem: RpaMacro) => call<RpaMacro>('save_rpa_macro', { macroItem }),
  deleteMacro: (macroId: string) => call<boolean>('delete_rpa_macro', { macroId }, true),
  runMacro: (macroId: string, profileIds: number[], staggerMs = 200) =>
    call<RpaRunReport>('run_rpa_macro', { macroId, profileIds, staggerMs }),

  auditFleet: () =>
    call<FleetAuditSummary>('audit_all_profiles_summary', undefined, {
      auditedAt: 0,
      totalProfiles: 0,
      averageScore: 100,
      needsFixCount: 0,
      aPlusCount: 0,
      items: [],
    }),
  fixAllProfiles: () => call<FleetAutoFixReport>('fix_all_profiles_environment'),
  hibernateAll: (reason = 'manual-all') =>
    call<HibernatedProfile[]>('hibernate_all_running_profiles', { reason }, []),
  optimizeMemory: (profileId?: number, includeManager = true) =>
    call<MemoryTrimReport>('optimize_browser_memory', {
      profileId: profileId ?? null,
      includeManager,
    }),
};
