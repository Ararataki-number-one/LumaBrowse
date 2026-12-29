import { useCallback, useEffect, useState } from 'react';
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
  const [now, tick] = useState(Date.now);
  const reload = useCallback(
    () =>
      api
        .quota({ action: 'status' })
        .then(set)
        .catch(() => {}),
    [],
  );
  useEffect(() => {
    void reload();
    const ready = api.onQuota(() => void reload());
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
      void ready.then((stop) => stop());
    };
  }, [reload]);
  useEffect(() => {
    if (
      v?.accounts.some(
        (a) =>
          (a.status === 'cooldown' && a.cooldownUntilMs <= now) ||
          ((a.providerRetryUntilMs ?? 0) > 0 && a.providerRetryUntilMs! <= now),
      )
    )
      void reload();
  }, [v, now, reload]);
  async function run(action: string, input: Record<string, unknown> = {}) {
    wait(true);
    try {
      const data = await api.quota({ action, ...input });
      set(data);
      return true;
    } catch (e) {
      toast.error(String(e));
      return false;
    } finally {
      wait(false);
    }
  }
  const list = v?.accounts ?? [];
  const active = list.find((a) => a.id === v?.activeAccountId);
  const ready = list.filter(
    (a) => a.enabled && !isProviderBlocked(a, now) && ['ready', 'low'].includes(a.status),
  ).length;
  return { v, run, now, busy, active, list, ready };
}
