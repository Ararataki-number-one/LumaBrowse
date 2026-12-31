import * as React from 'react';
import type { Notice } from './overlayTypes';
export type { Notice } from './overlayTypes';

let seq = 0;
let queue: Notice[] = [];
const listeners = new Set<() => void>();
function publish(next: Notice[]) {
  queue = next;
  listeners.forEach(fn => fn());
}
function subscribe(fn: () => void) {
  listeners.add(fn);
  return () => {
    listeners.delete(fn);
    if (!listeners.size) queueMicrotask(() => { if (!listeners.size) queue = []; });
  };
}
function remove(id: string) {
  if (queue.some(t => t.id === id)) publish(queue.filter(t => t.id !== id));
}
function sender(type: Notice['type'], duration: number) {
  return (title: string, description?: string, timeout = duration) => {
    const id = 'toast-' + ++seq;
    publish([{ id, type, title, description, timeout }, ...queue.slice(0, 2)]);
    return id;
  };
}
export const toast = {
  success: sender('success', 2200), info: sender('info', 2200),
  warning: sender('warning', 2800), error: sender('error', 3600),
};

const List = React.lazy(() => import('./toast-list'));
const snapshot = () => queue;
function Notifications() {
  const items = React.useSyncExternalStore(subscribe, snapshot, snapshot);
  return items.length ? <React.Suspense fallback={null}>
    <List items={items} remove={remove} />
  </React.Suspense> : null;
}

export const ToastProvider: React.FC<{ children: React.ReactNode }> = ({ children }) =>
  <>{children}<Notifications /></>;
