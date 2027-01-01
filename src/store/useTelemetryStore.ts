import { create } from 'zustand';
import type {
  BridgeSnapshot,
  CdpTarget,
  MemoryTelemetrySnapshot,
  ProfileMemoryStats,
  RunningSessionView,
  TotpPreview,
} from '../api/types';

interface TelemetryState {
  trafficByProfileId: Record<number, BridgeSnapshot>;
  tabsByProfileId: Record<number, CdpTarget[]>;
  tabsCountByProfileId: Record<number, number>;
  trafficTicksByProfileId: Record<number, number>;
  totpByAccountId: Record<string, TotpPreview>;
  memorySnapshot: MemoryTelemetrySnapshot | null;
  memoryByProfileId: Record<number, ProfileMemoryStats>;

  syncFromRunning: (running: RunningSessionView[]) => void;
  setTrafficBatch: (batch: { profileId: number; snapshot: BridgeSnapshot }[]) => void;
  setTraffic: (profileId: number, snapshot: BridgeSnapshot) => void;
  setMemorySnapshot: (snap: MemoryTelemetrySnapshot) => void;
  setTabs: (profileId: number, tabs: CdpTarget[]) => void;
  setTabsCount: (profileId: number, count: number) => void;
  setTotpBatch: (map: Record<string, TotpPreview>) => void;
  mergeTotpBatch: (map: Record<string, TotpPreview>) => void;
  clearProfile: (profileId: number) => void;
  pruneClosed: (running: RunningSessionView[]) => void;
}

// IPC deserializes fresh objects even when every counter is unchanged.
function sameFields<T extends object>(a: T | null | undefined, b: T, skip?: keyof T) {
  if (a === b) return true;
  if (!a) return false;
  for (const key in b) if (key !== skip && a[key] !== b[key]) return false;
  for (const key in a) if (!(key in b)) return false;
  return true;
}

// A late sample can outlive the profile-status event. Retain current values
// for live profiles, including traffic newer than the last bootstrap.
function retainProfiles(state: TelemetryState, keep: (id: number) => boolean) {
  let changed = false;
  function retain<T>(map: Record<number, T>) {
    let next = map;
    for (const key in map) {
      if (keep(+key)) continue;
      if (next === map) next = { ...map };
      delete next[+key];
      changed = true;
    }
    return next;
  }
  const snapshot = state.memorySnapshot;
  let memorySnapshot = snapshot;
  if (snapshot && snapshot.profiles.some((row) => !keep(row.profileId))) {
    changed = true;
    const profiles = snapshot.profiles.filter((row) => keep(row.profileId));
    const sum = (key: keyof ProfileMemoryStats) =>
      profiles.reduce((total, row) => total + (row[key] ?? 0), 0);
    memorySnapshot = {
      ...snapshot,
      profiles,
      totalBrowsersPrivateBytes: sum('privateBytes'),
      totalBrowsersWorkingSetBytes: sum('workingSetBytes'),
      totalBrowsersPrivateWorkingSetBytes: sum('privateWorkingSetBytes'),
      totalBrowserProcesses: sum('processCount'),
    };
  }
  const patch = {
    memorySnapshot,
    trafficByProfileId: retain(state.trafficByProfileId),
    tabsByProfileId: retain(state.tabsByProfileId),
    tabsCountByProfileId: retain(state.tabsCountByProfileId),
    trafficTicksByProfileId: retain(state.trafficTicksByProfileId),
    memoryByProfileId: retain(state.memoryByProfileId),
  };
  return changed ? patch : state;
}

function retainRunning(state: TelemetryState, running: RunningSessionView[]) {
  const active = new Set<number>();
  for (const session of running) active.add(session.profileId);
  return retainProfiles(state, (id) => active.has(id));
}

export const useTelemetryStore = create<TelemetryState>((set, get) => ({
  trafficByProfileId: {},
  tabsByProfileId: {},
  tabsCountByProfileId: {},
  trafficTicksByProfileId: {},
  totpByAccountId: {},
  memorySnapshot: null,
  memoryByProfileId: {},

  syncFromRunning: (running) =>
    set((state) => {
      const retained = retainRunning(state, running);
      let { trafficByProfileId, tabsCountByProfileId } = retained;
      for (const { profileId: id, bridge, tabsCount } of running) {
        if (bridge && !sameFields(trafficByProfileId[id], bridge)) {
          if (trafficByProfileId === state.trafficByProfileId) trafficByProfileId = { ...trafficByProfileId };
          trafficByProfileId[id] = bridge;
        }
        const count = retained.tabsByProfileId[id]?.length ?? tabsCount;
        if (tabsCountByProfileId[id] !== count) {
          if (tabsCountByProfileId === state.tabsCountByProfileId) tabsCountByProfileId = { ...tabsCountByProfileId };
          tabsCountByProfileId[id] = count;
        }
      }
      if (retained !== state) return { ...retained, trafficByProfileId, tabsCountByProfileId };
      return trafficByProfileId === state.trafficByProfileId && tabsCountByProfileId === state.tabsCountByProfileId
        ? state
        : { trafficByProfileId, tabsCountByProfileId };
    }),

  setTrafficBatch: (batch) =>
    set((state) => {
      let { trafficByProfileId, trafficTicksByProfileId } = state;
      for (const { profileId, snapshot } of batch) {
        if (sameFields(trafficByProfileId[profileId], snapshot)) continue;
        if (trafficByProfileId === state.trafficByProfileId) {
          trafficByProfileId = { ...trafficByProfileId };
          trafficTicksByProfileId = { ...trafficTicksByProfileId };
        }
        trafficByProfileId[profileId] = snapshot;
        trafficTicksByProfileId[profileId] = (trafficTicksByProfileId[profileId] ?? 0) + 1;
      }
      return trafficByProfileId === state.trafficByProfileId
        ? state
        : { trafficByProfileId, trafficTicksByProfileId };
    }),
  setTraffic: (profileId, snapshot) => get().setTrafficBatch([{ profileId, snapshot }]),

  setMemorySnapshot: (snap) =>
    set((state) => {
      const previous = state.memoryByProfileId;
      if (
        state.memorySnapshot?.profiles.length === snap.profiles.length &&
        snap.profiles.every((item, i) => sameFields(state.memorySnapshot?.profiles[i], item))
      ) {
        return sameFields(state.memorySnapshot, snap, 'profiles')
          ? state
          : { memorySnapshot: { ...snap, profiles: state.memorySnapshot.profiles } };
      }
      const memoryByProfileId: Record<number, ProfileMemoryStats> = {};
      for (const item of snap.profiles) {
        const old = previous[item.profileId];
        memoryByProfileId[item.profileId] = sameFields(old, item) ? old : item;
      }
      return { memorySnapshot: snap, memoryByProfileId };
    }),

  setTabs: (profileId, tabs) =>
    set((state) => {
      const old = state.tabsByProfileId[profileId];
      const same = old === tabs ||
        (old?.length === tabs.length && tabs.every((tab, i) => sameFields(old[i], tab)));
      const counted = state.tabsCountByProfileId[profileId] === tabs.length;
      if (same && counted) return state;
      return {
        tabsByProfileId: same ? state.tabsByProfileId : { ...state.tabsByProfileId, [profileId]: tabs },
        tabsCountByProfileId: counted ? state.tabsCountByProfileId : {
          ...state.tabsCountByProfileId, [profileId]: tabs.length,
        },
      };
    }),

  setTabsCount: (profileId, count) =>
    set((state) => {
      if (state.tabsCountByProfileId[profileId] === count) return state;
      return {
        tabsCountByProfileId: {
          ...state.tabsCountByProfileId,
          [profileId]: count,
        },
      };
    }),

  setTotpBatch: (map) => set({ totpByAccountId: map }),

  mergeTotpBatch: (map) =>
    set((state) => ({
      totpByAccountId: { ...state.totpByAccountId, ...map },
    })),

  clearProfile: (profileId) => set((state) => retainProfiles(state, (id) => id !== profileId)),
  pruneClosed: (running) => set((state) => retainRunning(state, running)),
}));
