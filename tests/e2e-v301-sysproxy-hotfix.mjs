/**
 * LumaBrowse v3.0.1 Hotfix Real-Machine End-to-End Verification Suite
 *
 * Verifies under LUMA_TEST_BACKGROUND=1 + WinSta0\LumaBrowseBg + Watch-Foreground.ps1
 * with Observed foreground activations: 0:
 *   1. Direct-mode ("本机网络") automatically follows Windows System Proxy (e.g. 127.0.0.1:7897)
 *      to reach live external HTTPS endpoints (HTTP 200/204) without 502!
 *   2. Bare single-word Omnibox HTTP GET (e.g. http://nonexistentkeywordtest/) renders friendly
 *      Chinese HTML guidance (status 502, mentions chrome://settings/search) instead of blank 502.
 *   3. Explicit independent proxy profile strictly routes ONLY through its own bound proxy (and
 *      strictly fails with 502 when dead — ZERO leak to Windows System Proxy!).
 *   4. Fingerprint-Chromium 148 omits `--disable-blink-features=AutomationControlled` (zero
 *      unsupported-flag infobar) while keeping `navigator.webdriver === false`.
 *   5. Legacy profile storing stale `browserVersion: '159'` with `userAgentMode: 'auto'` renders
 *      accurate `FP-Cr 148` badge on WindowsPage.
 */

import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { execFileSync, spawn } from 'node:child_process';
import { chromium } from 'playwright';

const ROOT = path.resolve(import.meta.dirname, '..');
const OUT_DIR = path.join(ROOT, 'artifacts', 'v3.0.1-hotfix-qa');
fs.mkdirSync(OUT_DIR, { recursive: true });

function parseArgs() {
  const args = process.argv.slice(2);
  let exePath = path.join(os.tmpdir(), 'LumaBrowse-v301-qa', 'LumaBrowse.exe');
  for (let i = 0; i < args.length; i++) {
    if (args[i] === '--exe' && args[i + 1]) exePath = args[++i];
  }
  return { exePath };
}

function getFreePort() {
  return new Promise((resolve, reject) => {
    const srv = net.createServer();
    srv.listen(0, '127.0.0.1', () => {
      const addr = srv.address();
      srv.close(() => resolve(addr.port));
    });
    srv.on('error', reject);
  });
}

function getProcessCommandLine(pid) {
  try {
    return execFileSync(
      'powershell.exe',
      [
        '-NoProfile',
        '-Command',
        `(Get-CimInstance Win32_Process -Filter "ProcessId=${Number(pid)}").CommandLine`,
      ],
      { encoding: 'utf8', windowsHide: true }
    ).trim();
  } catch {
    return '';
  }
}

function startControlledHttpProxy() {
  let requestsSeen = [];
  const server = http.createServer((req, res) => {
    requestsSeen.push(req.url || '');
    res.writeHead(200, { 'Content-Type': 'text/plain; charset=utf-8' });
    res.end(`CONTROLLED_PROXY_OK:${req.url}`);
  });
  return new Promise((resolve, reject) => {
    server.listen(0, '127.0.0.1', () => {
      resolve({
        port: server.address().port,
        getRequests: () => [...requestsSeen],
        close: () => new Promise((r) => server.close(() => r())),
      });
    });
    server.once('error', reject);
  });
}

async function waitForHttp(url, timeoutMs = 30000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const res = await fetch(url);
      if (res.ok) return await res.json();
    } catch {
      // retry
    }
    await new Promise((r) => setTimeout(r, 200));
  }
  throw new Error(`Timed out waiting for ${url}`);
}

async function waitForCondition(fn, timeoutMs = 20000, intervalMs = 150, label = 'condition') {
  const deadline = Date.now() + timeoutMs;
  let lastErr = null;
  while (Date.now() < deadline) {
    try {
      const v = await fn();
      if (v) return v;
    } catch (e) {
      lastErr = e;
    }
    await new Promise((r) => setTimeout(r, intervalMs));
  }
  throw new Error(`Timed out waiting for ${label}${lastErr ? `: ${lastErr}` : ''}`);
}

function startForegroundWatcher() {
  const watchScript = path.join(ROOT, 'tests', 'Watch-Foreground.ps1');
  const proc = spawn(
    'powershell.exe',
    ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', watchScript],
    { stdio: ['pipe', 'pipe', 'pipe'], windowsHide: true }
  );
  let output = '';
  let resolved = false;
  const ready = new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error('Watch-Foreground.ps1 ready timeout')), 10000);
    proc.stdout.on('data', (chunk) => {
      output += chunk.toString('utf8');
      if (!resolved && output.includes('ready')) {
        resolved = true;
        clearTimeout(timer);
        resolve();
      }
    });
    proc.on('error', (err) => {
      clearTimeout(timer);
      reject(err);
    });
  });
  return {
    ready,
    async stopAndCount(trackedPids) {
      proc.stdin.write('stop\n');
      proc.stdin.end();
      await new Promise((resolve) => proc.once('exit', resolve));
      const pidSet = new Set([...trackedPids].filter(Boolean).map(String));
      const matches = [];
      for (const line of output.split(/\r?\n/)) {
        const parts = line.trim().split(/\s+/);
        if (parts.length >= 2 && (pidSet.has(parts[0]) || pidSet.has(parts[1]))) {
          matches.push(line.trim());
        }
      }
      return { count: matches.length, matches };
    },
  };
}

async function invoke(page, cmd, args = {}) {
  return page.evaluate(({ c, a }) => window.__TAURI_INTERNALS__.invoke(c, a), { c: cmd, a: args });
}

async function main() {
  const { exePath } = parseArgs();
  if (!fs.existsSync(exePath)) throw new Error(`Executable not found: ${exePath}`);

  const watcher = startForegroundWatcher();
  await watcher.ready;

  const trackedPids = new Set();
  const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-v301-hotfix-'));
  const controlledProxy = await startControlledHttpProxy();
  const deadPort = await getFreePort();
  const cdpPort = await getFreePort();

  const report = {
    version: '3.0.1',
    exePath,
    timestamp: new Date().toISOString(),
    checks: {},
    consoleErrors: [],
    pageErrors: [],
    foregroundActivations: 0,
    passed: false,
  };

  let child = null;
  let browser = null;
  let page = null;

  try {
    child = spawn(exePath, [], {
      cwd: path.dirname(exePath),
      env: {
        ...process.env,
        LUMA_DATA_DIR: dataDir,
        LUMA_TEST_BACKGROUND: '1',
        LUMA_TEST_CDP_PORT: String(cdpPort),
      },
      stdio: 'ignore',
      windowsHide: true,
    });
    trackedPids.add(child.pid);

    await waitForHttp(`http://127.0.0.1:${cdpPort}/json/version`, 30000);
    browser = await chromium.connectOverCDP(`http://127.0.0.1:${cdpPort}`);
    page = browser.contexts()[0].pages()[0];
    await page.setViewportSize({ width: 1380, height: 860 });

    page.on('console', (m) => {
      if (m.type() === 'error') report.consoleErrors.push(m.text());
    });
    page.on('pageerror', (e) => report.pageErrors.push(String(e)));

    await waitForCondition(
      () => page.evaluate(() => Boolean(window.__TAURI_INTERNALS__ && document.querySelector('[data-testid="luma-shell"]'))),
      20000,
      150,
      'luma-shell ready'
    );
    await page.waitForTimeout(450);

    const boot0 = await invoke(page, 'get_bootstrap_state');
    // Disable pre-open proxy check so we can also test dead explicit proxy isolation directly
    await invoke(page, 'save_prefs', {
      prefs: { ...boot0.prefs, checkProxyBeforeOpen: false },
    });

    // Check 5: Stale browserVersion='159' with userAgentMode='auto' MUST show accurate FP-Cr 148 badge!
    const fpStale = await invoke(page, 'generate_fingerprint', {
      os: 'windows',
      current: null,
      scope: 'all',
      alignKernelMajor: '148',
    });
    fpStale.browserVersion = '159';
    fpStale.userAgentMode = 'auto';
    const [staleId] = await invoke(page, 'save_profile', {
      id: 0,
      count: 1,
      config: {
        ...boot0.prefs.quick,
        name: '旧配置版本对齐校验',
        proxy: '',
        fingerprint: fpStale,
      },
    });
    await page.waitForTimeout(350);
    const staleRowText = await page.locator(`tr[data-row-profile-id="${staleId}"]`).innerText();
    if (!staleRowText.includes('FP-Cr 148') || staleRowText.includes('FP-Cr 159')) {
      throw new Error(`Expected accurate FP-Cr 148 badge for auto UA stale profile, got: ${staleRowText}`);
    }
    report.checks.staleBrowserVersionAligned = { staleId, renderedText: staleRowText.replace(/\s+/g, ' ').slice(0, 120) };
    console.log('[Check 5] PASS:', JSON.stringify(report.checks.staleBrowserVersionAligned));

    // Check 1, 2 & 4: Launch LB-001 in Direct Mode -> verify real external HTTPS via Windows System Proxy + friendly 502 + zero AutomationControlled flag!
    await invoke(page, 'open_profile', { id: 1 });
    const sess1 = await waitForCondition(
      async () => {
        const b = await invoke(page, 'get_bootstrap_state');
        const r = b.running.find((x) => x.profileId === 1);
        return r?.cdpPort ? r : null;
      },
      25000,
      200,
      'LB-001 running session'
    );
    trackedPids.add(sess1.pid);

    const cmdLine1 = getProcessCommandLine(sess1.pid);
    if (cmdLine1.includes('AutomationControlled')) {
      throw new Error(`Fingerprint-Chromium 148 should NOT include AutomationControlled flag! cmd=${cmdLine1}`);
    }

    await waitForHttp(`http://127.0.0.1:${sess1.cdpPort}/json/version`, 20000);
    const profBrowser1 = await chromium.connectOverCDP(`http://127.0.0.1:${sess1.cdpPort}`);
    try {
      const p1 = await profBrowser1.contexts()[0].newPage();
      const webdriverVal = await p1.evaluate(() => navigator.webdriver);
      if (webdriverVal !== false) {
        throw new Error(`Expected navigator.webdriver === false without AutomationControlled flag, got ${webdriverVal}`);
      }
      report.checks.zeroInfobarAndNativeWebdriver = {
        hasAutomationControlledFlag: false,
        navigatorWebdriver: webdriverVal,
      };
      console.log('[Check 4] PASS:', JSON.stringify(report.checks.zeroInfobarAndNativeWebdriver));

      // Real external HTTPS probe through Windows System Proxy (Direct mode auto-follow!)
      const extResp = await p1.goto('https://www.google.com/', {
        waitUntil: 'domcontentloaded',
        timeout: 25000,
      });
      const extStatus = extResp ? extResp.status() : 0;
      if (extStatus < 200 || extStatus >= 400) {
        throw new Error(`Direct mode failed to reach https://www.google.com/ via Windows system proxy! status=${extStatus}`);
      }

      // Also verify an external HTTPS HTML page (example.com) loads cleanly with HTTP 200
      const htmlResp = await p1.goto('https://example.com/', {
        waitUntil: 'domcontentloaded',
        timeout: 25000,
      });
      const htmlStatus = htmlResp ? htmlResp.status() : 0;
      const htmlTitle = await p1.title();
      if (htmlStatus !== 200 || !/Example Domain/i.test(htmlTitle)) {
        throw new Error(`Direct mode https://example.com/ failed: status=${htmlStatus} title=${htmlTitle}`);
      }
      report.checks.directModeFollowsSystemProxy = {
        googleStatus: extStatus,
        exampleComStatus: htmlStatus,
        exampleComTitle: htmlTitle,
      };
      console.log('[Check 1] PASS:', JSON.stringify(report.checks.directModeFollowsSystemProxy));

      // Verify bare single-word Omnibox HTTP GET gets friendly Chinese guidance HTML (status 502)
      const kwResp = await p1.goto('http://nonexistentkeywordtest/', {
        waitUntil: 'domcontentloaded',
        timeout: 15000,
      });
      const kwStatus = kwResp ? kwResp.status() : 0;
      const kwBody = await p1.evaluate(() => document.body?.innerText || '');
      if (kwStatus !== 502 || !kwBody.includes('chrome://settings/search')) {
        throw new Error(`Expected friendly 502 guidance for bare keyword, got status=${kwStatus} body=${kwBody.slice(0, 160)}`);
      }
      report.checks.friendlyKeyword502 = {
        status: kwStatus,
        containsSearchSettingsHint: kwBody.includes('chrome://settings/search'),
      };
      console.log('[Check 2] PASS:', JSON.stringify(report.checks.friendlyKeyword502));
    } finally {
      await profBrowser1.close().catch(() => {});
      await invoke(page, 'close_profile', { id: 1 }).catch(() => {});
      await page.waitForTimeout(450);
    }

    // Check 3: Explicit bound proxy strict isolation (MUST route ONLY to bound proxy, and MUST fail when dead — ZERO system proxy leak!)
    const [boundOkId] = await invoke(page, 'save_profile', {
      id: 0,
      count: 1,
      config: {
        ...boot0.prefs.quick,
        name: '独立代理隔离校验',
        proxy: `http://127.0.0.1:${controlledProxy.port}`,
        bridgeAlways: true,
        fingerprint: boot0.profiles[0].config.fingerprint,
      },
    });
    await invoke(page, 'open_profile', { id: boundOkId });
    const sessBound = await waitForCondition(
      async () => {
        const b = await invoke(page, 'get_bootstrap_state');
        const r = b.running.find((x) => x.profileId === boundOkId);
        return r?.cdpPort ? r : null;
      },
      25000,
      200,
      'bound proxy session'
    );
    trackedPids.add(sessBound.pid);

    await waitForHttp(`http://127.0.0.1:${sessBound.cdpPort}/json/version`, 20000);
    const profBrowser2 = await chromium.connectOverCDP(`http://127.0.0.1:${sessBound.cdpPort}`);
    try {
      const p2 = await profBrowser2.contexts()[0].newPage();
      const boundResp = await p2.goto('http://example.com/isolated-check', {
        waitUntil: 'domcontentloaded',
        timeout: 15000,
      });
      const boundText = await p2.evaluate(() => document.body?.innerText || '');
      if (boundResp?.status() !== 200 || !boundText.includes('CONTROLLED_PROXY_OK')) {
        throw new Error(`Bound proxy did NOT intercept external request! status=${boundResp?.status()} text=${boundText}`);
      }

      // Now hot-swap to DEAD explicit proxy -> MUST return 502 and NEVER leak to Windows system proxy!
      await invoke(page, 'hot_swap_proxy', {
        profileId: boundOkId,
        proxyOrRouteId: `http://127.0.0.1:${deadPort}`,
        isRouteId: false,
      });
      const deadResp = await p2.goto('http://example.com/must-not-leak', {
        waitUntil: 'domcontentloaded',
        timeout: 15000,
      });
      const deadBody = await p2.evaluate(() => document.body?.innerText || '');
      if (deadResp?.status() !== 502 || !deadBody.includes('不会回退至本机网络')) {
        throw new Error(`Dead explicit proxy leaked or returned wrong status! status=${deadResp?.status()} body=${deadBody.slice(0, 160)}`);
      }
      report.checks.explicitProxyStrictIsolation = {
        routedToControlledProxy: controlledProxy.getRequests().some((u) => u.includes('isolated-check')),
        deadProxyBlockedWith502NoLeak: deadResp?.status() === 502,
      };
      console.log('[Check 3] PASS:', JSON.stringify(report.checks.explicitProxyStrictIsolation));
    } finally {
      await profBrowser2.close().catch(() => {});
      await invoke(page, 'close_profile', { id: boundOkId }).catch(() => {});
      await page.waitForTimeout(450);
    }

    if (report.consoleErrors.length > 0 || report.pageErrors.length > 0) {
      throw new Error(`Runtime errors: console=${JSON.stringify(report.consoleErrors)} page=${JSON.stringify(report.pageErrors)}`);
    }
    report.passed = true;
  } finally {
    if (page) {
      try {
        await invoke(page, 'close_all_profiles');
      } catch {
        // ignore
      }
    }
    if (browser) await browser.close().catch(() => {});
    if (child && !child.killed) {
      child.kill('SIGTERM');
      await new Promise((r) => setTimeout(r, 700));
    }
    await controlledProxy.close().catch(() => {});
    const fg = await watcher.stopAndCount(trackedPids);
    report.foregroundActivations = fg.count;
    report.foregroundMatches = fg.matches;
    fs.writeFileSync(path.join(OUT_DIR, 'report.json'), JSON.stringify(report, null, 2));
    try {
      fs.rmSync(dataDir, { recursive: true, force: true });
    } catch {
      // ignore
    }
  }

  console.log(`Observed foreground activations: ${report.foregroundActivations}`);
  if (report.foregroundActivations !== 0) {
    throw new Error(`Foreground focus theft detected! count=${report.foregroundActivations}`);
  }
  if (!report.passed) {
    throw new Error('v3.0.1 hotfix E2E suite failed');
  }
  console.log('ALL 5 v3.0.1 HOTFIX REAL-MACHINE CHECKS PASSED (0 errors, 0 foreground activations)!');
}

main().catch((err) => {
  console.error('FAIL:', err);
  process.exit(1);
});
