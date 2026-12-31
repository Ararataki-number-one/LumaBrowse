import { useEffect, useState } from 'react';
import { api } from '../api/client';
import type { PlatformAccountView, TotpPreview } from '../api/types';
import { useTelemetryStore } from '../store/useTelemetryStore';

const subscribers = new Map<symbol, PlatformAccountView[]>();
let warm: PlatformAccountView[] = [];
const versions = new Map<string, number>();
let paused = false;
let windowId = -1,
  epoch = 0,
  timer = 0,
  active = false,
  dirty = false;
function clear() {
  epoch++;
  versions.clear();
  clearTimeout(timer);
  useTelemetryStore.getState().setTotpBatch({});
}
async function refresh() {
  if (document.hidden || paused) return;
  if (active) {
    dirty = true;
    return;
  }
  const slot = Math.floor(Date.now() / 30000);
  if (slot !== windowId) {
    clear();
    windowId = slot;
  }
  const demand = new Map<string, number>();
  for (const accounts of [warm, ...subscribers.values()])
    for (const a of accounts) if (a.hasTotp) demand.set(a.id, a.updated);
  const ids = [...demand.keys()].filter((id) => versions.get(id) !== demand.get(id));
  const revision = epoch;
  if (ids.length) {
    for (const id of ids) versions.delete(id);
    active = true;
    try {
      const perf = window.__LUMA_PERF__;
      if (perf) perf.totpBatches = (perf.totpBatches ?? 0) + 1;
      const result = await api.batchPreviewTotp(ids);
      if (revision === epoch && slot === Math.floor(Date.now() / 30000) && !document.hidden && result) {
        for (const id of ids) if (result[id]) versions.set(id, demand.get(id) ?? 0);
        useTelemetryStore.getState().mergeTotpBatch(result);
      }
    } catch {
      /* A failed batch is retried on the next visible tick. */
    } finally {
      active = false;
    }
  }
  if (dirty) {
    dirty = false;
    void refresh();
    return;
  }
  if (revision !== epoch) return;
  clearTimeout(timer);
  if (!demand.size) return;
  timer = window.setTimeout(
    () => {
      // A prewarmed slot expires once. Only mounted account views need the next one.
      warm = [];
      if (subscribers.size) void refresh();
      else clear();
    },
    Math.max(1, 30000 - (Date.now() % 30000))
  );
}
export function prewarmTotpCache(accounts: PlatformAccountView[], invalidate = false) {
  warm = accounts;
  if (invalidate) clear();
  void refresh();
}
export function watchTotp() {
  const suspend = () => {
    paused = true;
    warm = [];
    clear();
  };
  const resume = () => {
    if (document.hidden) suspend();
    else {
      paused = false;
      void refresh();
    }
  };
  window.addEventListener('blur', suspend);
  window.addEventListener('focus', resume);
  document.addEventListener('visibilitychange', resume);
  return () => {
    window.removeEventListener('blur', suspend);
    window.removeEventListener('focus', resume);
    document.removeEventListener('visibilitychange', resume);
    warm = [];
    clear();
  };
}
export function useTotp(accounts: PlatformAccountView[] | null) {
  const cache = useTelemetryStore((s) => s.totpByAccountId);
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    if (!accounts?.some((a) => a.hasTotp)) return;
    const key = Symbol();
    subscribers.set(key, accounts);
    void refresh();
    const update = () => {
      const t = Date.now();
      setNow(t);
      if (
        !document.hidden &&
        !paused &&
        (windowId !== Math.floor(t / 30000) ||
          accounts.some((a) => a.hasTotp && versions.get(a.id) !== a.updated))
      )
        void refresh();
    };
    let tick = 0;
    const schedule = () => {
      window.clearInterval(tick);
      if (!document.hidden && !paused) {
        update();
        tick = window.setInterval(update, 1000);
      }
    };
    document.addEventListener('visibilitychange', schedule);
    window.addEventListener('focus', schedule);
    window.addEventListener('blur', schedule);
    schedule();
    return () => {
      document.removeEventListener('visibilitychange', schedule);
      window.removeEventListener('focus', schedule);
      window.removeEventListener('blur', schedule);
      clearInterval(tick);
      subscribers.delete(key);
      if (!subscribers.size) {
        warm = [];
        clear();
      }
    };
  }, [accounts]);
  const result: Record<string, TotpPreview> = {};
  if (accounts)
    for (const a of accounts) {
      const v = cache[a.id];
      if (v && versions.get(a.id) === a.updated && windowId === Math.floor(Date.now() / 30000))
        result[a.id] = { ...v, remaining: 30 - (Math.floor(now / 1000) % 30) };
    }
  return result;
}
