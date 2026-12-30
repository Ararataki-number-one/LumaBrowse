import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

export type UnlistenFn = () => void;

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

export async function tauriInvoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (!isTauriRuntime()) {
    const { mockInvoke } = await import('./mockClient');
    return mockInvoke<T>(cmd, args);
  }
  return invoke<T>(cmd, args);
}

export async function tauriListen<T>(
  event: string,
  handler: (payload: T) => void
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) return () => {};
  return listen<T>(event, (ev) => handler(ev.payload));
}
