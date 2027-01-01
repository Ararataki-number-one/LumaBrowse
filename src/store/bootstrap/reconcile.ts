import type { BootstrapState } from '../../api/types';

// Revisions in legacy views can have second precision. Compare projected fields
// before reusing an entity even when two writes have the same timestamp.
function equal(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (
    !a ||
    !b ||
    typeof a !== 'object' ||
    typeof b !== 'object' ||
    Array.isArray(a) !== Array.isArray(b)
  )
    return false;
  if (Array.isArray(a) && Array.isArray(b)) {
    if (a.length !== b.length) return false;
    for (let i = 0; i < a.length; i++) if (!equal(a[i], b[i])) return false;
    return true;
  }
  for (const k in a) {
    if (!Object.hasOwn(b, k) || !equal(Reflect.get(a, k), Reflect.get(b, k))) return false;
  }
  for (const k in b) if (!Object.hasOwn(a, k)) return false;
  return true;
}

export function share<T extends { id: string | number }>(old: T[], next: T[]) {
  if (old === next) return old;
  // Most reads preserve order. Only build an index after an insertion, deletion or sort.
  let index: Map<T['id'], T> | undefined;
  let rows: T[] | undefined;
  for (let i = 0; i < next.length; i++) {
    const item = next[i];
    let prev: T | undefined = old[i];
    if (prev?.id !== item.id) {
      if (!index) {
        index = new Map();
        for (const row of old) index.set(row.id, row);
      }
      prev = index.get(item.id);
    }
    const row = prev && equal(prev, item) ? prev : item;
    if (!rows && row !== old[i]) rows = old.slice(0, i);
    rows?.push(row);
  }
  return rows ?? (old.length === next.length ? old : old.slice(0, next.length));
}

export function reconcile(old: BootstrapState, base: BootstrapState, next: BootstrapState) {
  const result = {
    ...next,
    profiles: old.profiles === base.profiles ? share(old.profiles, next.profiles) : old.profiles,
    accounts: old.accounts === base.accounts ? share(old.accounts, next.accounts) : old.accounts,
    routes: old.routes === base.routes ? share(old.routes, next.routes) : old.routes,
  };
  for (const key of Object.keys(old) as (keyof BootstrapState)[]) {
    if (key === 'profiles' || key === 'accounts' || key === 'routes') continue;
    if (old[key] !== base[key] || equal(old[key], next[key])) Reflect.set(result, key, old[key]);
  }
  return result;
}
