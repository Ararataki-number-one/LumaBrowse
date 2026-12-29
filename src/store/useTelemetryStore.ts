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
}

// IPC deserializes fresh objects even when every counter is unchanged.
function sameFields<T extends object>(a: T | null | undefined, b: T, skip?: keyof T) {
  if (a === b) return true;
  if (!a) return false;
  for (const key in b) if (key !== skip && a[key] !== b[key]) return false;
  for (const key in a) if (!(key in b)) return false;
  return true;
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
      const aliveIds = new Set<number>();
      const nextTraffic: Record<number, BridgeSnapshot> = {};
      const nextTabsCount: Record<number, number> = {};
      const nextTabs: Record<number, CdpTarget[]> = {};
      const nextTicks: Record<number, number> = {};

      for (const r of running) {
        aliveIds.add(r.profileId);
        if (r.bridge) {
          nextTraffic[r.profileId] = r.bridge;
        } else if (state.trafficByProfileId[r.profileId]) {
          nextTraffic[r.profileId] = state.trafficByProfileId[r.profileId];
        }
        nextTabsCount[r.profileId] = state.tabsByProfileId[r.profileId]?.length ?? r.tabsCount;
        if (state.tabsByProfileId[r.profileId]) {
          nextTabs[r.profileId] = state.tabsByProfileId[r.profileId];
        }
        if (state.trafficTicksByProfileId[r.profileId]) {
          nextTicks[r.profileId] = state.trafficTicksByProfileId[r.profileId];
        }
      }

      // Only preserve tabs for running profiles
      for (const key of Object.keys(state.tabsByProfileId)) {
        const id = Number(key);
        if (aliveIds.has(id) && !nextTabs[id]) {
          nextTabs[id] = state.tabsByProfileId[id];
        }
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

  clearProfile: (profileId) =>
    set((state) => {
      const nextTraffic = { ...state.trafficByProfileId };
      const nextTabs = { ...state.tabsByProfileId };
      const nextTabsCount = { ...state.tabsCountByProfileId };
      const nextTicks = { ...state.trafficTicksByProfileId };
      const nextMem = { ...state.memoryByProfileId };
      delete nextTraffic[profileId];
      delete nextTabs[profileId];
      delete nextTabsCount[profileId];
      delete nextTicks[profileId];
      delete nextMem[profileId];
      return {
        trafficByProfileId: nextTraffic,
        tabsByProfileId: nextTabs,
        tabsCountByProfileId: nextTabsCount,
        trafficTicksByProfileId: nextTicks,
        memoryByProfileId: nextMem,
      };
    }),
}));
