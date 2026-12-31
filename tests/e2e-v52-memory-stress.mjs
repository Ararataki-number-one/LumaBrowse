// Compare v5.1.0 with the current package, or run one extracted release
// for interleaved measurements: --single <version> <round>.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { setTimeout as sleep } from 'node:timers/promises';
import { hash, isolated, root } from './v50-fixture.mjs';
import { verifyBreakdown } from './check-memory-breakdown.mjs';

const artifacts = path.join(root, 'artifacts');
const single = process.argv[2] === '--single';
const version = single ? process.argv[3] : JSON.parse(fs.readFileSync(path.join(root, 'package.json'))).version;
assert.match(version, /^\d+\.\d+\.\d+$/);
if (single) assert.match(process.argv[4], /^[1-9]\d?$/);
const label = 'LumaBrowse-v' + version + '-Windows-x64';
const candidate = path.join(artifacts, 'release-v' + version, label);
assert(process.argv[2], 'Supply an extracted v5.1.0 Windows x64 release directory under artifacts/');
const previous = single ? candidate : path.resolve(process.argv[2]);
assert(previous.startsWith(artifacts + path.sep) && fs.realpathSync(previous) === previous);
const pinned = {
  'LumaBrowse.exe': '627c3577ab77567fdddb354efff8e03713bdc026546e42c0a5d041368af46cf1',
  'WebView2Loader.dll': '86545b66cdb0603bc26b626fb9ad610cb6e71f28d468f5ea66df23b03dda96d5',
};
const current = Object.fromEntries(fs.readFileSync(path.join(candidate, 'SHA256SUMS.txt'), 'utf8')
  .trim().split(/\r?\n/).map(line => line.split('  ').reverse()));
const round = value => Math.round(value * 100) / 100;
const mib = n => round(n / 1048576);
function quantiles(values) {
  const sorted = values.toSorted((a, b) => a - b);
  return { count: values.length, p50Ms: round(sorted[Math.ceil(sorted.length / 2) - 1]),
    p95Ms: round(sorted[Math.ceil(sorted.length * 0.95) - 1]), maxMs: round(sorted.at(-1)) };
}

function handles(pid, exe, tracked) {
  assert(tracked.has(pid));
  const probe = spawnSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command',
    '$ErrorActionPreference="Stop"; $p=Get-Process -Id ([int]$env:LUMA_TEST_PID); ' +
    'if ($p.Path -ne $env:LUMA_TEST_BINARY){throw "Wrong process"}; $p.HandleCount'],
  { encoding: 'utf8', windowsHide: true, timeout: 12000,
    env: { ...process.env, LUMA_TEST_PID: String(pid), LUMA_TEST_BINARY: exe } });
  tracked.add(probe.pid);
  assert.equal(probe.status, 0);
  const count = Number(probe.stdout);
  assert(Number.isInteger(count) && count > 0);
  return count;
}

async function ipc(page) {
  const times = await page.evaluate(async () => {
    const values = [];
    for (let i = 0; i < 21; ++i) {
      const start = performance.now();
      const data = await window.__TAURI_INTERNALS__.invoke('get_memory_telemetry');
      values.push(performance.now() - start);
      if (data.profiles.length !== 5 || !data.managerPrivateWorkingSetBytes) throw Error('Bad sample');
    }
    return values;
  });
  return quantiles(times);
}

async function run(cwd, tracked, launch, source, expected, files) {
  const dir = path.join(cwd, 'app-' + expected);
  fs.mkdirSync(dir);
  for (const file of Object.keys(pinned)) {
    const from = path.join(source, file);
    assert.equal(fs.realpathSync(from), from);
    fs.copyFileSync(from, path.join(dir, file));
    assert.equal(hash(path.join(dir, file)), files[file]);
  }
  const exe = path.join(dir, 'LumaBrowse.exe');
  const data = path.join(cwd, 'data-' + expected);
  const report = { version: expected, exeSha256: files['LumaBrowse.exe'], concurrentWindows: 5 };
  await launch(exe, expected, async ({ page, boot, cmd, api, open, cdp, until }) => {
    assert.equal(boot.prefs.browserPerformanceMode, 'eco');
    assert.equal(boot.running.length, 0);
    await sleep(5500);
    if (single && process.env.LUMA_STAGE_TRACE === '1') {
      const { entry, init, before, built } = JSON.parse(fs.readFileSync(path.join(data, 'stages.json')));
      const firstPaint = await page.evaluate(() => performance.timeOrigin +
        performance.getEntriesByName('first-paint', 'paint')[0].startTime);
      report.fromEntryUs = { init, before, built, firstPaint: Math.round(firstPaint * 1000) - entry };
    }
    const heap = await cdp.send('Runtime.getHeapUsage');
    const counters = await cdp.send('Memory.getDOMCounters');
    const resources = await page.evaluate(() =>
      performance.getEntriesByType('resource').filter(e => e.name.endsWith('.js')).map(e =>
        (new URL(e.name).pathname.split('/').at(-1) ?? '').split('-')[0]));
    const cold = await cmd('get_memory_telemetry');
    report.manager = { privateWSMiB: mib(cold.managerPrivateWorkingSetBytes),
      heapUsedMiB: mib(heap.usedSize), nodes: counters.nodes, scripts: resources.length,
      secondary: resources.filter(n => ['ProfileEditorPage','ProfileDetailDrawer','AccountsPage','ProxiesPage'].includes(n)) };
    await cmd('set_active_kernel', { family: 'chromium', kernelId: '__system__' });
    const ids = [boot.profiles[0].id];
    for (let i = 1; i < report.concurrentWindows; ++i)
      ids.push((await api('profiles', { name: 'Inventory ' + i, runtime: 'chromium' })).id);
    const begin = performance.now();
    const starts = await Promise.allSettled(ids.map(id => open(id)));
    for (const res of starts) if (res.status === 'rejected') throw res.reason;
    report.allReadyMs = Math.round(performance.now() - begin);
    await sleep(3000);
    const samples = [];
    for (let i = 0; i < 3; ++i) {
      if (i) await sleep(500);
      const sample = await api('telemetry/memory');
      assert.deepEqual(new Set(sample.profiles.map(p => p.profileId)), new Set(ids));
      assert(sample.profiles.every(p => p.privateWorkingSetBytes > 0));
      samples.push(sample.totalBrowsersPrivateWorkingSetBytes);
    }
    report.totalPrivateWSMiB = mib(samples.toSorted((a,b) => a-b)[1]);
    report.memoryIpc = await ipc(page);
    if (expected === version) {
      const initial = await api('memory/breakdown');
      const managerPid = initial.processes.find(p => p.image === 'LumaBrowse.exe').pid;
      assert(tracked.has(managerPid));
      const scope = new Set(ids);
      verifyBreakdown(initial, managerPid, scope, tracked);
      const before = handles(managerPid, exe, tracked);
      const latencies = [];
      const calls = async () => {
        const started = performance.now();
        const detail = await api('memory/breakdown');
        latencies.push(performance.now() - started);
        verifyBreakdown(detail, managerPid, scope, tracked);
      };
      for (let batch = 0; batch < 30; batch++)
        await Promise.all(Array.from({ length: 4 }, calls));
      report.detailApi = quantiles(latencies);
      const after = handles(managerPid, exe, tracked);
      report.handles = { before, after, delta: after - before };
      assert(after - before < 32, 'Unexpected retained handles after 120 snapshots');
      assert.equal(report.manager.secondary.length, 0, 'Secondary routes should be intent-only');
      // Outside the timed workload. Check both explicit refresh paths and the
      // normal close-all read below against the new session membership.
      if (single && expected === '5.7.0') {
        const fresh = await api('memory/breakdown/fresh');
        verifyBreakdown(fresh, managerPid, scope, tracked);
        for (const sample of [await api('telemetry/memory/fresh'),
          await cmd('get_memory_telemetry', { forceRefresh: true })]) {
          assert.deepEqual(new Set(sample.profiles.map(p => p.profileId)), scope);
          assert(sample.sampledAt >= fresh.snapshot.sampledAt);
        }
        report.forcedRefreshVerified = true;
      }
    }
    for (const id of ids) assert((await api('profiles/' + id + '/close', {})).closed);
    await until(async () => (await api('health')).running === 0, 10000);
    const empty = await api('telemetry/memory');
    assert.equal(empty.profiles.length, 0);
    assert.equal(empty.totalBrowsersPrivateWorkingSetBytes, 0);
  }, data);
  console.log('PASS five-window workload', JSON.stringify(report));
  return report;
}

const report = await isolated('memory-stress', async ({ cwd, tracked, launch }) => {
  if (single) return run(cwd, tracked, launch, candidate, version, current);
  const before = await run(cwd, tracked, launch, previous, '5.1.0', pinned);
  const after = await run(cwd, tracked, launch, candidate, version, current);
  return { before, after };
});
const suffix = single ? '-' + process.argv[4] : '';
fs.writeFileSync(path.join(artifacts, 'stress-v' + version + suffix + '.json'), JSON.stringify(report, null, 2) + '\n');
console.log('ALL PASS: real-binary five-window memory stress and 120 authenticated samples');
