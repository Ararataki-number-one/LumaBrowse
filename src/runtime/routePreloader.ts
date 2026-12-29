// Preload on intent only. Even an idle import pins module code for the life of the WebView.
type Load = () => Promise<unknown>;
export function createPreloader(routes: Record<string, Load>) {
  const pending = new Set<Load>();
  const running = new Set<Load>();
  const complete = new Set<Load>();
  let stopped = false,
    yieldUntil = 0,
    timer = 0,
    idle = 0;
  const stats = { started: 0, peak: 0, failed: 0, early: 0 };
  function schedule() {
    if (timer || idle || stopped || document.hidden || !pending.size || running.size >= 2) return;
    const delay = Math.max(0, yieldUntil - performance.now());
    timer = window.setTimeout(() => {
      timer = 0;
      if (window.requestIdleCallback)
        idle = window.requestIdleCallback(
          (deadline) => {
            idle = 0;
            if (deadline.timeRemaining() >= 5 || deadline.didTimeout) pump();
            else schedule();
          },
          { timeout: 750 }
        );
      else pump();
    }, delay || 30);
  }
  function pump() {
    if (stopped || document.hidden || !pending.size || running.size >= 2) return;
    if (performance.now() < yieldUntil) {
      schedule();
      return;
    }
    const [load] = pending;
    pending.delete(load);
    running.add(load);
    stats.started++;
    if (performance.now() < 2000) stats.early++;
    stats.peak = Math.max(stats.peak, running.size);
    const start = performance.now();
    void Promise.resolve()
      .then(load)
      .then(
        () => complete.add(load),
        () => stats.failed++
      )
      .finally(() => {
        performance.measure('luma-preload', { start });
        running.delete(load);
        schedule();
      });
    schedule();
  }
  function enqueue(key: string) {
    const load = routes[key];
    if (typeof load !== 'function' || complete.has(load) || running.has(load)) return;
    pending.add(load);
    schedule();
  }
  const input = () => {
    yieldUntil = performance.now() + 160;
  };
  const intent = (event: Event) => {
    const nav =
      event.target instanceof Element
        ? event.target.closest<HTMLElement>('[data-nav],[data-wb-nav],[data-preload]')
        : null;
    const key = nav?.dataset.nav ?? nav?.dataset.wbNav ?? nav?.dataset.preload;
    if (key) enqueue(key);
  };
  const events = ['wheel', 'scroll', 'keydown', 'pointerdown', 'input'];
  events.forEach((e) => document.addEventListener(e, input, { passive: true, capture: true }));
  document.addEventListener('pointerover', intent);
  document.addEventListener('focusin', intent);
  document.addEventListener('visibilitychange', schedule);
  return {
    stats,
    enqueue,
    dispose() {
      stopped = true;
      pending.clear();
      clearTimeout(timer);
      if (idle) window.cancelIdleCallback(idle);
      document.removeEventListener('pointerover', intent);
      document.removeEventListener('focusin', intent);
      document.removeEventListener('visibilitychange', schedule);
      events.forEach((e) => document.removeEventListener(e, input, true));
    },
  };
}
