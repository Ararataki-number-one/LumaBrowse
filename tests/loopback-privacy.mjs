// Shared isolated manager, local-only proxy and foreground monitor for both privacy suites.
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
const args = process.argv.slice(2);
const original = fs.realpathSync(args.find(a => a !== '--edge') || path.join(artifacts,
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

// A launcher can return a PID, immediately start a second browser, and exit.
// Checking only the debug port would miss the lost profile and leaked browser.
async function browserPid(url) {
  const ws = new WebSocket(url);
  try {
    return await new Promise((resolve, reject) => {
      const timeout = setTimeout(() => reject(Error('Browser PID query timed out')), 5000);
      ws.onopen = () => ws.send(JSON.stringify({ id: 1, method: 'SystemInfo.getProcessInfo' }));
      ws.onmessage = event => {
        const message = JSON.parse(event.data);
        if (message.id !== 1) return;
        clearTimeout(timeout);
        const roots = message.result?.processInfo?.filter(p => p.type === 'browser');
        if (roots?.length === 1 && roots[0].id > 0) resolve(roots[0].id);
        else reject(Error('Missing or ambiguous browser process'));
      };
      ws.onclose = ws.onerror = () => { clearTimeout(timeout); reject(Error('Browser PID query disconnected')); };
    });
  } finally {
    ws.close();
  }
}

export async function withPrivacySession(prefix, serve, run) {
  const dir = fs.mkdtempSync(path.join(artifacts, prefix));
  const seedDir = fs.mkdtempSync(path.join(dir, 'v450-fixture-'));
  const data = path.join(seedDir, 'data');
  const cwd = path.join(dir, 'bin');
  Object.assign(process.env, {
    LUMA_BACKGROUND_TEST: '1', LUMA_TEST_BACKGROUND: '1', LUMA_KERNELS_DIR: data,
    LUMA_QA_ROOT: dir, LUMA_DATA_DIR: data, TMP: dir, TEMP: dir,
  });
  const { getFreePort, startForegroundWatcher, invoke, waitForHttp, waitForCondition } =
    await import('./e2e-v340-phase3-companions-cloud.mjs');
  const watched = new Set();
  const watcher = startForegroundWatcher();
  const live = new Map();
  let app, manager, page, origin;
  // Both profile browsers use this server as their only upstream HTTP proxy.
  // It never forwards traffic, resolves a remote address, or establishes a tunnel.
  const server = http.createServer((req, res) => {
    let url;
    try { url = new URL(req.url, origin); } catch { return res.writeHead(400).end(); }
    if (url.origin !== origin || req.headers.host !== url.host) return res.writeHead(403).end();
    serve(req, res, url);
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

  try {
    await watcher.ready;
    fs.mkdirSync(cwd);
    for (const file of ['LumaBrowse.exe', 'lumactl.exe', 'WebView2Loader.dll']) {
      fs.copyFileSync(path.join(path.dirname(original), file), path.join(cwd, file));
    }
    const prep = spawnSync(fixture, ['--exact', 'cached_geo_route_roundtrip'], {
      cwd, windowsHide: true, encoding: 'utf8', timeout: 30000,
      env: { ...process.env, LUMA_ARENA_EXPORT: '1', TMP: seedDir, TEMP: seedDir },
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
    if (args.includes('--edge')) {
      const edge = [process.env['ProgramFiles(x86)'], process.env.ProgramFiles].filter(Boolean)
        .map(dir => path.join(dir, 'Microsoft/Edge/Application/msedge.exe')).find(fs.existsSync);
      assert(edge, 'Microsoft Edge required with --edge');
      await invoke(page, 'set_custom_engine_path', { family: 'chromium', path: edge });
    }
    const boot = await invoke(page, 'get_bootstrap_state', { compact: false });
    assert(boot.backgroundTestMode && fs.realpathSync(boot.dataDir) === fs.realpathSync(data));
    const engine = boot.detectedEngines.find((e) => e.family === 'chromium' && e.available);
    assert(engine && !engine.isFingerprintPatched, 'System Chromium required for the CDP suite');
    if (args.includes('--edge')) assert.equal(engine.detectedName, 'Microsoft Edge');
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
    const open = async (id, urls) => {
      const session = await api(id, 'open', { mode: 'headless', urls });
      live.set(id, session);
      watched.add(session.pid);
      assert.equal(session.mode, 'headless');
      const info = await waitForHttp('http://127.0.0.1:' + session.cdpPort + '/json/version');
      assert(info.webSocketDebuggerUrl.startsWith('ws://127.0.0.1:' + session.cdpPort + '/devtools/browser/'));
      session.ws = info.webSocketDebuggerUrl;
      const actualPid = await browserPid(session.ws);
      watched.add(actualPid);
      assert.equal(actualPid, session.pid, 'The launcher exited and handed off to another browser');
      const current = await invoke(page, 'get_bootstrap_state', { compact: false });
      assert(current.running.some(s => s.profileId === id && s.pid === actualPid && s.cdpPort === session.cdpPort));
      return session;
    };
    await run({ page, invoke, origin, boot, engine, api, get, ctl, open, waitForCondition });
  } catch (error) {
    if (page && live.size) {
      const state = await invoke(page, 'get_bootstrap_state', { compact: false }).catch(() => null);
      console.error('Test processes', app?.pid, [...live.values()].map(s => s.pid),
        'running', state?.running.map(s => [s.pid, s.launchMs, s.tabsCount]));
      for (const s of live.values()) {
        const list = await fetch('http://127.0.0.1:' + s.cdpPort + '/json/list', { signal: AbortSignal.timeout(1000) })
          .then(r => r.json()).catch(() => []);
        console.error('Profile targets', s.pid, list.map(t => [t.type, t.url?.startsWith(origin) ? 'fixture' : t.url?.split(':')[0]]));
      }
    }
    throw error;
  } finally {
    for (const [id, session] of live) {
      await invoke(page, 'close_profile', { id }).catch(() => {});
      if (!session.ws) continue;
      const info = await fetch('http://127.0.0.1:' + session.cdpPort + '/json/version', { signal: AbortSignal.timeout(800) })
        .then(r => r.json()).catch(() => null);
      if (info?.webSocketDebuggerUrl === session.ws) {
        // Only the exact ephemeral browser created above, even if a launcher
        // handed off to a replacement process. Never close by image name.
        const ws = new WebSocket(session.ws);
        await new Promise(resolve => {
          const timer = setTimeout(() => { ws.close(); resolve(); }, 2500);
          ws.onopen = () => ws.send(JSON.stringify({ id: 1, method: 'Browser.close' }));
          ws.onclose = ws.onerror = () => { clearTimeout(timer); resolve(); };
        });
        console.error('Unexpected browser still live after manager close', session.pid);
        process.exitCode = 1;
      }
    }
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
    process.env.TMP = process.env.TEMP = artifacts;
    await delay(900);
    await fs.promises.rm(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
    assert.equal(fg.count, 0, JSON.stringify(fg.matches));
  }
}
