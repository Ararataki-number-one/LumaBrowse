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

export async function loadInitialTable(perPage: number) {
  if (perPage === 0) VirtualWindowsTable = (await virtual()).default;
  else PagedWindowsTable = (await paged()).default;
  performance.mark('table-ready');
}
