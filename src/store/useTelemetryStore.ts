import { create } from 'zustand';
import type {
  BridgeSnapshot,
  CdpTarget,
  MemoryTelemetrySnapshot,
  ProfileMemoryStats,
  RunningSessionView,
  TotpPreview,
} from '../api/types';

export interface TelemetryState {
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
      const nextTraffic: Record<number, BridgeSnapshot> = {};
      const nextTabsCount: Record<number, number> = {};
      const nextTabs: Record<number, CdpTarget[]> = {};
      const nextTicks: Record<number, number> = {};

      for (const { profileId: id, bridge, tabsCount } of running) {
        const traffic = bridge ?? state.trafficByProfileId[id];
        const tabs = state.tabsByProfileId[id];
        const ticks = state.trafficTicksByProfileId[id];
        if (traffic) nextTraffic[id] = traffic;
        nextTabsCount[id] = tabs?.length ?? tabsCount;
        if (tabs) nextTabs[id] = tabs;
        if (ticks) nextTicks[id] = ticks;
      }

      return {
        trafficByProfileId: nextTraffic,
        tabsCountByProfileId: nextTabsCount,
        tabsByProfileId: nextTabs,
        trafficTicksByProfileId: nextTicks,
      };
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
        snap.profiles.every((item) => sameFields(previous[item.profileId], item))
      ) {
        return sameFields(state.memorySnapshot, snap, 'profiles') ? state : { memorySnapshot: snap };
      }
      const memoryByProfileId: Record<number, ProfileMemoryStats> = {};
      for (const item of snap.profiles) {
        const old = previous[item.profileId];
        memoryByProfileId[item.profileId] = sameFields(old, item) ? old : item;
      }
      return { memorySnapshot: snap, memoryByProfileId };
    }),

  setTabs: (profileId, tabs) =>
    set((state) => ({
      tabsByProfileId: {
        ...state.tabsByProfileId,
        [profileId]: tabs,
      },
      tabsCountByProfileId: {
        ...state.tabsCountByProfileId,
        [profileId]: tabs.length,
      },
    })),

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
  pruneClosed: (running) => {
    const active = new Set(running.map((session) => session.profileId));
    set((state) => retainProfiles(state, (id) => active.has(id)));
  },
}));
