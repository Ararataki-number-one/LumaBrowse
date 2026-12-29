// Real packaged WebView + real Chromium/Fingerprint-Chromium E2E for LumaBrowse v3.7.0:
// 1) Real-time Win32 process-tree memory monitor (system + manager + per-profile tree)
// 2) AI Headless launch (`headless`) with 0 foreground activations + CDP screenshot + Live AI Viewer screencast
// 3) Seamless mode transitions: headless -> visible -> stealth (0ms same-PID) -> visible (0ms same-PID) -> close
// 4) Local Control API (`/api/v1/telemetry/memory`, `/api/v1/profiles/:id/open`, `/mode`, `/screenshot`) + `lumactl.exe`
import { chromium } from 'playwright';
import assert from 'node:assert/strict';
import { spawn, execFileSync } from 'node:child_process';
import http from 'node:http';
import path from 'node:path';
import fs from 'node:fs';
import os from 'node:os';
import {
  startForegroundWatcher,
  invoke,
  waitForCondition,
  waitForHttp,
  getFreePort,
} from './e2e-v340-phase3-companions-cloud.mjs';

const exeArg = process.argv[2] || path.resolve('src-tauri/target/release/lumabrowse.exe');
const exe = path.resolve(exeArg);
const exeDir = path.dirname(exe);
const lumactl = path.join(exeDir, 'lumactl.exe');
assert(fs.existsSync(exe), 'Missing LumaBrowse executable: ' + exe);
assert(fs.existsSync(lumactl), 'Missing lumactl executable: ' + lumactl);

function apiRequest(port, token, method, reqPath, bodyObj) {
  return new Promise((resolve, reject) => {
    const body = bodyObj ? JSON.stringify(bodyObj) : '';
    const req = http.request(
      {
        host: '127.0.0.1',
        port,
        method,
        path: reqPath,
        headers: {
          Host: `127.0.0.1:${port}`,
          Authorization: `Bearer ${token}`,
          'Content-Type': 'application/json',
          'Content-Length': Buffer.byteLength(body),
        },
        timeout: 20000,
      },
      (res) => {
        const chunks = [];
        res.on('data', (c) => chunks.push(c));
        res.on('end', () => {
          const text = Buffer.concat(chunks).toString('utf8');
          try {
            resolve({ status: res.statusCode, json: JSON.parse(text) });
          } catch {
            resolve({ status: res.statusCode, text });
          }
        });
      }
    );
    req.on('error', reject);
    req.on('timeout', () => {
      req.destroy(new Error('timeout'));
    });
    if (body) req.write(body);
    req.end();
  });
}

// Local lightweight HTML fixture server so headless Chromium renders deterministic content offline
const fixtureServer = http.createServer((req, res) => {
  res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' });
  res.end(
    '<!doctype html><html><head><title>LumaAI Fixture</title></head>' +
      '<body style="margin:0;background:#1e3a8a;color:#fff;font:24px sans-serif;display:flex;align-items:center;justify-content:center;height:100vh;">' +
      '<h1 id="title">LumaBrowse AI Headless Live</h1></body></html>'
  );
});
await new Promise((r) => fixtureServer.listen(0, '127.0.0.1', r));
const fixturePort = fixtureServer.address().port;
const fixtureUrl = `http://127.0.0.1:${fixturePort}/`;

const watcher = startForegroundWatcher();
const tracked = new Set();
await watcher.ready;

const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-v37-'));
const cdpPort = await getFreePort();
const apiPort = await getFreePort();
const cdpUrl = `http://127.0.0.1:${cdpPort}`;
const child = spawn(exe, [], {
  cwd: exeDir,
  windowsHide: true,
  stdio: 'ignore',
  env: {
    ...process.env,
    LUMA_DATA_DIR: dir,
    LUMA_TEST_BACKGROUND: '1',
    LUMA_TEST_CDP_PORT: String(cdpPort),
  },
});
tracked.add(child.pid);

let browser, page, openedProfile;
try {
  await waitForHttp(`${cdpUrl}/json/version`, 30000);
  browser = await chromium.connectOverCDP(cdpUrl);
  page = browser.contexts()[0].pages()[0];
  await page.waitForSelector('[data-row-profile-id]', { timeout: 25000 });

  // 1. Verify Memory Monitor UI Pill & Popover (baseline before browser launch)
  const memPill = page.getByTestId('topbar-memory-pill');
  await memPill.waitFor({ state: 'visible', timeout: 10000 });
  await memPill.click();
  await page.getByTestId('memory-monitor-popover').waitFor({ state: 'visible', timeout: 10000 });
  await page.waitForFunction(
    () => {
      const el = document.querySelector('[data-testid="memory-manager-bytes"]');
      return el && el.textContent && !el.textContent.startsWith('0 B');
    },
    { timeout: 10000 }
  );
  const baseMem = await invoke(page, 'get_memory_telemetry');
  assert(baseMem.systemTotalBytes > 0, 'systemTotalBytes should be > 0');
  assert(baseMem.managerPrivateBytes > 0, 'managerPrivateBytes should be > 0');
  assert(baseMem.managerProcessCount >= 1, 'managerProcessCount should be >= 1');
  console.log(
    'PASS [1/5] Memory monitor baseline:',
    `manager=${Math.round(baseMem.managerPrivateBytes / 1048576)}MB (${baseMem.managerProcessCount}P)`,
    `systemUsed=${baseMem.systemUsedPercent}%`
  );
  await page.keyboard.press('Escape');

  // Enable Control API so we also test Control API + lumactl end-to-end
  await invoke(page, 'set_control_api_enabled', { enabled: true, port: apiPort });
  const runtimeCfg = JSON.parse(fs.readFileSync(path.join(dir, 'control_api.json'), 'utf8'));
  assert.equal(runtimeCfg.port, apiPort);
  const token = runtimeCfg.token;

  const boot = await invoke(page, 'get_bootstrap_state', { compact: false });
  const firstProfile = boot.profiles.find((p) => !p.archived && p.trashed === 0);
  assert(firstProfile, 'Expected at least 1 default profile');
  const pidId = firstProfile.id;

  // 2. Launch in AI Headless mode via Control API with fixture URL
  const openRes = await apiRequest(apiPort, token, 'POST', `/api/v1/profiles/${pidId}/open`, {
    mode: 'headless',
    urls: [fixtureUrl],
  });
  assert.equal(openRes.status, 200, JSON.stringify(openRes));
  openedProfile = pidId;
  assert.equal(openRes.json.mode, 'headless');
  assert(openRes.json.pid > 0, 'headless browser pid must be > 0');
  assert(openRes.json.cdpPort > 0, 'headless browser cdpPort must be > 0');
  tracked.add(openRes.json.pid);
  console.log(
    'PASS [2/5] AI Headless launched:',
    `profile=#${pidId} pid=${openRes.json.pid} cdp=${openRes.json.cdpPort}`
  );

  // Wait for Chromium CDP + page render + child processes
  await waitForHttp(`http://127.0.0.1:${openRes.json.cdpPort}/json/version`, 15000);
  await page.waitForTimeout(1800);

  // 3. Verify per-profile process-tree memory via Control API & lumactl
  const memApi = await apiRequest(apiPort, token, 'GET', '/api/v1/telemetry/memory');
  assert.equal(memApi.status, 200);
  const profMem = memApi.json.profiles.find((p) => p.profileId === pidId);
  assert(profMem && profMem.privateBytes > 0 && profMem.processCount >= 1, JSON.stringify(memApi.json));
  assert(memApi.json.totalBrowsersPrivateBytes >= profMem.privateBytes);

  const ctlMemRaw = execFileSync(lumactl, ['--data-dir', dir, 'memory'], {
    encoding: 'utf8',
    windowsHide: true,
  });
  const ctlMem = JSON.parse(ctlMemRaw);
  assert(ctlMem.profiles.some((p) => p.profileId === pidId && p.privateBytes > 0));
  console.log(
    'PASS [3/5] Process-tree memory verified:',
    `profile=#${pidId} private=${Math.round(profMem.privateBytes / 1048576)}MB`,
    `ws=${Math.round(profMem.workingSetBytes / 1048576)}MB procs=${profMem.processCount}`
  );

  // 4. Verify CDP one-shot screenshot API + Live AI Viewer Screencast Modal in UI
  const shotApi = await apiRequest(apiPort, token, 'GET', `/api/v1/profiles/${pidId}/screenshot`);
  assert.equal(shotApi.status, 200, JSON.stringify(shotApi));
  assert.equal(shotApi.json.format, 'jpeg');
  assert(shotApi.json.dataBase64 && shotApi.json.dataBase64.length > 500, 'JPEG base64 too small');
  const jpegBuf = Buffer.from(shotApi.json.dataBase64, 'base64');
  assert(jpegBuf[0] === 0xff && jpegBuf[1] === 0xd8, 'Invalid JPEG magic header');

  // Open Live AI Viewer by clicking row's primary action ("观察") in headless mode
  await page.getByTestId(`open-profile-btn-${pidId}`).click();
  await page.getByTestId('live-ai-viewer-modal').waitFor({ state: 'visible', timeout: 10000 });
  await page.getByTestId('viewer-screencast-img').waitFor({ state: 'visible', timeout: 12000 });
  const src = await page.getByTestId('viewer-screencast-img').getAttribute('src');
  assert(src && src.startsWith('data:image/jpeg;base64,') && src.length > 500);
  await page.getByTestId('viewer-close-btn').click();
  await page.getByTestId('live-ai-viewer-modal').waitFor({ state: 'hidden', timeout: 5000 });
  console.log(
    'PASS [4/5] CDP screenshot & Live AI Screencast viewer verified:',
    `jpegBytes=${jpegBuf.length} modalImgLen=${src.length}`
  );

  // 5. Verify Seamless Mode Transitions: headless -> visible -> stealth (0ms same PID) -> visible (0ms same PID) -> close
  const toVis = await apiRequest(apiPort, token, 'POST', `/api/v1/profiles/${pidId}/mode`, {
    mode: 'visible',
  });
  assert.equal(toVis.status, 200, JSON.stringify(toVis));
  assert.equal(toVis.json.mode, 'visible');
  assert(toVis.json.pid > 0);
  tracked.add(toVis.json.pid);
  await waitForHttp(`http://127.0.0.1:${toVis.json.cdpPort}/json/version`, 15000);
  // The browser endpoint becomes ready before the restored tab finishes navigation.
  const restoredTab = await waitForCondition(async () => {
    const response = await apiRequest(apiPort, token, 'GET', '/api/v1/tabs');
    assert.equal(response.status, 200, JSON.stringify(response));
    return response.json.tabs.find((t) => t.profileId === pidId && t.url === fixtureUrl);
  }, 15000, 150, 'original fixture tab after headless -> visible');
  assert.equal(restoredTab.url, fixtureUrl);

  // Zero-restart Visible -> Stealth (MUST keep exact same PID!)
  const toStealth = await apiRequest(apiPort, token, 'POST', `/api/v1/profiles/${pidId}/mode`, {
    mode: 'stealth',
  });
  assert.equal(toStealth.status, 200, JSON.stringify(toStealth));
  assert.equal(toStealth.json.mode, 'stealth');
  assert.equal(toStealth.json.pid, toVis.json.pid, 'Visible -> Stealth must be 0ms zero-restart (same PID)');

  // Zero-restart Stealth -> Visible (MUST keep exact same PID!)
  const backVis = await apiRequest(apiPort, token, 'POST', `/api/v1/profiles/${pidId}/mode`, {
    mode: 'visible',
  });
  assert.equal(backVis.status, 200, JSON.stringify(backVis));
  assert.equal(backVis.json.mode, 'visible');
  assert.equal(backVis.json.pid, toVis.json.pid, 'Stealth -> Visible must be 0ms zero-restart (same PID)');

  // Close cleanly via API
  const closeRes = await apiRequest(apiPort, token, 'POST', `/api/v1/profiles/${pidId}/close`);
  assert.equal(closeRes.status, 200);
  openedProfile = undefined;
  console.log(
    'PASS [5/5] Seamless mode transitions verified:',
    `headless(${openRes.json.pid}) -> visible(${toVis.json.pid}, tab preserved) <-> stealth(${toStealth.json.pid}, 0ms same PID)`
  );

} finally {
  if (page && openedProfile) await invoke(page, 'close_profile', { id: openedProfile }).catch(() => {});
  if (page) await invoke(page, 'window_close').catch(() => {});
  if (browser) await browser.close().catch(() => {});
  if (child.exitCode === null) child.kill();
  fixtureServer.close();
  await new Promise((r) => setTimeout(r, 800));
  const fg = await watcher.stopAndCount(tracked);
  try {
    fs.rmSync(dir, { force: true, recursive: true, maxRetries: 6 });
  } catch {}
  console.log('Observed foreground activations: ' + fg.count);
  assert.equal(fg.count, 0, 'Foreground activation violation detected!');
}
console.log('ALL PASS: e2e-v37-memory-headless.mjs');
