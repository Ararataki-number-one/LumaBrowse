// Deterministic unit checks. No WebView, native process, network or disk fixtures.
import assert from 'node:assert/strict';
import { mock } from 'node:test';
import { setImmediate as drain } from 'node:timers/promises';
import { createViewerSession } from '../src/components/viewerSession.ts';
import { watchHiddenCleanup } from '../src/runtime/hiddenCleanup.ts';
import { createPreloader } from '../src/runtime/routePreloader.ts';
import { useTelemetryStore as telemetry } from '../src/store/useTelemetryStore.ts';

class NavigationTarget extends EventTarget {
  hidden = false;
  dataset = {};
  closest(selector) {
    return selector.includes('[data-preload]') ? this : null;
  }
}
globalThis.window = globalThis;
globalThis.Element = NavigationTarget;
globalThis.document = new NavigationTarget();
mock.timers.enable({ apis: ['Date', 'setTimeout'], now: 100000 });

function visibility(hidden) {
  document.hidden = hidden;
  document.dispatchEvent(new Event('visibilitychange'));
}

function checkHiddenCleanup() {
  const live = { profileId: 1, pid: 11 };
  const tabs = [{ id: 'a', url: 'about:blank' }];
  const traffic = { bytesUp: 512 };
  const row = { profileId: 1, privateBytes: 20, workingSetBytes: 15, privateWorkingSetBytes: 11, processCount: 3 };
  const store = telemetry.getState();
  store.setTabs(1, tabs);
  store.setTraffic(1, traffic);
  // Simulate late IPC replies after a close event.
  store.clearProfile(2);
  store.setTabs(2, [{ id: 'stale' }]);
  store.setTraffic(2, { bytesUp: 90 });
  store.setMemorySnapshot({
    systemUsedPercent: 61, managerPrivateBytes: 130,
    profiles: [row, { ...row, profileId: 2 }],
    totalBrowsersPrivateBytes: 40, totalBrowsersWorkingSetBytes: 30,
    totalBrowsersPrivateWorkingSetBytes: 22, totalBrowserProcesses: 6,
  });
  let calls = 0;
  const cleanup = watchHiddenCleanup(() => {
    calls++;
    telemetry.getState().pruneClosed([live]);
  });
  visibility(true);
  mock.timers.tick(14999);
  visibility(false);
  mock.timers.tick(100);
  assert.equal(calls, 0);
  cleanup.background(true);
  mock.timers.tick(10000);
  visibility(true);
  mock.timers.tick(5000);
  assert.equal(calls, 1);
  const next = telemetry.getState();
  for (const map of [next.tabsByProfileId, next.tabsCountByProfileId, next.trafficByProfileId,
    next.trafficTicksByProfileId, next.memoryByProfileId]) assert.deepEqual(Object.keys(map), ['1']);
  assert.equal(next.tabsByProfileId[1], tabs);
  assert.equal(next.trafficByProfileId[1], traffic);
  assert.equal(next.memoryByProfileId[1], row);
  assert.deepEqual(next.memorySnapshot, {
    systemUsedPercent: 61, managerPrivateBytes: 130, profiles: [row],
    totalBrowsersPrivateBytes: 20, totalBrowsersWorkingSetBytes: 15,
    totalBrowsersPrivateWorkingSetBytes: 11, totalBrowserProcesses: 3,
  });
  next.pruneClosed([live]);
  assert.equal(telemetry.getState(), next, 'An unchanged cache must not trigger subscribers');
  cleanup.background(false);
  visibility(false);
  visibility(true);
  mock.timers.setTime(Date.now() + 20000); // suspended renderer, no timer callback
  visibility(false);
  assert.equal(calls, 2);
  visibility(true);
  cleanup.dispose();
  mock.timers.tick(16000);
  assert.equal(calls, 2);
  visibility(false);
  console.log('PASS hidden timeout, resume, disposal, stale rows and live references');
}

function checkStableSamples() {
  const before = telemetry.getState();
  const { profiles } = before.memorySnapshot;
  before.setMemorySnapshot(structuredClone(before.memorySnapshot));
  before.setTabs(1, structuredClone(before.tabsByProfileId[1]));
  before.setTraffic(1, { ...before.trafficByProfileId[1] });
  before.syncFromRunning([{ profileId: 1, tabsCount: 1, bridge: { ...before.trafficByProfileId[1] } }]);
  assert.equal(telemetry.getState(), before, 'Repeated IPC samples must not notify subscribers');
  before.setMemorySnapshot({ ...structuredClone(before.memorySnapshot), sampledAt: 2 });
  const updated = telemetry.getState();
  assert.equal(updated.memorySnapshot.sampledAt, 2);
  assert.equal(updated.memorySnapshot.profiles, profiles);
  assert.equal(updated.memoryByProfileId, before.memoryByProfileId);
  updated.setTabs(1, [{ id: 'a', url: 'https://example.test' }]);
  assert.equal(telemetry.getState().tabsCountByProfileId, before.tabsCountByProfileId);
  assert.equal(telemetry.getState().tabsByProfileId[1][0].url, 'https://example.test');
  const sameTabs = telemetry.getState().tabsByProfileId;
  updated.syncFromRunning([{ profileId: 1, tabsCount: 1 }, { profileId: 2, tabsCount: 3 }]);
  assert.equal(telemetry.getState().tabsByProfileId, sameTabs);
  assert.equal(telemetry.getState().tabsCountByProfileId[2], 3);
  updated.syncFromRunning([]);
  assert.deepEqual(telemetry.getState().memorySnapshot.profiles, []);
  assert.deepEqual(telemetry.getState().trafficByProfileId, {});
  console.log('PASS stable telemetry references, new tab content and timestamp-only samples');
}

async function checkIntent() {
  const calls = [];
  const names = ['create', 'drawer', 'accounts', 'proxies', 'kernels', 'phone-sync', 'control-hub', 'canvas', 'ai-quota'];
  const queue = createPreloader(Object.fromEntries(names.map((name) => [name, async () => calls.push(name)])));
  mock.timers.tick(2100);
  mock.timers.tick(2000);
  await drain();
  assert.deepEqual(calls, [], 'An idle launch must leave secondary pages unloaded');
  for (const [key, event, name] of [
    ['nav', 'pointerover', 'kernels'], ['wbNav', 'focusin', 'canvas'], ['preload', 'pointerover', 'drawer'],
  ]) {
    document.dataset = { [key]: name };
    document.dispatchEvent(new Event(event));
    document.dispatchEvent(new Event(event));
    mock.timers.tick(50);
    await drain();
  }
  queue.dispose();
  assert.deepEqual(calls, ['kernels', 'canvas', 'drawer']);
  console.log('PASS no idle route loads, pointer and keyboard intent, deduplication');
}

async function checkViewer() {
  const events = [];
  const slow = Promise.withResolvers();
  let frame = 'prior frame';
  const paints = [];
  const scheduled = new Map();
  let seq = 0;
  window.requestAnimationFrame = (cb) => {
    scheduled.set(++seq, cb);
    return seq;
  };
  window.cancelAnimationFrame = (id) => scheduled.delete(id);
  const session = (name, id) => createViewerSession(id, {
    selected: () => true,
    clearFrame: () => { frame = ''; },
    paint: (ev, count) => paints.push([ev.dataBase64, count]),
    start: async (targetId) => {
      events.push('start-' + name);
      if (name === 'old') await slow.promise;
      return { targetId, initialFrame: name };
    },
    stop: async () => { events.push('stop-' + name); },
  });
  const old = session('old', 1);
  const opening = old.start(old.mount(), 'first', () => assert.fail('Late frame committed'));
  await drain();
  old.dispose();
  old.dispose();
  assert.equal(frame, '');
  const fresh = session('new', 1);
  const ready = fresh.start(fresh.mount(), 'current', (info) => { frame = info.initialFrame; });
  const other = session('other', 2);
  await other.start(other.mount(), 'third', () => {});
  assert.deepEqual(events, ['start-old', 'start-other']);
  slow.resolve();
  await Promise.all([opening, ready]);
  assert.deepEqual(events, ['start-old', 'start-other', 'stop-old', 'start-new']);
  assert.equal(frame, 'new');
  assert(!fresh.matches({ profileId: 1, targetId: 'first' }));
  assert(!fresh.matches({ profileId: 2, targetId: 'current' }));
  assert(fresh.matches({ profileId: 1, targetId: 'current' }));
  const push = (dataBase64, targetId = 'current') =>
    fresh.queueFrame({ profileId: 1, targetId, dataBase64 });
  push('stale', 'first');
  push('one');
  push('two');
  assert.equal(scheduled.size, 1);
  const paint = scheduled.get(seq);
  scheduled.delete(seq);
  paint();
  assert.deepEqual(paints, [['two', 2]]);
  push('pending');
  const ticket = fresh.invalidate();
  assert.equal(scheduled.size, 0);
  push('late');
  assert.equal(scheduled.size, 0);
  assert.equal(frame, '');
  fresh.restartAfterSwitch(ticket, () => assert.fail('Closed viewer restarted'));
  fresh.dispose();
  mock.timers.tick(1000);
  other.dispose();
  await drain();
  assert.deepEqual(events.slice(-2), ['stop-new', 'stop-other']);
  console.log('PASS rapid close and reopen, stale frame rejection, independent profiles, cancelled restart');
}

try {
  checkHiddenCleanup();
  checkStableSamples();
  await checkIntent();
  await checkViewer();
} finally {
  mock.timers.reset();
}
