// Self-triggered state-changed echo suppression queue: prevents redundant full get_bootstrap_state
// reloads after in-place optimistic UI patches while preserving instant sync for external API/CLI mutations.
const pendingSelfReasons = new Map<string, { count: number; expiresAt: number }>();

export function markSelfMutation(reason: string, ttlMs = 3500) {
  const now = Date.now();
  const cur = pendingSelfReasons.get(reason);
  const activeCount = cur && cur.expiresAt > now ? cur.count : 0;
  pendingSelfReasons.set(reason, { count: activeCount + 1, expiresAt: now + ttlMs });
}

export function consumeSelfMutation(reason: string): boolean {
  const pending = pendingSelfReasons.get(reason);
  if (!pending) return false;
  const valid = pending.expiresAt > Date.now();
  if (!valid || --pending.count === 0) pendingSelfReasons.delete(reason);
  return valid;
}

export function bumpRollbackCounter() {
  if (typeof window !== 'undefined' && window.__LUMA_PERF__) {
    window.__LUMA_PERF__.optimisticRollbacks += 1;
  }
}
