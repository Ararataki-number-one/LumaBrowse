import { useShallow } from 'zustand/react/shallow';
import { useAppStore } from '../useAppStore';
import type { BootstrapState, RouteView } from '../../api/types';
export function useFields<K extends keyof BootstrapState>(...keys: K[]) {
  return useAppStore(
    useShallow((s) => {
      const b = s.bootstrap;
      if (!b) return null;
      const fields = {} as Pick<BootstrapState, K>;
      for (const key of keys) fields[key] = b[key];
      return fields;
    })
  );
}
export function routeIndex(routes: RouteView[]) {
  const byId = new Map<string, RouteView>(),
    byDisplay = new Map<string, RouteView>(),
    byHostPort = new Map<string, RouteView>();
  for (const r of routes) {
    byId.set(r.id, r);
    if (r.addressDisplay) byDisplay.set(r.addressDisplay, r);
    if (r.hostPort) byHostPort.set(r.hostPort.toLowerCase(), r);
  }
  return { byId, byDisplay, byHostPort };
}
