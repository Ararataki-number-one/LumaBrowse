import { lazy } from 'react';
const paged = () => import('../pages/PagedWindowsTable');
const virtual = () =>
  import('../components/VirtualWindowsTable').then((m) => ({ default: m.VirtualWindowsTable }));
export let PagedWindowsTable: React.ComponentType<
  React.ComponentProps<Awaited<ReturnType<typeof paged>>['default']>
> = lazy(paged);
export let VirtualWindowsTable: React.ComponentType<
  React.ComponentProps<Awaited<ReturnType<typeof virtual>>['default']>
> = lazy(virtual);

// Predict only the table mode. The persisted Rust preference always wins.
const key = 'luma.virtual';
export function rememberTable(perPage: number) {
  try {
    localStorage.setItem(key, perPage === 0 ? '1' : '0');
  } catch {
    /* storage is optional */
  }
}
export function warmTable() {
  let mode = 20;
  try {
    if (localStorage.getItem(key) === '1') mode = 0;
  } catch {
    /* default pagination */
  }
  performance.mark('table-request');
  const ready = loadInitialTable(mode);
  void ready.catch(() => {}); // retry on demand if the speculative import failed
  return { mode, ready };
}
export async function loadInitialTable(perPage: number) {
  if (perPage === 0) VirtualWindowsTable = (await virtual()).default;
  else PagedWindowsTable = (await paged()).default;
  performance.mark('table-ready');
}
