// The PowerShell entry point owns the disposable directory. Use the same real
// WebView2 IPC and foreground event hook as the packaged E2E tests.
import assert from 'node:assert/strict';
import { spawn, execFile } from 'node:child_process';
import { createHash } from 'node:crypto';
import { promisify } from 'node:util';
import { verifyBreakdown } from '../tests/check-memory-breakdown.mjs';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
import { chromium } from 'playwright';
import {
  getFreePort, invoke, startForegroundWatcher, waitForCondition,
} from '../tests/e2e-v340-phase3-companions-cloud.mjs';

const [exe, output, expectedVersion] = process.argv.slice(2);
const root = path.resolve(import.meta.dirname, '..');
const data = process.env.LUMA_DATA_DIR;
const work = fs.realpathSync(process.env.LUMA_QA_ROOT);
assert.equal(path.dirname(work), fs.realpathSync(path.join(root, 'artifacts')));
assert.match(path.basename(work), /^bench-[a-f0-9]{10}$/);
assert.equal(fs.realpathSync(exe), path.join(work, 'bin', 'LumaBrowse.exe'));
assert.equal(process.env.LUMA_KERNELS_DIR, path.join(work, 'kernels'));
assert.equal(data, path.join(work, 'data'));
assert.equal(process.env.LUMA_BACKGROUND_TEST, '1');
assert.equal(process.env.LUMA_TEST_BACKGROUND, '1');
fs.mkdirSync(data);

const loaded = new Set();
const frozen = new Set();
const liveTimers = new Set();
const fixture = http.createServer((req, res) => {
  const url = new URL(req.url, 'http://127.0.0.1');
  const key = url.searchParams.get('key');
  if (url.pathname !== '/bench') {
    if (url.pathname === '/ready') loaded.add(key);
    if (url.pathname === '/frozen') frozen.add(key);
    if (url.pathname === '/timer') liveTimers.add(key);
    req.resume();
    res.writeHead(204).end();
    return;
  }
  res.writeHead(200, { 'content-type': 'text/html; charset=utf-8', 'cache-control': 'no-store' });
  res.end(`<!doctype html><meta charset="utf-8"><title>Local inventory</title>
    <style>body{font:14px system-ui}article{display:grid;grid-template-columns:3fr 1fr 1fr;
      padding:6px;border-bottom:1px solid #ccc}canvas{display:block}</style>
    <h1>Warehouse inventory</h1><canvas width="800" height="180"></canvas><main></main>
    <script>
      const main = document.querySelector('main');
      const ctx = document.querySelector('canvas').getContext('2d');
      main.innerHTML = Array.from({length:480}, (_, i) =>
        '<article><b>Item ' + i + '</b><span>' + i % 37 + ' units</span><time>Today</time></article>'
      ).join('');
      let tick = 0;
      function draw() {
        ctx.clearRect(0,0,800,180);
        for (let n = 0; n < 100; n++) {
          ctx.fillStyle = n % 2 ? '#156b75' : '#289ead';
          ctx.fillRect(n*8,180,6,-(85 + Math.sin((tick+n)/9)*75));
        }
        main.children[tick++ % 480].lastChild.textContent = new Date().toISOString();
      }
      document.addEventListener('freeze', () => navigator.sendBeacon('/frozen' + location.search));
      // In the 3-tab trial only the retained page should run this callback.
      if (location.search !== '?key=idle')
        setTimeout(() => navigator.sendBeacon('/timer' + location.search), 20000);
      draw();
      if (location.search !== '?key=idle') setInterval(draw, 250);
      if (main.offsetHeight && ctx) fetch('/ready' + location.search);
    </script>`);
});

const MiB = 1024 * 1024;
const round = (n) => Math.round(n * 100) / 100;
const mb = (bytes) => round(bytes / MiB);
const report = {
  measuredAt: new Date().toISOString(), performanceMode: 'eco', bytesPerMB: MiB,
  exeSha256: createHash('sha256').update(fs.readFileSync(exe)).digest('hex'),
  breakdown: {},
  samples: 3, sampleIntervalMs: 500, stableDelayMs: 2000,
};
const tracked = new Set();
const active = new Set();
const watcher = startForegroundWatcher();
let manager, browser, page, port, token, base;

async function api(route, body) {
  const res = await fetch(`http://127.0.0.1:${port}/api/v1/${route}`, {
    method: body === undefined ? 'GET' : 'POST',
    headers: { Authorization: 'Bearer ' + token, 'Content-Type': 'application/json' },
    body: JSON.stringify(body), signal: AbortSignal.timeout(35000),
  });
  const result = await res.json();
  assert.equal(res.status, 200, route + ' ' + (result.error ?? res.status));
  return result;
}

function waitPage(key) {
  return waitForCondition(() => loaded.has(key), 30000, 25, 'DOM and canvas ' + key);
}

async function open(id, mode, key) {
  active.add(id);
  const start = performance.now();
  const profile = await api(`profiles/${id}/open`, { mode, urls: [base + key] });
  tracked.add(profile.pid);
  assert.equal(profile.mode, mode);
  assert(profile.pid && profile.cdpPort);
  await waitPage(key);
  return Math.round(performance.now() - start);
}

async function close(id) {
  const result = await api(`profiles/${id}/close`, {});
  assert.equal(result.closed, true);
  active.delete(id);
}

async function breakdown(stage) {
  const value = await api('memory/breakdown');
  verifyBreakdown(value, manager.pid, active, tracked);
  report.breakdown[stage] = value;
}

async function measureIdleManager(id) {
  await open(id, 'visible', 'idle');
  await page.getByTestId('topbar-running-pill').waitFor({ state: 'visible' });
  await page.waitForSelector('.luma-chain-link svg path');
  await sleep(5000);
  const ui = () => page.evaluate(() => ({
    visibility: document.visibilityState,
    running: document.querySelector('[data-testid="topbar-running-pill"]')?.textContent,
    waves: document.querySelectorAll('.luma-chain-link svg path').length,
    animations: document.getAnimations().filter(a =>
      a.playState === 'running' && a.effect?.getTiming().iterations === Infinity).length,
  }));
  const before = await ui();
  assert.equal(before.visibility, 'visible');
  assert.match(before.running, /^1\s/);
  assert(before.waves > 0);
  assert.equal(before.animations, 0, 'Unbounded manager animation');
  // Observe actual DOM writes without driving a timer in the renderer.
  const changes = await page.evaluateHandle(() => {
    let count = 0;
    const observer = new MutationObserver(entries => { count += entries.length; });
    observer.observe(document.body, { attributes: true, childList: true, characterData: true, subtree: true });
    return () => { observer.disconnect(); return count; };
  });
  const { stdout } = await promisify(execFile)(process.env.LUMA_TEST_PWSH, [
    '-NoProfile', '-NonInteractive', '-File', path.join(import.meta.dirname, 'Measure-IdleManager.ps1'),
    '-ManagerPid', String(manager.pid), '-ExePath', exe,
  ], { windowsHide: true, timeout: 120000 });
  const sample = JSON.parse(stdout);
  report.idleDomMutations = await changes.evaluate(stop => stop());
  await changes.dispose();
  assert(Number.isFinite(sample.cpuPct) && sample.cpuPct >= 0 && sample.elapsedMs >= 4000);
  assert.deepEqual(await ui(), before, 'Running window must stay visible throughout sampling');
  assert.equal((await api('health')).running, 1);
  report.idleManagerWithRunningBrowserCpuPct = sample.cpuPct;
  report.idleManager = { ...sample, ...before, settleMs: 5000, profileMode: 'visible' };
  await breakdown('oneVisibleIdle');
  // Reconcile the native process table against an independent, parent-scoped
  // Windows query without reading a command line from any other process tree.
  const managerRows = report.breakdown.oneVisibleIdle.processes.filter(p => p.profileId === null);
  assert.deepEqual(new Set(managerRows.map(p => p.pid)), new Set(sample.processes.map(p => p.pid)),
    'OS process tree and detail API disagree about manager membership');
  for (const { pid, role } of sample.processes) {
    if (['gpu', 'network', 'renderer'].includes(role))
      assert.equal(managerRows.find(row => row.pid === pid).role, role, 'OS role mismatch');
  }
  await close(id);
}

// Use the middle observation by private working set. Keep the actual sample,
// including all component measurements, so its totals remain consistent.
async function sample() {
  await sleep(active.size ? report.stableDelayMs : 5000);
  const observations = [];
  for (let i = 0; i < report.samples; i++) {
    if (i) await sleep(report.sampleIntervalMs);
    const snap = await api('telemetry/memory');
    assert(snap.managerPrivateWorkingSetBytes > 0 && snap.managerPrivateBytes > 0);
    assert.equal(snap.profiles.length, active.size);
    for (const profile of snap.profiles) {
      assert(active.has(profile.profileId) && profile.privateWorkingSetBytes > 0);
    }
    const total = snap.profiles.reduce((sum, p) => sum + p.privateWorkingSetBytes, 0);
    assert.equal(snap.totalBrowsersPrivateWorkingSetBytes, total);
    observations.push(snap);
  }
  const metric = active.size ? 'totalBrowsersPrivateWorkingSetBytes' : 'managerPrivateWorkingSetBytes';
  return observations.sort((a, b) => a[metric] - b[metric])[1];
}

async function checkCleaner(profileId) {
  assert(!active.has(profileId));
  const dir = path.join(data, 'sessions', String(profileId), 'Default');
  const cache = path.join(dir, 'Code Cache', 'seed.bin');
  const cookie = path.join(dir, 'Cookies');
  const marker = Buffer.from('synthetic-cookie-fixture');
  fs.mkdirSync(path.dirname(cache), { recursive: true });
  fs.writeFileSync(cache, Buffer.alloc(2 * MiB, 0x37));
  fs.writeFileSync(cookie, marker);
  // A junction inside the allow-list must never lead the cleaner into login data.
  const protectedDir = path.join(dir, 'Network');
  fs.mkdirSync(protectedDir);
  fs.writeFileSync(path.join(protectedDir, 'Cookies'), marker);
  const junction = path.join(dir, 'Code Cache', 'linked');
  fs.symlinkSync(protectedDir, junction, 'junction');
  try {
    const scan = await api('maintenance/cache-scan');
    const item = scan.profiles.find((p) => p.profileId === profileId);
    assert(item && !item.running);
    assert.equal(item.reclaimableBytes, 2 * MiB);
    assert.equal(item.fileCount, 1);
    const result = await api('maintenance/cache-clean', { profileId });
    assert.equal(result.profilesCleaned, 1);
    assert.equal(result.filesRemoved, 1);
    assert.equal(result.reclaimedBytes, 2 * MiB);
    assert(!fs.existsSync(cache));
    assert.deepEqual(fs.readFileSync(cookie), marker);
    assert.deepEqual(fs.readFileSync(path.join(protectedDir, 'Cookies')), marker);
    const again = await invoke(page, 'clean_browser_caches', { profileId });
    assert.equal(again.filesRemoved, 0);
    return { ...result, cookiesPreserved: true, junctionSkipped: true };
  } finally {
    if (fs.lstatSync(junction, { throwIfNoEntry: false })?.isSymbolicLink()) fs.unlinkSync(junction);
  }
}

try {
  await watcher.ready;
  await new Promise((resolve, reject) => fixture.once('error', reject).listen(0, '127.0.0.1', resolve));
  base = 'http://127.0.0.1:' + fixture.address().port + '/bench?key=';
  const cdp = await getFreePort();
  const managerUrl = 'http://127.0.0.1:' + cdp;
  const start = performance.now();
  const spawnEpochUs = Math.round((performance.timeOrigin + start) * 1000);
  manager = spawn(exe, [], {
    cwd: path.dirname(exe), windowsHide: true, stdio: 'ignore',
    env: { ...process.env, LUMA_TEST_CDP_PORT: String(cdp) },
  });
  tracked.add(manager.pid);
  await waitForCondition(async () => (await fetch(managerUrl + '/json/version')).ok, 30000, 25, 'WebView2');
  browser = await chromium.connectOverCDP(managerUrl);
  page = browser.contexts()[0].pages()[0];
  await page.waitForSelector('[data-row-profile-id]');
  // Fresh libraries default to API off. Include normal IPC opt-in in cold start.
  port = await getFreePort();
  await invoke(page, 'set_control_api_enabled', { enabled: true, port });
  const config = JSON.parse(fs.readFileSync(path.join(data, 'control_api.json'), 'utf8'));
  assert.equal(config.port, port);
  token = config.token;
  const health = await api('health');
  const readyUs = Math.round((performance.now() - start) * 1000);
  report.coldStartMs = Math.round(readyUs / 1000);
  assert(health.ok && !health.running);
  report.version = health.version;
  assert.equal(report.version, expectedVersion ?? JSON.parse(fs.readFileSync(path.join(root, 'package.json'))).version);
  const boot = await invoke(page, 'get_bootstrap_state', { compact: false });
  assert.equal(boot.prefs.browserPerformanceMode, 'eco');
  const idle = await sample();
  if (process.env.LUMA_STAGE_TRACE === '1') {
    const { entry, init, before, built } = JSON.parse(fs.readFileSync(path.join(data, 'stages.json')));
    const { origin, paint, paintTime, marks } = await page.evaluate(() => ({
      origin: performance.timeOrigin,
      paint: performance.getEntriesByName('first-paint', 'paint')[0]?.startTime,
      paintTime: performance.getEntriesByName('first-paint', 'paint')[0]?.paintTime,
      marks: Object.fromEntries(performance.getEntriesByType('mark')
        .filter(m => ['boot-send', 'boot-reply', 'table-dom', 'table-frame'].includes(m.name))
        .map(m => [m.name, m.startTime])),
    }));
    assert(Number.isFinite(paint) && Number.isFinite(marks['table-dom']));
    const epoch = entry - spawnEpochUs;
    const renderer = ms => Math.round((origin + ms) * 1000) - spawnEpochUs;
    // All offsets use spawn as zero. init overlaps before..built. A compositor
    // presentation may be reported later than the authenticated health reply.
    report.stagesUs = {
      entry: epoch, init: epoch + init, before: epoch + before, built: epoch + built,
      bootSend: renderer(marks['boot-send']), bootReply: renderer(marks['boot-reply']),
      tableDom: renderer(marks['table-dom']), firstPaint: renderer(paintTime ?? paint),
      presentation: renderer(paint), ready: readyUs,
    };
    assert(Object.values(report.stagesUs).every(Number.isFinite));
  }
  await breakdown('managerAlone');
  report.managerPrivateWorkingSetMB = mb(idle.managerPrivateWorkingSetBytes);
  report.managerPrivateMB = mb(idle.managerPrivateBytes);
  const id = boot.profiles[0].id;
  const launchMs = await open(id, 'headless', 'solo');
  report.headless = { launchMs, privateWorkingSetMB: mb((await sample()).totalBrowsersPrivateWorkingSetBytes) };
  await breakdown('oneHeadless');
  const refusal = await api('maintenance/cache-clean', { profileId: id });
  assert.equal(refusal.runningSkipped, 1);
  assert.equal(refusal.filesRemoved, 0);
  await close(id);

  const visibleMs = await open(id, 'visible', 'visible');
  report.visible = { launchMs: visibleMs, privateWorkingSetMB: mb((await sample()).totalBrowsersPrivateWorkingSetBytes) };
  for (const key of ['second', 'third']) {
    await invoke(page, 'create_profile_tab', { profileId: id, url: base + key });
    await waitPage(key);
  }
  const tabs = (await api('tabs')).tabs.filter((tab) => tab.profileId === id && tab.url.startsWith(base));
  assert.equal(tabs.length, 3);
  const before = (await sample()).totalBrowsersPrivateWorkingSetBytes;
  const keepTargetId = tabs[0].targetId;
  const freeze = await api(`profiles/${id}/tabs/freeze-inactive`, { keepTargetId });
  assert.equal(freeze.keptTargetId, keepTargetId);
  assert.equal(freeze.frozenCount, 2);
  const purge = await api('memory/optimize', { profileId: id, includeManager: false });
  assert.equal(purge.trimmedProcesses, 0);
  assert(purge.cdpPurgedTargets >= 1);
  const optimizedAt = performance.now();
  const after = (await sample()).totalBrowsersPrivateWorkingSetBytes;
  // Keep the immediate observation even when the working set initially grows.
  // Take another sample at a fixed time, independent of the direction of change.
  await sleep(Math.max(0, 30000 - report.stableDelayMs - (performance.now() - optimizedAt)));
  const later = (await sample()).totalBrowsersPrivateWorkingSetBytes;
  assert.equal(frozen.size, 2, 'Expected two separate native freeze events');
  const keptKey = new URL(tabs[0].url).searchParams.get('key');
  assert(!frozen.has(keptKey));
  const activeTimers = tabs.filter((tab) => liveTimers.has(new URL(tab.url).searchParams.get('key')));
  assert.deepEqual(activeTimers.map((tab) => tab.targetId), [keepTargetId], 'Only primary timer runs');
  report.multiTab = {
    totalTabs: tabs.length, frozenCount: freeze.frozenCount, freezeEvents: frozen.size,
    purgedTargets: purge.cdpPurgedTargets, trimmedProcesses: purge.trimmedProcesses,
    beforePrivateWorkingSetMB: mb(before), afterPrivateWorkingSetMB: mb(after),
    reclaimedMB: mb(before - after),
    after30sPrivateWorkingSetMB: mb(later), reclaimedAfter30sMB: mb(before - later),
    timersFired: activeTimers.length,
  };
  await close(id);

  const create = async (name) => (await api('profiles', { name, runtime: 'chromium' })).id;
  const ids = [id, await create('Bench B'), await create('Bench C')];
  const parallelStart = performance.now();
  const starts = await Promise.allSettled(ids.map((n, i) => open(n, 'headless', 'parallel-' + i)));
  const allReadyMs = Math.round(performance.now() - parallelStart);
  for (const result of starts) if (result.status === 'rejected') throw result.reason;
  const many = await sample();
  await breakdown('concurrentHeadless');
  assert.equal(many.profiles.length, 3);
  report.concurrentHeadless = {
    allReadyMs,
    windows: many.profiles.length,
    totalPrivateWorkingSetMB: mb(many.totalBrowsersPrivateWorkingSetBytes),
    averagePrivateWorkingSetMB: mb(many.totalBrowsersPrivateWorkingSetBytes / many.profiles.length),
    privateWorkingSetMB: many.profiles.map((p) => mb(p.privateWorkingSetBytes)),
  };
  for (const n of ids) await close(n);
  await measureIdleManager(id);
  report.cache = { ...await checkCleaner(await create('Bench Cache')), runningProtected: true };
  assert.equal((await api('health')).running, 0);
} finally {
  for (const id of active) await close(id).catch(() => {});
  if (page) await invoke(page, 'window_close').catch(() => {});
  if (browser) await browser.close().catch(() => {});
  if (manager && manager.exitCode === null) {
    await waitForCondition(() => manager.exitCode !== null, 8000, 100, 'manager exit').catch(() => {
      if (manager.exitCode === null) manager.kill();
    });
  }
  fixture.closeAllConnections();
  fixture.close();
  const events = await watcher.stopAndCount(tracked);
  report.foregroundActivations = events.count;
  console.log('Observed foreground activations: ' + events.count);
  assert.equal(events.count, 0, 'Unexpected foreground activation');
}
assert.equal(manager.exitCode, 0, 'Isolated manager must shut down cleanly');
fs.mkdirSync(path.dirname(output), { recursive: true });
fs.writeFileSync(output, JSON.stringify(report, null, 2) + '\n');
console.log('Idle manager CPU with a running profile: ' + report.idleManagerWithRunningBrowserCpuPct + '%');
assert(report.idleManagerWithRunningBrowserCpuPct < 5, 'Idle CPU regression at or above 5% of one logical core');
console.log('| Scenario (eco) | Real measurement (1 MB = 1,048,576 bytes) |');
console.log('|---|---:|');
console.log('| Cold start to authenticated API health | ' + report.coldStartMs + ' ms |');
console.log(`| Idle manager private WS / commit | ${report.managerPrivateWorkingSetMB} / ${report.managerPrivateMB} MB |`);
for (const key of ['headless', 'visible']) {
  console.log(`| 1 ${key} window, launch / private WS | ${report[key].launchMs} ms / ${report[key].privateWorkingSetMB} MB |`);
}
console.log(`| 3 tabs, 2 frozen, private WS (before / 2s / 30s) | ${report.multiTab.beforePrivateWorkingSetMB} → ${report.multiTab.afterPrivateWorkingSetMB} → ${report.multiTab.after30sPrivateWorkingSetMB} MB |`);
console.log(`| 3 headless, total / mean private WS | ${report.concurrentHeadless.totalPrivateWorkingSetMB} / ${report.concurrentHeadless.averagePrivateWorkingSetMB} MB |`);
console.log('| Protected cache cleanup | 2 MB removed, Cookies intact |');
