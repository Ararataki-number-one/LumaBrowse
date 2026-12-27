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
  const keys = Object.keys(a);
  return (
    keys.length === Object.keys(b).length &&
    keys.every((k) => Object.hasOwn(b, k) && equal(Reflect.get(a, k), Reflect.get(b, k)))
  );
}
export function share<T extends { id: string | number }>(old: T[], next: T[]) {
  const index = new Map(old.map((x) => [x.id, x]));
  const rows = next.map((x) => {
    const prev = index.get(x.id);
    return prev && equal(prev, x) ? prev : x;
  });
  return old.length === rows.length && rows.every((x, i) => x === old[i]) ? old : rows;
}
export function reconcile(old: BootstrapState, base: BootstrapState, next: BootstrapState) {
  const result = {
    ...next,
    profiles: share(old.profiles, next.profiles),
    accounts: share(old.accounts, next.accounts),
    routes: share(old.routes, next.routes),
  };
  for (const key of Object.keys(old) as (keyof BootstrapState)[]) {
    if (
      old[key] !== base[key] ||
      (!['profiles', 'accounts', 'routes'].includes(key) && equal(old[key], next[key]))
    )
      Object.assign(result, { [key]: old[key] });
  }
  return result;
}
