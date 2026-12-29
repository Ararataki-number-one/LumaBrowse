// Packaged desktop only. All navigation uses the loopback fixture. A successful
// report requires all 50 rounds in one manager process and a clean shutdown.
import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import { createHash, randomBytes } from 'node:crypto';
import { once } from 'node:events';
import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import path from 'node:path';
import { createInterface } from 'node:readline';
import { setTimeout as delay } from 'node:timers/promises';
import { promisify } from 'node:util';
import { chromium } from 'playwright';

const root = path.resolve(import.meta.dirname, '..');
const artifacts = fs.realpathSync(path.join(root, 'artifacts'));
const { version } = JSON.parse(fs.readFileSync(path.join(root, 'package.json'), 'utf8'));
const source = fs.realpathSync(process.argv[2] || path.join(artifacts,
  `release-v${version}/LumaBrowse-v${version}-Windows-x64/LumaBrowse.exe`));
assert.equal(path.basename(source).toLowerCase(), 'lumabrowse.exe');
const scratch = fs.mkdtempSync(path.join(artifacts, 'v470-soak-'));
const cwd = path.join(scratch, 'bin');
const data = path.join(scratch, 'data');
const binary = path.join(cwd, 'LumaBrowse.exe');
const reportPath = path.join(artifacts, `chaos-v${version}.json`);
Object.assign(process.env, {
  LUMA_TEST_BACKGROUND: '1', LUMA_BACKGROUND_TEST: '1', LUMA_DATA_DIR: data,
  LUMA_KERNELS_DIR: data, LUMA_QA_ROOT: scratch, TEMP: scratch, TMP: scratch,
});
const { getFreePort, invoke, waitForHttp, waitForCondition, startForegroundWatcher } =
  await import('./e2e-v340-phase3-companions-cloud.mjs');

const report = {
  version, startedAt: new Date().toISOString(), passed: false,
  binarySha256: createHash('sha256').update(fs.readFileSync(source)).digest('hex'),
  seed: randomBytes(4).readUInt32LE() || 1, rounds: [], integrity: [],
};
let rng = report.seed;
function random(n) {
  rng ^= rng << 13;
  rng ^= rng >>> 17;
  rng ^= rng << 5;
  return (rng >>> 0) % n;
}
const elapsed = (start) => Math.ceil(performance.now() - start);
function checkpoint() {
  const temp = path.join(scratch, 'progress.json');
  fs.writeFileSync(temp, JSON.stringify(report, null, 2) + '\n');
  fs.renameSync(temp, reportPath);
}
const watcher = startForegroundWatcher();
const tracked = new Set(), ports = new Set(), roots = new Set();
let app, page, manager, monitor, lines, control, token;
const profiles = [];
const fixture = http.createServer((req, res) => {
  res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8', 'Cache-Control': 'no-store' });
  res.end('<!doctype html><title>Chaos</title><button onclick="this.textContent=\'Clicked\'">Run</button>');
});

async function nextLine() {
  const timer = AbortSignal.timeout(15000);
  const { value, done } = await Promise.race([
    lines.next(), once(timer, 'abort').then(() => { throw Error('Process monitor timeout'); }),
  ]);
  assert(!done, 'Process monitor stopped');
  return value;
}
async function sample(victim) {
  monitor.stdin.write(JSON.stringify({
    roots: [...roots], kill: victim?.pid || 0, profile: victim?.profileId || 0,
  }) + '\n');
  const reading = JSON.parse(await nextLine());
  assert.equal(reading.pinned, victim?.pid || 0);
  for (const id of reading.children) tracked.add(id);
  return reading;
}
async function listening(port) {
  return new Promise((resolve, reject) => {
    const socket = net.createConnection({ host: '127.0.0.1', port });
    socket.setTimeout(1500);
    socket.on('connect', () => { socket.destroy(); resolve(true); });
    socket.on('timeout', () => { socket.destroy(); reject(Error('Indeterminate socket state')); });
    socket.on('error', (e) => e.code === 'ECONNREFUSED' ? resolve(false) : reject(e));
  });
}
async function checkClosed(list) {
  const unique = Array.from(new Set(list));
  const open = [];
  for (let i = 0; i < unique.length; i += 16) {
    await Promise.all(unique.slice(i, i + 16).map(async p => {
      if (await listening(p)) open.push(p);
    }));
  }
  assert.deepEqual(open, [], 'Orphaned ProxyBridge listeners');
}
async function api(route, body, expected = 200) {
  const res = await fetch(control + route, {
    method: body === undefined ? 'GET' : 'POST',
    headers: { Authorization: 'Bearer ' + token, 'Content-Type': 'application/json' },
    body: JSON.stringify(body), signal: AbortSignal.timeout(20000),
  });
  const value = await res.json();
  assert.equal(res.status, expected, route + ' returned ' + res.status);
  if (expected === 423) {
    assert.equal(res.statusText, 'Locked');
    assert.match(value.error, /人工接管/);
  }
  return value;
}
const profile = (id, op, ...args) => api('profiles/' + id + '/' + op, ...args);

async function integrity(round) {
  const { healthy, redbOk, dpapiChecked, dpapiHealthy, dpapiCorrupted } = await api('system/integrity');
  report.integrity.push({ round, healthy, redbOk, dpapiChecked, dpapiHealthy, dpapiCorrupted });
  assert(healthy && redbOk && dpapiChecked > 0);
  assert.equal(dpapiHealthy, dpapiChecked);
  assert.equal(dpapiCorrupted, 0);
}
async function ready(session, url, mode, row) {
  const { profileId, pid, bridgePort, cdpPort } = session;
  assert(profiles.includes(profileId) && pid > 0 && cdpPort && bridgePort);
  assert.equal(session.mode, mode);
  roots.add(pid);
  tracked.add(pid);
  ports.add(bridgePort);
  row.sessions.push({ profileId, pid, mode, bridgePort, cdpPort });
  assert(await listening(bridgePort), 'Bridge was not listening');
  await waitForHttp('http://127.0.0.1:' + cdpPort + '/json/version', 12000);
  const snapshot = await waitForCondition(async () => {
    const s = await profile(profileId, 'page/snapshot', {});
    return s.url === url && s.elements?.[0]?.ref && s;
  }, 12000, 75, 'live tab URL and ref');
  assert.equal(snapshot.title, 'Chaos');
  return { ...session, url, ref: snapshot.elements[0].ref };
}
async function round(n) {
  const start = performance.now();
  const ids = [...profiles];
  for (let i = ids.length - 1; i; i--) {
    const j = random(i + 1);
    [ids[i], ids[j]] = [ids[j], ids[i]];
  }
  const modes = random(2) ? ['stealth', 'headless'] : ['headless', 'stealth'];
  if (random(2)) modes.push(modes[random(2)]);
  const row = { round: n, concurrent: modes.length, sessions: [] };
  const live = await Promise.all(modes.map(async (mode, i) => {
    const id = ids[i], url = 'http://127.0.0.1:' + fixture.address().port + '/round/' + n + '/' + id;
    const session = await ready(await profile(id, 'open', { mode, urls: [url] }), url, mode, row);
    const idle = await profile(id, 'page/wait-idle', { quietMs: 150 });
    assert(idle.idle && idle.url === url);
    assert((await profile(id, 'page/click', { ref: session.ref })).clicked);
    assert((await profile(id, 'page/snapshot', {})).excerpt.includes('Clicked'));
    return session;
  }));
  assert.equal(new Set(live.map(s => s.pid)).size, live.length);
  assert.equal((await api('health')).running, live.length);
  await sample();
  row.refClicks = live.length;
  const id = live[random(live.length)].profileId;
  const takeover = active => invoke(page, 'set_profile_human_takeover', { profileId: id, active });
  assert((await takeover(true)).humanTakeover);
  await profile(id, 'page/click', { ref: 'e1' }, 423);
  assert(!(await takeover(false)).humanTakeover);
  assert((await profile(id, 'page/click', { ref: 'e1' })).clicked);
  row.lockStatus = 423;
  const index = random(live.length);
  const change = live[index];
  const mode = change.mode === 'headless' ? 'stealth' : 'headless';
  live[index] = await ready(await profile(change.profileId, 'mode', { mode }), change.url, mode, row);
  assert.notEqual(live[index].pid, change.pid);
  row.transition = change.mode + ' -> ' + mode;
  const h = (index + 1) % live.length;
  const sleep = live[h];
  const saved = await profile(sleep.profileId, 'hibernate', { reason: 'chaos' });
  assert(saved.urls.includes(sleep.url));
  await checkClosed([sleep.bridgePort]);
  const wake = await profile(sleep.profileId, 'wake', {});
  live[h] = await ready(wake, sleep.url, sleep.mode, row);
  row.restored = live[h].url;
  const victim = live[random(live.length)];
  row.killedPid = victim.pid;
  await sample(victim);
  const killStart = performance.now();
  const command = promisify(execFile)('taskkill.exe', ['/F', '/PID', String(victim.pid)],
    { windowsHide: true, timeout: 10000 }).then(() => { row.taskkillMs = elapsed(killStart); });
  // Windows may spend seconds starting taskkill. Use the pinned browser's
  // kernel exit timestamp, including observer and HTTP latency in the bound.
  monitor.stdin.write('exited\n');
  const [, exitTime] = await Promise.all([command, nextLine().then(Number)]);
  assert(Number.isSafeInteger(exitTime) && exitTime > 0);
  await waitForCondition(async () => {
    if ((await api('health')).running !== live.length - 1) return false;
    return !(await listening(victim.bridgePort));
  }, 1000, 10, 'watcher removal and bridge shutdown');
  await profile(victim.profileId, 'cdp', undefined, 404);
  await profile(victim.profileId, 'ai-activity', undefined, 404);
  row.watcherMs = Date.now() - exitTime;
  row.killToCleanupMs = elapsed(killStart);
  assert(row.watcherMs >= 0 && row.watcherMs < 1000, 'Watcher took ' + row.watcherMs + ' ms');
  const again = await profile(victim.profileId, 'open', { mode: victim.mode, urls: [victim.url] });
  assert.notEqual(again.pid, victim.pid);
  await ready(again, victim.url, victim.mode, row);
  row.relaunchedPid = again.pid;
  assert.equal((await api('health')).running, live.length);
  await Promise.all(live.map(s => profile(s.profileId, 'close', {})));
  assert.equal((await api('health')).running, 0);
  assert.deepEqual(await api('ai-activity'), []);
  await checkClosed(row.sessions.map(s => s.bridgePort));
  if (n % 5 === 0) {
    await integrity(n);
    await delay(800);
    row.handles = (await sample()).handles;
    assert(row.handles > 0);
  }
  row.durationMs = elapsed(start);
  report.rounds.push(row);
  checkpoint();
  console.log('Round ' + n + '/50, ' + live.length + ' profiles, watcher ' + row.watcherMs +
    ' ms, ' + row.durationMs + ' ms total' + (row.handles ? ', handles ' + row.handles : ''));
}

try {
  await watcher.ready;
  fs.mkdirSync(cwd);
  for (const file of ['LumaBrowse.exe', 'WebView2Loader.dll', 'lumactl.exe'])
    fs.copyFileSync(path.join(path.dirname(source), file), path.join(cwd, file));
  fixture.listen(0, '127.0.0.1');
  await once(fixture, 'listening');
  const managerPort = await getFreePort();
  const managerUrl = 'http://127.0.0.1:' + managerPort;
  app = spawn(binary, [], { cwd, windowsHide: true, stdio: 'ignore',
    env: { ...process.env, LUMA_TEST_CDP_PORT: String(managerPort) } });
  tracked.add(app.pid);
  monitor = spawn('powershell.exe', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File',
    path.join(import.meta.dirname, 'Watch-Chaos.ps1')], {
    windowsHide: true, stdio: ['pipe', 'pipe', 'inherit'],
    env: { ...process.env, LUMA_MANAGER_PID: String(app.pid), LUMA_TEST_BINARY: binary },
  });
  lines = createInterface({ input: monitor.stdout })[Symbol.asyncIterator]();
  assert.equal(await nextLine(), 'ready');
  await waitForHttp(managerUrl + '/json/version');
  manager = await chromium.connectOverCDP(managerUrl);
  page = manager.contexts()[0].pages()[0];
  await page.waitForSelector('[data-row-profile-id]');
  await invoke(page, 'set_active_kernel', { family: 'chromium', kernelId: '__system__' });
  const boot = await invoke(page, 'get_bootstrap_state', { compact: false });
  assert.equal(boot.version, report.version);
  assert(boot.backgroundTestMode && path.resolve(boot.dataDir) === data);
  for (let i = 1; i <= 3; i++) {
    const config = { ...boot.prefs.quick, name: 'Soak ' + i, runtime: 'chromium',
      runtimeVersion: '', bridgeAlways: true, proxy: '', pages: [] };
    const [id] = await invoke(page, 'save_profile', { id: 0, count: 1, config });
    profiles.push(id);
  }
  const port = await getFreePort();
  await invoke(page, 'set_control_api_enabled', { enabled: true, port });
  token = JSON.parse(fs.readFileSync(path.join(data, 'control_api.json'), 'utf8')).token;
  control = 'http://127.0.0.1:' + port + '/api/v1/';
  assert.equal((await api('health')).version, report.version);
  await integrity(0);
  for (let n = 1; n <= 50; n++) await round(n);
  const readings = report.rounds.map(r => r.watcherMs).sort((a,b) => a - b);
  report.watcherMs = { max: readings.at(-1), p95: readings[47], median: readings[24] };
  report.timing = 'Windows browser ExitTime through session removal, bridge closure and both stale-state checks';
  report.totals = {
    rounds: report.rounds.length,
    launches: report.rounds.reduce((n, r) => n + r.sessions.length, 0),
    refClicks: report.rounds.reduce((n, r) => n + r.refClicks + 1, 0),
    forcedExits: report.rounds.filter(r => r.killedPid && r.relaunchedPid).length,
    locked: report.rounds.filter(r => r.lockStatus === 423).length,
    restored: report.rounds.filter(r => r.restored).length,
    integrityErrors: report.integrity.filter(r => !r.redbOk || r.dpapiCorrupted).length,
  };
  assert.equal(new Set(report.rounds.map(r => r.transition)).size, 2);
  const baseline = report.rounds[4].handles, final = report.rounds[49].handles;
  report.handles = { round5: baseline, round50: final, delta: final - baseline };
  assert(report.handles.delta <= 250, 'Unbounded handle growth');
  await sample();
  const exited = once(app, 'exit');
  await invoke(page, 'window_close').catch(() => {});
  const [code] = await Promise.race([exited, delay(12000, [], { ref: false })]);
  assert.equal(code, 0, 'Manager did not shut down cleanly');
  const last = await waitForCondition(async () => {
    const status = await sample();
    return !status.children.length && status;
  }, 12000, 300, 'zero surviving descendants');
  report.remainingChildren = last.children;
  report.observedPids = tracked.size;
  await checkClosed(ports);
  report.distinctBridgePorts = ports.size;
  report.orphanBridgePorts = [];
  report.completed = true;
} finally {
  if (app?.exitCode === null && app.signalCode === null) {
    if (page && !page.isClosed()) {
      await invoke(page, 'close_all_profiles').catch(() => {});
      await invoke(page, 'window_close').catch(() => {});
    }
    await delay(600);
    if (app.exitCode === null && app.signalCode === null) app.kill();
  }
  await manager?.close().catch(() => {});
  if (monitor && monitor.exitCode === null) {
    monitor.stdin.end('stop\n');
    await once(monitor, 'exit');
  }
  fixture.closeAllConnections();
  fixture.close();
  const fg = await watcher.stopAndCount(tracked);
  console.log('Observed foreground activations: ' + fg.count);
  report.foregroundActivations = fg.count;
  report.finishedAt = new Date().toISOString();
  report.passed = !!report.completed && fg.count === 0;
  checkpoint();
  assert.equal(path.dirname(fs.realpathSync(scratch)), artifacts);
  fs.rmSync(scratch, { recursive: true, force: true, maxRetries: 12, retryDelay: 250 });
  assert.equal(fg.count, 0);
}
console.log('PASS 50 rounds', report.watcherMs, report.handles);
