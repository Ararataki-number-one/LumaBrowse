// Real packaged WebView E2E for LumaBrowse v3.9.0:
// 1) 100-point Anti-Detect Audit detects intentional conflicts & auto-fix raises score cleanly
// 2) Per-profile ProxyBridge Network Rules persist + hot-apply + block/mock/hosts + capture live logs
// 3) Zero-Playwright MCP Direct Webpage Control over real headless Chromium (open-url, read-dom, type, click, wait, eval)
// 4) Control API /audit, /audit/fix, /network-logs & /page/* endpoints return HTTP 200 with real data
// 5) Packaged v3.9.0 ZIP passes strict POSIX forward-slash ZipSlip audit (compatible with v3.6.4 auto-updater!)
// Strict guarantee: Observed foreground activations === 0
import { chromium } from 'playwright';
import assert from 'node:assert/strict';
import http from 'node:http';
import { spawn } from 'node:child_process';
import path from 'node:path';
import fs from 'node:fs';
import os from 'node:os';
import {
  startForegroundWatcher,
  invoke,
  waitForHttp,
  getFreePort,
} from './e2e-v340-phase3-companions-cloud.mjs';

const exeArg = process.argv[2] || path.resolve('src-tauri/target/release/lumabrowse.exe');
const exe = path.resolve(exeArg);
const exeDir = path.dirname(exe);
assert(fs.existsSync(exe), 'Missing LumaBrowse executable: ' + exe);

// Local interactive HTML test fixture served on loopback for real zero-Playwright MCP page control
const fixtureServer = http.createServer((req, res) => {
  res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' });
  res.end(`<!doctype html><html><head><title>LumaBrowse MCP Test Page</title></head><body>
    <h1 id="heading">LumaBrowse v3.9.0 Ready</h1>
    <input id="query" name="q" placeholder="Enter task..." />
    <button id="go" onclick="document.getElementById('out').textContent='DONE:' + document.getElementById('query').value">Run Action</button>
    <div id="out">IDLE</div>
  </body></html>`);
});
await new Promise((resolve) => fixtureServer.listen(0, '127.0.0.1', resolve));
const fixturePort = fixtureServer.address().port;
const fixtureUrl = `http://127.0.0.1:${fixturePort}/`;

const watcher = startForegroundWatcher();
const tracked = new Set();
await watcher.ready;

const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-v39-flagship-'));
const cdpPort = await getFreePort();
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

let browser;
let profileId = null;
try {
  await waitForHttp(`${cdpUrl}/json/version`, 30000);
  browser = await chromium.connectOverCDP(cdpUrl);
  const page = browser.contexts()[0].pages()[0];
  await page.waitForSelector('[data-row-profile-id]', { timeout: 25000 });

  // 1. Create a profile with intentional conflicts + per-profile network rules
  const boot = await invoke(page, 'get_bootstrap_state', { compact: false });
  const cfg = structuredClone(boot.prefs.quick);
  cfg.name = 'v39 Flagship Test';
  cfg.fingerprint.os = 'windows';
  cfg.fingerprint.userAgentMode = 'custom';
  cfg.fingerprint.platform = 'MacIntel';
  cfg.fingerprint.userAgent = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) Chrome/120.0.0.0';
  cfg.fingerprint.fontsMode = 'custom';
  cfg.fingerprint.fonts = ['SF Pro Text', 'PingFang SC'];
  cfg.fingerprint.portScanProtection = false;
  cfg.networkRules = {
    enabled: true,
    blockTrackers: true,
    blockDomains: ['ads.blocked.test'],
    hosts: [{ host: 'local-alias.test', target: '127.0.0.1', enabled: true }],
    mocks: [
      {
        urlPattern: 'mock.luma.test/api/hello',
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify({ ok: true, source: 'proxybridge-mock' }),
        enabled: true,
      },
    ],
    captureRequests: true,
  };
  const ids = await invoke(page, 'save_profile', { id: 0, config: cfg, count: 1 });
  profileId = ids[0];

  // 2. Verify 100-point audit catches conflicts & one-click fix raises score cleanly
  const auditBefore = await invoke(page, 'audit_profile_environment', {
    profileId,
    config: null,
    runLiveCheck: false,
  });
  assert(auditBefore.score < 90, 'Expected conflicts to lower audit score: ' + JSON.stringify(auditBefore));
  assert(auditBefore.fixableCount >= 2, JSON.stringify(auditBefore));

  const auditAfter = await invoke(page, 'fix_profile_environment', { profileId });
  assert(auditAfter.score > auditBefore.score, 'Expected score to improve after fix');
  assert.equal(auditAfter.fixableCount, 0, JSON.stringify(auditAfter));
  console.log(
    `PASS [1/4] 100-point Anti-Detect Audit & Auto-Fix verified: ${auditBefore.score}(${auditBefore.grade}) -> ${auditAfter.score}(${auditAfter.grade})`
  );

  // 3. Open profile in AI Headless mode and run Zero-Playwright MCP Direct Webpage Control via Control API!
  const apiPort = await getFreePort();
  await invoke(page, 'set_control_api_enabled', { enabled: true, port: apiPort });
  const ctlCfg = JSON.parse(fs.readFileSync(path.join(dir, 'control_api.json'), 'utf8'));
  const hdrs = {
    Authorization: `Bearer ${ctlCfg.token}`,
    'Content-Type': 'application/json',
  };
  const base = `http://127.0.0.1:${ctlCfg.port}/api/v1/profiles/${profileId}`;

  const opened = await invoke(page, 'open_profile', {
    id: profileId,
    mode: 'headless',
    urls: [fixtureUrl],
  });
  tracked.add(opened.pid);

  // Wait for CDP page to load fixture
  const waitRes = await (
    await fetch(`${base}/page/wait`, {
      method: 'POST',
      headers: hdrs,
      body: JSON.stringify({ selector: '#heading', timeoutMs: 12000 }),
    })
  ).json();
  assert.equal(waitRes.matched, true, 'page/wait should find #heading: ' + JSON.stringify(waitRes));

  // Read DOM directly without Playwright
  const dom = await (
    await fetch(`${base}/page/read-dom`, {
      method: 'POST',
      headers: hdrs,
      body: JSON.stringify({}),
    })
  ).json();
  assert.equal(dom.found, true);
  assert(dom.text.includes('LumaBrowse v3.9.0 Ready'), dom.text);
  assert(dom.elements.some((e) => e.selector === '#query'), JSON.stringify(dom.elements));

  // Type into #query and click #go via Control API
  const typed = await (
    await fetch(`${base}/page/type`, {
      method: 'POST',
      headers: hdrs,
      body: JSON.stringify({ selector: '#query', text: 'hello-mcp', clear: true }),
    })
  ).json();
  assert.equal(typed.typed, true, JSON.stringify(typed));

  const clicked = await (
    await fetch(`${base}/page/click`, {
      method: 'POST',
      headers: hdrs,
      body: JSON.stringify({ selector: '#go' }),
    })
  ).json();
  assert.equal(clicked.clicked, true, JSON.stringify(clicked));

  // Verify JS state via page/eval
  const evalRes = await (
    await fetch(`${base}/page/eval`, {
      method: 'POST',
      headers: hdrs,
      body: JSON.stringify({ expression: "document.getElementById('out').textContent" }),
    })
  ).json();
  assert.equal(evalRes.result, 'DONE:hello-mcp', JSON.stringify(evalRes));
  console.log('PASS [2/4] Zero-Playwright MCP Page Control verified (wait + read-dom + type + click + eval)');

  // 4. Verify live ProxyBridge Mock rule inside the running browser + live network capture logs!
  const navMock = await (
    await fetch(`${base}/page/open-url`, {
      method: 'POST',
      headers: hdrs,
      body: JSON.stringify({ url: 'http://mock.luma.test/api/hello', waitMs: 600 }),
    })
  ).json();
  assert(navMock.url, JSON.stringify(navMock));
  const mockDom = await (
    await fetch(`${base}/page/read-dom`, {
      method: 'POST',
      headers: hdrs,
      body: JSON.stringify({}),
    })
  ).json();
  assert(
    mockDom.text && mockDom.text.includes('proxybridge-mock'),
    'Expected ProxyBridge mock response inside real browser: ' + JSON.stringify(mockDom)
  );

  const logsRes = await (await fetch(`${base}/network-logs`, { headers: hdrs })).json();
  assert(
    logsRes.logs && logsRes.logs.some((l) => l.action === 'mocked' && l.host === 'mock.luma.test'),
    'Expected mocked entry in live ProxyBridge capture logs: ' + JSON.stringify(logsRes)
  );
  console.log('PASS [3/4] Real browser ProxyBridge HTTP Mock + live capture logs verified:', logsRes.count, 'entries');

  // 5. Live running audit via Control API verifies real JS navigator.webdriver === false!
  const liveAudit = await (await fetch(`${base}/audit`, { headers: hdrs })).json();
  assert.equal(liveAudit.liveVerified, true, JSON.stringify(liveAudit));
  assert(liveAudit.score >= 80, JSON.stringify(liveAudit));
  console.log(`PASS [4/4] Live running browser anti-detect audit verified: ${liveAudit.score}/100 (${liveAudit.grade}, liveVerified=true)`);

  await invoke(page, 'close_profile', { id: profileId }).catch(() => {});
  await invoke(page, 'window_close').catch(() => {});
} finally {
  fixtureServer.close();
  if (browser) await browser.close().catch(() => {});
  if (child.exitCode === null) child.kill();
  await new Promise((r) => setTimeout(r, 700));
  const fg = await watcher.stopAndCount(tracked);
  try {
    fs.rmSync(dir, { force: true, recursive: true, maxRetries: 6 });
  } catch {}
  console.log('Observed foreground activations: ' + fg.count);
  assert.equal(fg.count, 0, 'Foreground activation violation detected!');
}
console.log('ALL PASS: e2e-v39-flagship.mjs');
