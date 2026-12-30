// Deterministic lifecycle tests. No native WebView, network or user data.
import assert from 'node:assert/strict';
import { mock } from 'node:test';
import { setImmediate as drain } from 'node:timers/promises';
import { observe, requestScope } from '../src/runtime/lifecycle.ts';
import { delayedPreview } from '../src/components/delayedPreview.ts';
import { inboxTarget } from '../src/components/inboxTarget.ts';
import { parseAccountBatch } from '../src/pages/accounts/parseAccountBatch.ts';
import {
  gridIdentity, selectedProfiles, selectedSessions,
} from '../src/pages/automation-hub/sessions.ts';

async function listenerOwnership() {
  const errors = [];
  const fail = (error) => errors.push(error);
  const original = console.warn;
  let rejected = 0;
  process.on('unhandledRejection', fail);
  console.warn = () => { rejected++; };
  try {
    const release = [];
    for (let n = 0; n < 32; n++) {
      const first = Promise.withResolvers();
      const other = Promise.withResolvers();
      let receive;
      const rows = [];
      const off = observe((cb) => { receive = cb; return first.promise; }, (v) => rows.push(v));
      const sibling = observe(() => other.promise, () => assert.fail('unreachable'));
      receive(n);
      other.reject(Error('partial registration'));
      await drain(); // rejection must already be handled, before disposal
      off();
      off();
      receive('stale');
      assert.deepEqual(rows, [n]);
      first.resolve(async () => {
        release.push(n);
        if (n % 2 === 0) throw Error('event bridge already closed');
      });
      await drain();
      sibling();
      assert.equal(release.length, n + 1);
    }
    assert.equal(rejected, 32);
    assert.deepEqual(errors, []);
    assert.deepEqual(release, Array.from({ length: 32 }, (_, i) => i));
  } finally {
    process.off('unhandledRejection', fail);
    console.warn = original;
  }
}

function requestOwnership() {
  const scope = requestScope();
  assert(!scope.active());
  const unmount = scope.mount();
  const stale = scope.begin();
  const newest = scope.begin();
  assert(!stale() && newest());
  scope.invalidate(); // a newer push event won
  assert(!newest());
  const final = scope.begin();
  unmount();
  const leave = scope.mount(); // StrictMode effect replay
  assert(!final());
  assert(scope.begin()());
  leave();
}

async function previewOwnership() {
  globalThis.window = globalThis;
  mock.timers.enable({ apis: ['setTimeout'] });
  try {
    let reads = 0;
    const outputs = [];
    const failures = [];
    const preview = (request) => delayedPreview(180, () => {
      reads++;
      return request.promise;
    }, (row) => outputs.push(row), (e) => failures.push(e.message));
    const cancelled = preview(Promise.withResolvers());
    mock.timers.tick(179);
    cancelled();
    mock.timers.tick(200);
    assert.equal(reads, 0);
    for (const reject of [false, true]) {
      const old = Promise.withResolvers();
      const dispose = preview(old);
      mock.timers.tick(180);
      dispose();
      const last = Promise.withResolvers();
      const stop = preview(last);
      mock.timers.tick(180);
      last.resolve('current');
      await drain();
      if (reject) old.reject(Error('stale'));
      else old.resolve('stale');
      await drain();
      stop();
    }
    const error = Promise.withResolvers();
    const done = preview(error);
    mock.timers.tick(180);
    error.reject(Error('current error'));
    await drain();
    done();
    assert.deepEqual(outputs, ['current', 'current']);
    assert.deepEqual(failures, ['current error']);
  } finally {
    mock.timers.reset();
    delete globalThis.window;
  }
}

function sessionIdentity() {
  const a = { profileId: 7, pid: 100, cdpPort: 5555, startedAt: 10, launchMode: 'headless' };
  const b = { profileId: 8, pid: 200, webdriverPort: 6666, startedAt: 20, launchMode: 'headless' };
  const selected = selectedSessions([a, b], [8, 7]);
  assert.equal(gridIdentity([a, b]), gridIdentity([b, a]));
  assert.deepEqual(selectedProfiles([a, b], selected), [8, 7]);
  assert.deepEqual(selectedProfiles([a, b], selectedSessions([a, b], [])), []);
  for (const replacement of [
    { ...a, profileId: 9 }, { ...a, pid: 101 }, { ...a, startedAt: 11 }, { ...a, cdpPort: 5566 },
  ]) {
    assert.notEqual(gridIdentity([replacement, b]), gridIdentity([a, b]));
    assert.deepEqual(selectedProfiles([replacement, b], selected), [8]);
  }
  assert.notEqual(gridIdentity([a]), gridIdentity([{ ...a, launchMode: 'visible' }]));
}

function scopedInbox() {
  const item = { scope: 'A', profileId: 7 };
  const active = { syncUuid: 'A', id: 7, syncToPhone: true, trashed: 0, archived: false };
  assert.equal(inboxTarget(item, [active]), 7);
  assert.equal(inboxTarget({ scope: 'clipboard' }, []), 0);
  assert.equal(inboxTarget(item, []), undefined);
  for (const patch of [{ id: 8 }, { syncUuid: 'B' }, { syncToPhone: false }, { trashed: 1 }, { archived: true }])
    assert.equal(inboxTarget(item, [{ ...active, ...patch }]), undefined);
}

function batchColumns() {
  const fixture = [
    '平台,网址,账号,密码,2FA密钥,绑定窗口ID,备注',
    '"Demo, A",,unit,"a,""b""",,LB-007,"note, suffix"',
    'Demo B\t\tunit\t"one\ttwo"\t\t2\ttext',
    'Demo,,unit,"unfinished,,,',
    'Demo,,unit,marker,,,one,two',
    ...['7.8', '-2', '4294967296', 'bad', '1e2'].map((id) => 'Demo,,unit,marker,,' + id + ','),
  ];
  const { valid, invalid } = parseAccountBatch(fixture.join('\r\n'));
  assert.equal(valid.length, 2);
  assert.equal(valid[0].profileId, 7);
  assert.equal(valid[0].password, 'a,"b"');
  assert.equal(valid[0].note, 'note, suffix');
  assert.equal(valid[1].password, 'one\ttwo');
  assert.equal(valid[1].profileId, 2);
  assert.equal(invalid.length, 7);
  assert.equal(invalid[0].lineNo, 4);
  assert(!JSON.stringify(invalid).includes('marker'));
}

for (const check of [
  listenerOwnership, requestOwnership, previewOwnership, sessionIdentity, scopedInbox, batchColumns,
]) {
  await check();
  console.log('PASS', check.name);
}
