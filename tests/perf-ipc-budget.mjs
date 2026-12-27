import assert from 'node:assert/strict';
import { coordinator } from '../src/store/bootstrap/coordinator.ts';
import { share, reconcile } from '../src/store/bootstrap/reconcile.ts';
import { visibleInterval } from '../src/runtime/visibleInterval.ts';
import { createPreloader } from '../src/runtime/routePreloader.ts';
const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
let calls = 0,
  commits = [];
const slot = coordinator();
let resolve;
const wait = new Promise((done) => {
  resolve = done;
});
const read = async (valid) => {
  const id = ++calls;
  await wait;
  if (valid()) commits.push(id);
};
const first = slot(read);
await pause(0);
for (let i = 0; i < 100; i++) slot(read);
resolve();
await first;
assert.equal(calls, 2);
assert.deepEqual(commits, [2]);
const rows = Array.from({ length: 1000 }, (_, id) => ({
  id,
  modified: 1,
  config: { name: String(id) },
}));
const changed = structuredClone(rows);
changed[340].config.name = 'changed';
const reused = share(rows, changed);
assert.equal(reused.filter((p, i) => p !== rows[i]).length, 1);
const base = { profiles: rows, accounts: [], routes: [], activities: [] };
assert.equal(reconcile({ ...base, profiles: reused }, base, base).profiles, reused);
const doc = (globalThis.document = Object.assign(new EventTarget(), { hidden: true }));
globalThis.window = globalThis;
let ticks = 0;
const stopClock = visibleInterval(() => ticks++, 10);
await pause(40);
assert.equal(ticks, 0);
doc.hidden = false;
doc.dispatchEvent(new Event('visibilitychange'));
assert.equal(ticks, 1);
doc.hidden = true;
doc.dispatchEvent(new Event('visibilitychange'));
await pause(40);
assert.equal(ticks, 1);
stopClock();
let active = 0,
  peak = 0,
  attempts = 0;
const loader = async () => {
  peak = Math.max(peak, ++active);
  await pause(80);
  active--;
};
const q = createPreloader({
  first: loader,
  alias: loader,
  second: () => loader(),
  fail: async () => {
    if (++attempts === 1) throw Error('fixture');
  },
});
for (const k of ['first', 'second', 'alias', 'fail']) q.enqueue(k, 1);
await pause(60);
assert.equal(q.stats.started, 0);
doc.hidden = false;
doc.dispatchEvent(new Event('visibilitychange'));
doc.dispatchEvent(new Event('wheel'));
await pause(90);
assert.equal(q.stats.started, 0);
await pause(380);
q.enqueue('fail', 1);
await pause(150);
q.dispose();
assert.equal(peak, 2);
assert.equal(q.stats.failed, 1);
assert.equal(attempts, 2);
assert.equal(q.stats.started, 4);
console.log({ calls, commits, peak, attempts, changedRows: 1 });
