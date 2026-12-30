import type { RunningSessionView } from '../../api/types';

// Profile IDs survive restarts. Never transfer an explicit target selection
// to another process that happened to reopen the same profile.
function identity(s: RunningSessionView) {
  return [s.profileId, s.pid, s.startedAt, s.cdpPort, s.webdriverPort].join(':');
}

export function gridIdentity(running: RunningSessionView[]) {
  return running.map((s) => identity(s) + ':' + s.launchMode).sort().join('|');
}

export function selectedSessions(running: RunningSessionView[], ids: number[]) {
  const current = new Map(running.map((s) => [s.profileId, identity(s)]));
  const selected = new Map<number, string>();
  for (const id of ids) {
    const key = current.get(id);
    if (key) selected.set(id, key);
  }
  return selected;
}

export function selectedProfiles(
  running: RunningSessionView[],
  selection: ReturnType<typeof selectedSessions> | null,
) {
  if (!selection) return running.map((s) => s.profileId);
  const active = new Set(running.map(identity));
  return [...selection].filter(([, key]) => active.has(key)).map(([id]) => id);
}
