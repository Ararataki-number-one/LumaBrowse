import type { ScreencastFrameEvent, ScreencastSessionInfo } from '../api/types';

// A stop targets the profile, not a particular stream. Serialize calls across
// rapid reopenings of the same viewer without blocking other profiles.
const operations = new Map<number, Promise<void>>();
function sequence(id: number, work: () => Promise<void>) {
  const previous = operations.get(id) ?? Promise.resolve();
  const current = previous.then(work, work);
  operations.set(id, current);
  return current.finally(() => {
    if (operations.get(id) === current) operations.delete(id);
  });
}

interface ViewerCallbacks {
  selected: () => boolean;
  clearFrame: () => void;
  paint: (frame: ScreencastFrameEvent, received: number) => void;
  start: (targetId?: string) => Promise<ScreencastSessionInfo>;
  stop: () => Promise<unknown>;
}

export function createViewerSession(id: number, callbacks: ViewerCallbacks) {
  let revision = 0;
  let mounted = false;
  let started = false;
  let target = '';
  let restart: number | undefined;
  let animation: number | undefined;
  let pending: ScreencastFrameEvent | undefined;
  let received = 0;

  function current(ticket = revision) {
    return mounted && ticket === revision && callbacks.selected();
  }

  function invalidate() {
    window.clearTimeout(restart);
    if (animation !== undefined) window.cancelAnimationFrame(animation);
    animation = undefined;
    pending = undefined;
    received = 0;
    target = '';
    callbacks.clearFrame();
    return ++revision;
  }

  function matches(event: { profileId: number; targetId: string }) {
    return current() && event.profileId === id && !!target && target === event.targetId;
  }

  function paint() {
    animation = undefined;
    const frame = pending;
    pending = undefined;
    if (frame && current()) callbacks.paint(frame, received);
  }

  async function stop() {
    if (!started) return;
    started = false;
    await sequence(id, async () => {
      await callbacks.stop().catch(() => {});
    });
  }

  return {
    current,
    invalidate,
    stop,
    mount() {
      mounted = true;
      return revision;
    },
    dispose() {
      if (!mounted) return;
      mounted = false;
      invalidate();
      void stop();
    },
    matches,
    // Multiple IPC events can arrive between paints, especially after a stall.
    queueFrame(frame: ScreencastFrameEvent) {
      if (!matches(frame)) return;
      pending = frame;
      received++;
      animation ??= window.requestAnimationFrame(paint);
    },
    start(ticket: number, targetId: string | undefined, ready: (info: ScreencastSessionInfo) => void) {
      return sequence(id, async () => {
        if (!current(ticket)) return;
        started = true;
        const info = await callbacks.start(targetId);
        if (!current(ticket)) return;
        target = info.targetId;
        ready(info);
      });
    },
    restartAfterSwitch(ticket: number, run: () => void) {
      restart = window.setTimeout(() => {
        if (current(ticket)) run();
      }, 450);
    },
  };
}
