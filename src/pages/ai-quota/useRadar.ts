import { useCallback, useEffect, useRef, useState } from 'react';
import { observe } from '../../runtime/lifecycle';
import { useRequests } from '../../runtime/useRequests';
import { api } from '../../api/client';
import type { RadarAccount as Account, RadarView } from '../../api/types';
import { toast } from '../../components/ui';
import { visibleInterval } from '../../runtime/visibleInterval';
import { isProviderBlocked } from './display';

export type RadarModel = ReturnType<typeof useRadar>;
export type ShowAccountForm = (action: string, target?: Account) => void;

export function useRadar() {
  const [v, set] = useState<RadarView>();
  const [busy, wait] = useState(false);
  const [failed, setFailed] = useState(false);
  const [now, tick] = useState(Date.now);
  const reads = useRequests();
  const writing = useRef(false);
  const dirty = useRef(false);
  const reload = useCallback(async () => {
    if (writing.current) {
      dirty.current = true;
      return;
    }
    const current = reads.begin();
    setFailed(false);
    try {
      const status = await api.quota({ action: 'status' });
      if (current()) set(status);
    } catch {
      // Keep the last good status. The initial empty state must also be retryable.
      if (current()) setFailed(true);
    }
  }, [reads]);
  useEffect(() => {
    void reload();
    const stop = observe(api.onQuota, () => void reload());
    let date = new Date().toDateString();
    const timer = visibleInterval(() => {
      tick(Date.now());
      const current = new Date().toDateString();
      if (date !== current) {
        date = current;
        void reload();
      }
    }, 1000);
    return () => {
      timer();
      stop();
    };
  }, [reload]);
  // A status reply can still contain an expired provider deadline. Key the
  // refresh on the deadline, not the object returned by the previous refresh.
  const expired = v?.accounts.flatMap((account) => {
    const deadlines = [account.status === 'cooldown' ? account.cooldownUntilMs : 0, account.providerRetryUntilMs ?? 0];
    return deadlines.filter((deadline) => deadline > 0 && deadline <= now)
      .map((deadline) => account.id + ':' + deadline);
  }).join('|');
  useEffect(() => {
    if (expired) void reload();
  }, [expired, reload]);
  async function run(action: string, input: Record<string, unknown> = {}) {
    if (writing.current || !reads.active()) return false;
    writing.current = true;
    const current = reads.begin();
    wait(true);
    try {
      const data = await api.quota({ action, ...input });
      if (!current()) return false;
      setFailed(false);
      set(data);
      return true;
    } catch (e) {
      if (current()) toast.error(String(e));
      return false;
    } finally {
      writing.current = false;
      if (current()) {
        wait(false);
        if (dirty.current) {
          dirty.current = false;
          void reload();
        }
      }
    }
  }
  const list = v?.accounts ?? [];
  const active = list.find((a) => a.id === v?.activeAccountId);
  const ready = list.filter(
    (a) => a.enabled && !isProviderBlocked(a, now) && ['ready', 'low'].includes(a.status),
  ).length;
  return { v, run, now, busy, active, list, ready, retry: failed ? reload : undefined };
}
