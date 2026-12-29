// Packaged, loopback-only privacy and regional settings regression suite.
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { once } from 'node:events';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { chromium } from 'playwright';

const root = path.resolve(import.meta.dirname, '..');
const artifacts = fs.realpathSync(path.join(root, 'artifacts'));
const { version } = JSON.parse(fs.readFileSync(path.join(root, 'package.json'), 'utf8'));
const original = fs.realpathSync(process.argv[2] || path.join(artifacts,
  `release-v${version}/LumaBrowse-v${version}-Windows-x64/LumaBrowse.exe`));
assert.equal(path.basename(original).toLowerCase(), 'lumabrowse.exe');
const release = path.join(root, 'src-tauri/target/release');
const build = path.join(release, 'build/lumabrowse');
const dirs = [path.join(release, 'deps')];
if (fs.existsSync(build)) {
  for (const hash of fs.readdirSync(build)) dirs.push(path.join(build, hash, 'out'));
}
const fixture = dirs.filter((d) => fs.existsSync(d)).flatMap((d) => fs.readdirSync(d)
  .filter((f) => /^backend_integration-[0-9a-f]+\.exe$/i.test(f))
  .map((f) => path.join(d, f)))
  .sort((a, b) => fs.statSync(b).mtimeMs - fs.statSync(a).mtimeMs)[0];
assert(fixture, 'Run the release Rust integration tests before this suite');
const html = fs.readFileSync(path.join(import.meta.dirname, 'fixtures/v45-local.html'));
const dir = fs.mkdtempSync(path.join(artifacts, 'v450-arena-'));
const data = path.join(dir, 'data');
const cwd = path.join(dir, 'bin');
Object.assign(process.env, {
  LUMA_BACKGROUND_TEST: '1', LUMA_TEST_BACKGROUND: '1', LUMA_KERNELS_DIR: data,
  LUMA_QA_ROOT: dir, LUMA_DATA_DIR: data, TMP: dir, TEMP: dir,
});
const { getFreePort, startForegroundWatcher, invoke, waitForHttp, waitForCondition } =
  await import('./e2e-v340-phase3-companions-cloud.mjs');
const watched = new Set();
const watcher = startForegroundWatcher();
const received = [];
const live = new Set();
let app, manager, page, origin;
// Both profile browsers use this server as their only upstream HTTP proxy.
// It never forwards traffic, resolves a remote address, or establishes a tunnel.
const server = http.createServer((req, res) => {
  const url = new URL(req.url, origin);
  if (url.origin !== origin || req.headers.host !== url.host || url.pathname !== '/arena') {
    res.writeHead(403).end();
    return;
  }
  const fields = new Map();
  for (let i = 0; i < req.rawHeaders.length; i += 2) {
    const key = req.rawHeaders[i].toLowerCase();
    if (['user-agent', 'accept-language', 'sec-ch-ua', 'sec-ch-ua-platform'].includes(key)) {
      fields.set(key, [...(fields.get(key) || []), req.rawHeaders[i + 1]]);
    }
  }
  received.push({ url: url.href, fields });
  const workers = url.searchParams.has('blocked') ? "'none'" : 'blob:';
  res.writeHead(200, {
    'Content-Type': 'text/html; charset=utf-8', 'Cache-Control': 'no-store',
    'Content-Security-Policy': "default-src 'none'; script-src 'unsafe-inline'; img-src data:; " +
      "frame-src 'self' about:; worker-src " + workers,
  });
  res.end(html);
});
server.on('connect', (_req, socket) => socket.end('HTTP/1.1 403 Forbidden\r\nConnection: close\r\n\r\n'));

function ctl(args, input) {
  const child = spawnSync(path.join(cwd, 'lumactl.exe'), ['--data-dir', data, ...args], {
    cwd, input, encoding: 'utf8', windowsHide: true, timeout: 35000,
  });
  watched.add(child.pid);
  assert.equal(child.status, 0, child.stderr);
  return JSON.parse(child.stdout);
}

function mcp(id) {
  const params = { name: 'align_profile_geo', arguments: { id } };
  const msg = { jsonrpc: '2.0', id: 1, method: id ? 'tools/call' : 'tools/list', params };
  const { result, error } = ctl(['mcp'], JSON.stringify(msg) + '\n');
  assert(!error, JSON.stringify(error));
  if (!id) return result.tools;
  const text = result.content[0].text;
  return result.isError ? { error: text } : JSON.parse(text);
}

try {
  await watcher.ready;
  fs.mkdirSync(cwd);
  for (const file of ['LumaBrowse.exe', 'lumactl.exe', 'WebView2Loader.dll']) {
    fs.copyFileSync(path.join(path.dirname(original), file), path.join(cwd, file));
  }
  const prep = spawnSync(fixture, ['--exact', 'cached_geo_route_roundtrip'], {
    cwd, windowsHide: true, encoding: 'utf8', timeout: 30000,
    env: { ...process.env, LUMA_ARENA_EXPORT: '1' },
  });
  watched.add(prep.pid);
  assert.equal(prep.status, 0, prep.stderr + prep.stdout);
  assert(fs.existsSync(path.join(data, 'lumabrowse.redb')));
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  origin = 'http://127.0.0.1:' + server.address().port;
  const managerPort = await getFreePort();
  const managerUrl = 'http://127.0.0.1:' + managerPort;
  app = spawn(path.join(cwd, 'LumaBrowse.exe'), [], {
    cwd, windowsHide: true, stdio: 'ignore',
    env: { ...process.env, LUMA_TEST_CDP_PORT: String(managerPort),
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--proxy-server=' + origin +
        ' --proxy-bypass-list=tauri.localhost;127.0.0.1 --disable-background-networking' },
  });
  watched.add(app.pid);
  await waitForHttp(managerUrl + '/json/version');
  manager = await chromium.connectOverCDP(managerUrl);
  page = manager.contexts()[0].pages()[0];
  page.setDefaultTimeout(15000);
  await page.waitForSelector('[data-row-profile-id]');
  await invoke(page, 'set_active_kernel', { family: 'chromium', kernelId: '__system__' });
  const boot = await invoke(page, 'get_bootstrap_state', { compact: false });
  const engine = boot.detectedEngines.find((e) => e.family === 'chromium' && e.available);
  assert(engine && !engine.isFingerprintPatched, 'System Chromium required for the CDP suite');
  assert.equal(boot.prefs.autoCheckUpdates, false);
  assert.equal(boot.prefs.kernelAutoCheckUpdates, false);
  const port = await getFreePort();
  await invoke(page, 'set_control_api_enabled', { enabled: true, port });
  const { token } = JSON.parse(fs.readFileSync(path.join(data, 'control_api.json'), 'utf8'));
  const request = async (op, body, status = 200) => {
    const response = await fetch('http://127.0.0.1:' + port + '/api/v1/' + op, {
      method: body === undefined ? 'GET' : 'POST',
      headers: { Authorization: 'Bearer ' + token, 'Content-Type': 'application/json' },
      body: JSON.stringify(body), signal: AbortSignal.timeout(20000),
    });
    const value = await response.json();
    assert.equal(response.status, status, op + ' ' + (value.error || response.status));
    if (status === 423) assert.equal(response.statusText, 'Locked');
    return value;
  };
  const api = (id, op, ...args) => request('profiles/' + id + '/' + op, ...args);
  const get = async (id) => (await invoke(page, 'list_profiles')).find((p) => p.id === id);
  assert.equal((await request('health')).version, version);
  const geo = boot.profiles[0].id;
  const before = await get(geo);
  assert(mcp().some((t) => t.name === 'align_profile_geo' && !t.annotations.readOnlyHint));
  await api(geo, 'align-geo', { probeIfMissing: 'yes' }, 400);
  const report = await api(geo, 'align-geo', {});
  assert.equal(report.source, 'cached_route');
  assert.equal(report.profileId, geo);
  assert.equal(report.countryCode, 'JP');
  assert.equal(report.exitIp, '203.0.113.42');
  assert.equal(report.timezone, 'Asia/Tokyo');
  assert.equal(report.languages[0], 'ja-JP');
  assert.equal(report.webrtcMode, 'proxy_only');
  assert.deepEqual([report.latitude, report.longitude], [35.6762, 139.6503]);
  assert(report.changedFields.includes('webrtc') && report.changedFields.includes('timezone'));
  const aligned = (await get(geo)).config.fingerprint;
  assert.deepEqual([aligned.timezoneMode, aligned.languageMode, aligned.geolocationMode],
    ['custom', 'custom', 'custom']);
  assert.deepEqual([aligned.geoLatitude, aligned.geoLongitude], [report.latitude, report.longitude]);
  assert.deepEqual(aligned.languages, report.languages);
  assert.equal(aligned.webrtc, report.webrtcMode);
  assert.equal((await api(geo, 'snapshots')).snapshots[0].id, report.snapshotId);
  assert.deepEqual(ctl(['align-geo', String(geo)]).changedFields, []);
  assert.equal(mcp(geo).snapshotId, null);
  assert.equal((await api(geo, 'snapshots')).count, 1);
  const restored = await invoke(page, 'restore_profile_snapshot', { profileId: geo, snapId: report.snapshotId });
  assert.deepEqual(restored.config.fingerprint, before.config.fingerprint);
  await page.getByTestId('inspect-profile-btn-' + geo).click();
  const audit = page.getByTestId('drawer-antidetect-audit');
  await audit.getByRole('button', { name: '按代理校准地理' }).click();
  await audit.getByText(/Asia\/Tokyo/).first().waitFor();
  await page.getByTestId('drawer-snapshots-strip').getByText('按代理校准地理前自动保护').first().waitFor();
  assert.equal((await api(geo, 'snapshots')).count, 3);
  await page.keyboard.press('Escape');
  console.log('PASS cached region, rollback, idempotency, CLI, MCP and lazy drawer');

  const create = async (name, seed, webrtc, proxy = origin) => {
    const cfg = structuredClone(boot.prefs.quick);
    Object.assign(cfg, { name, runtime: 'chromium', runtimeVersion: '', proxy, bridgeAlways: true });
    Object.assign(cfg.fingerprint, {
      enabled: true, seed, webrtc, canvas: 'noise', userAgentMode: 'auto',
      browserVersion: engine.version.split('.')[0], languageMode: 'custom', languages: ['en-US', 'en'],
      timezoneMode: 'custom', timezone: 'America/New_York', screenMode: 'custom',
      screenWidth: 1920, screenHeight: 1080,
    });
    const [id] = await invoke(page, 'save_profile', { id: 0, count: 1, config: cfg });
    return id;
  };
  const direct = await create('Direct', 17, 'disabled', '');
  assert.match((await api(direct, 'align-geo', { probeIfMissing: true }, 409)).error, /未绑定代理/);
  const a = await create('Local A', 1234567, 'proxy_only');
  const b = await create('Local B', 7654321, 'disabled');
  assert.match((await api(a, 'align-geo', {}, 409)).error, /测速/);
  assert.equal((await api(a, 'snapshots')).count, 0);
  const visit = async (id, route, action) => {
    const url = origin + route;
    const prior = received.length;
    if (action === 'open') {
      const session = await api(id, 'open', { mode: 'headless', urls: ['about:blank'] });
      live.add(id);
      watched.add(session.pid);
      assert.equal(session.mode, 'headless');
      await waitForHttp('http://127.0.0.1:' + session.cdpPort + '/json/version');
      await waitForCondition(async () =>
        (await invoke(page, 'list_profile_tabs', { profileId: id })).some((t) => t.url === 'about:blank'),
        15000, 100, 'initial tab');
    }
    if (action === 'reload') {
      await api(id, 'page/eval', {
        expression: "document.getElementById('ready').removeAttribute('id'); setTimeout(() => location.reload(), 50); return true;",
      });
    } else {
      await api(id, 'page/open-url', { url });
    }
    await waitForCondition(() => received.slice(prior).some((r) => r.url === url), 15000, 100, 'HTTP');
    const ready = await api(id, 'page/wait', { selector: '#ready', timeoutMs: 12000 });
    assert(ready.matched && ready.url === url, JSON.stringify(ready));
    const { result } = await api(id, 'page/eval', { expression: 'window.result' });
    assert(result && !result.error, result?.error);
    return result;
  };
  const first = await visit(a, '/arena', 'open');
  const headers = received.find((r) => r.url === origin + '/arena').fields;
  console.log('Loopback request', Object.fromEntries(headers), 'JS brands', first.brands);
  assert.deepEqual(headers.get('user-agent'), [first.userAgent]);
  assert.match(first.userAgent, /Windows NT .*Chrome\//);
  assert.equal(headers.get('accept-language')[0].split(',')[0], 'en-US');
  assert.deepEqual(headers.get('sec-ch-ua-platform'), [JSON.stringify(first.platform)]);
  assert.equal(first.platform, 'Windows');
  // The GREASE token is deliberately variable. Verify the actual browser
  // major independently against configuration on both surfaces.
  const major = (await get(a)).config.fingerprint.browserVersion;
  assert.equal(first.brands.find(({ brand }) => brand === 'Chromium')?.version, major);
  assert(headers.get('sec-ch-ua')[0].includes('"Chromium";v="' + major + '"'));
  assert(first.userAgent.includes('Chrome/' + major + '.'));
  assert.equal(first.language, 'en-US');
  assert.deepEqual(first.languages, ['en-US', 'en']);
  assert.deepEqual(first.defaultLocales, ['en-US', 'en-US', 'en-US']);
  assert.equal(first.explicitLocale, 'de-DE');
  assert.equal(first.timezone, 'America/New_York');
  assert.deepEqual(first.locales, ['en-US', 'en-US']);
  assert.deepEqual([first.width, first.height, first.availWidth], [1920, 1080, 1920]);
  assert(first.availHeight > 0 && first.availHeight <= first.height);
  console.log('WebRTC proxy_only', first.rtc);
  assert.equal(first.rtc.leaked, false);
  assert.equal(first.rtc.initial, 'relay');
  assert.equal(first.rtc.policy, 'relay');
  console.log('PASS loopback headers, Intl defaults and explicit locale, frame locales, screen bounds and no raw host ICE address');

  const score = await api(a, 'audit');
  assert.equal(score.liveVerified, true);
  assert.equal(score.checks.reduce((n, c) => n + c.maxScore, 0), 100);
  assert.equal(score.score, score.checks.reduce((n, c) => n + c.score, 0));
  assert(score.score >= 90, JSON.stringify(score));
  const detail = (report) => report.checks.find((c) => c.id === 'automation-stealth').detail;
  assert.doesNotMatch(detail(score), /未验证.*Worker/);
  console.log('PASS live audit ' + score.score + '/100, ' + detail(score));
  await invoke(page, 'set_profile_human_takeover', { profileId: a, active: true });
  assert.match((await api(a, 'align-geo', {}, 423)).error, /人工接管/);
  assert.match(mcp(a).error, /423/);
  await invoke(page, 'set_profile_human_takeover', { profileId: a, active: false });
  const second = await visit(a, '/arena', 'reload');
  assert.match(first.canvas, /^[0-9a-f]{64}$/);
  assert.equal(second.canvas, first.canvas);
  assert.equal(first.existing, null);
  assert.equal(second.existing, 'local');
  await visit(a, '/arena?blocked', 'navigate');
  const restricted = await api(a, 'audit');
  assert(restricted.liveVerified);
  assert.match(detail(restricted), /未验证.*Worker/);
  console.log('PASS HTTP and MCP 423, CSP-blocked Worker reported as unavailable');
  const other = await visit(b, '/arena?b', 'open');
  console.log('WebRTC disabled', other.rtc, 'canvas isolation', other.canvas !== first.canvas);
  assert.equal(other.rtc.leaked, false);
  assert.equal(other.rtc.policy, 'disabled');
  assert.equal(other.existing, null);
  assert.match(other.canvas, /^[0-9a-f]{64}$/);
  assert.notEqual(other.canvas, first.canvas);
  console.log('PASS deterministic canvas after reload, independent storage and canvas, disabled WebRTC');
} catch (err) {
  console.error(err);
  process.exitCode = 1;
} finally {
  for (const id of live) await invoke(page, 'close_profile', { id }).catch(() => {});
  if (page) await invoke(page, 'window_close').catch(() => {});
  if (manager) await manager.close().catch(() => {});
  if (app && app.exitCode === null) {
    const done = once(app, 'exit');
    await Promise.race([done, delay(2000)]);
    if (app.exitCode === null) app.kill();
    await done;
  }
  server.closeAllConnections();
  server.close();
  const fg = await watcher.stopAndCount(watched);
  console.log('Observed foreground activations: ' + fg.count);
  assert.equal(path.dirname(fs.realpathSync(dir)), artifacts);
  await delay(900);
  await fs.promises.rm(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  assert.equal(fg.count, 0, JSON.stringify(fg.matches));
}
if (!process.exitCode) console.log('ALL PASS: local privacy regression suite');
