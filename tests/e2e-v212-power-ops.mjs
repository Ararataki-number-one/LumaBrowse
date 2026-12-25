import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { chromium } from 'playwright';

const ROOT = path.resolve(import.meta.dirname, '..');
const OUT_DIR = path.join(ROOT, 'artifacts', 'v2.12.0-qa');
fs.mkdirSync(OUT_DIR, { recursive: true });

function parseArgs() {
  const args = process.argv.slice(2);
  let exePath = path.join(os.tmpdir(), 'LumaBrowse-v212-qa', 'LumaBrowse.exe');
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

async function startFixtureServer() {
  const server = http.createServer((req, res) => {
    const url = req.url || '/';
    let title = 'LumaBrowse Test Page';
    let body = 'OK';
    if (url.startsWith('/shop-jp')) {
      title = 'Amazon JP 东京旗舰后台';
      body = '<h1>Amazon JP Seller Central</h1>';
    } else if (url.startsWith('/ads-us')) {
      title = 'TikTok Ads 美西投放报表';
      body = '<h1>TikTok Ads Manager</h1>';
    } else if (url.startsWith('/extra-tab')) {
      title = 'Shopify 独立站订单中心';
      body = '<h1>Shopify Orders</h1>';
    }
    res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' });
    res.end(`<!doctype html><html><head><meta charset="utf-8"><title>${title}</title></head><body>${body}</body></html>`);
  });
  await new Promise((resolve, reject) => {
    server.listen(0, '127.0.0.1', resolve);
    server.once('error', reject);
  });
  const port = server.address().port;
  return {
    baseUrl: `http://127.0.0.1:${port}`,
    close: () => new Promise((resolve) => server.close(() => resolve())),
  };
}

function httpGetText(url) {
  return new Promise((resolve, reject) => {
    const req = http.get(url, (res) => {
      let data = '';
      res.on('data', (chunk) => (data += chunk));
      res.on('end', () => resolve({ status: res.statusCode, body: data }));
    });
    req.on('error', reject);
    req.setTimeout(3000, () => req.destroy(new Error('timeout')));
  });
}

async function waitForHttp(url, timeoutMs = 30000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const res = await httpGetText(url);
      if (res.status && res.status >= 200 && res.status < 500) return res;
    } catch {
      // retry
    }
    await new Promise((r) => setTimeout(r, 200));
  }
  throw new Error(`Timed out waiting for ${url}`);
}

async function waitForCondition(fn, timeoutMs = 25000, intervalMs = 150, label = 'condition') {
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

async function launchApp(exePath, dataDir, trackedPids) {
  const cdpPort = await getFreePort();
  const child = spawn(exePath, [], {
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
  const browser = await chromium.connectOverCDP(`http://127.0.0.1:${cdpPort}`);
  const page = browser.contexts()[0].pages()[0];
  await page.setViewportSize({ width: 1380, height: 860 });

  const consoleErrors = [];
  const pageErrors = [];
  page.on('console', (msg) => {
    if (msg.type() === 'error') consoleErrors.push(msg.text());
  });
  page.on('pageerror', (err) => pageErrors.push(String(err)));

  await waitForCondition(
    () => page.evaluate(() => Boolean(window.__TAURI_INTERNALS__ && document.querySelector('.luma-shell'))),
    20000,
    150,
    'luma-shell ready'
  );
  await page.waitForTimeout(450);
  return { child, browser, page, consoleErrors, pageErrors };
}

async function main() {
  const { exePath } = parseArgs();
  if (!fs.existsSync(exePath)) throw new Error(`Executable not found: ${exePath}`);

  const watcher = startForegroundWatcher();
  await watcher.ready;

  const trackedPids = new Set();
  const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-v212-ops-'));
  const fixture = await startFixtureServer();
  const deadPort = await getFreePort();

  const report = {
    version: '2.12.0',
    exePath,
    timestamp: new Date().toISOString(),
    suites: {},
    screenshots: [],
    consoleErrors: [],
    pageErrors: [],
    foregroundActivations: 0,
    passed: false,
  };

  let app = null;
  try {
    console.log(`[v2.12.0] Launching ${exePath} with fixture ${fixture.baseUrl}`);
    app = await launchApp(exePath, dataDir, trackedPids);
    const { page } = app;

    const boot0 = await invoke(page, 'get_bootstrap_state');
    const fpWin = await invoke(page, 'generate_fingerprint', {
      os: 'windows',
      current: null,
      scope: 'all',
      alignKernelMajor: '148',
    });

    // Seed dead proxy route + probe it so it carries lastError for "代理异常" chip
    const deadRoute = await invoke(page, 'save_route', {
      input: {
        name: '超时异常节点',
        address: `http://127.0.0.1:${deadPort}`,
        group: '异常排查组',
        note: '',
      },
    });
    await invoke(page, 'probe_proxies', { routeIds: [deadRoute.id] });

    // Configure Profile #1 (JP Shop) + create Profile #2 (US Ads), #3 (Dead Proxy), #4 (Starred Direct)
    const p1Base = boot0.profiles.find((p) => p.id === 1).config;
    await invoke(page, 'save_profile', {
      id: 1,
      count: 1,
      config: {
        ...p1Base,
        name: '东京旗舰店铺 · 01',
        proxy: '',
        home: `${fixture.baseUrl}/shop-jp`,
        pages: [],
      },
    });
    const [p2Id] = await invoke(page, 'save_profile', {
      id: 0,
      count: 1,
      config: {
        ...boot0.prefs.quick,
        name: '美西广告投放 · 02',
        proxy: '',
        home: `${fixture.baseUrl}/ads-us`,
        pages: [],
        fingerprint: fpWin,
      },
    });
    const [p3Id] = await invoke(page, 'save_profile', {
      id: 0,
      count: 1,
      config: {
        ...boot0.prefs.quick,
        name: '欧洲故障节点 · 03',
        proxy: `http://127.0.0.1:${deadPort}`,
        home: '',
        pages: [],
        fingerprint: fpWin,
      },
    });
    const [p4Id] = await invoke(page, 'save_profile', {
      id: 0,
      count: 1,
      config: {
        ...boot0.prefs.quick,
        name: '星标备用环境 · 04',
        proxy: '',
        home: '',
        pages: [],
        fingerprint: fpWin,
      },
    });
    await invoke(page, 'inline_update_profile', { payload: { id: p4Id, favorite: true } });
    await page.waitForTimeout(450);

    // =========================================================================
    // SUITE 1: Dual Real Chromium 148 Launch + Adaptive CDP launchMs + Drawer Display
    // =========================================================================
    console.log('[Suite 1] Launching 2 real Fingerprint-Chromium 148 windows & verifying launchMs...');
    await invoke(page, 'open_profile', { id: 1 });
    await invoke(page, 'open_profile', { id: p2Id });

    const bothReady = await waitForCondition(
      async () => {
        const st = await invoke(page, 'get_bootstrap_state');
        const r1 = (st.running || []).find((r) => r.profileId === 1);
        const r2 = (st.running || []).find((r) => r.profileId === p2Id);
        if (r1?.cdpPort && r1?.launchMs > 0 && r2?.cdpPort && r2?.launchMs > 0) {
          return { r1, r2 };
        }
        return null;
      },
      25000,
      200,
      'both Chromium instances ready with launchMs > 0'
    );
    trackedPids.add(bothReady.r1.pid);
    trackedPids.add(bothReady.r2.pid);

    // Open a 2nd live page in Profile #2 so we have 3 distinct web tabs across 2 browsers
    await invoke(page, 'create_profile_tab', {
      profileId: p2Id,
      url: `${fixture.baseUrl}/extra-tab`,
    });

    // Wait until all 3 titles are loaded by Chromium
    const initialLiveTabs = await waitForCondition(
      async () => {
        const tabs = await invoke(page, 'list_all_running_tabs');
        const hasJp = tabs.some((t) => t.title.includes('Amazon JP'));
        const hasUs = tabs.some((t) => t.title.includes('TikTok Ads'));
        const hasShop = tabs.some((t) => t.title.includes('Shopify'));
        return hasJp && hasUs && hasShop ? tabs : null;
      },
      15000,
      250,
      'all 3 live tab titles loaded'
    );

    // Open ProfileDetailDrawer on Profile #1 and verify drawer-launch-ms badge!
    await page.click('[data-testid="inspect-profile-btn-1"]');
    await page.waitForSelector('[data-testid="drawer-launch-ms"]', { timeout: 6000 });
    const launchBadgeText = await page.locator('[data-testid="drawer-launch-ms"]').innerText();
    if (!launchBadgeText.includes('就绪耗时') || !launchBadgeText.includes('ms')) {
      throw new Error(`Unexpected launchMs badge text: ${launchBadgeText}`);
    }
    const shot1 = path.join(OUT_DIR, '01-drawer-launch-ms-light.png');
    await page.screenshot({ path: shot1 });
    report.screenshots.push(shot1);
    await page.keyboard.press('Escape');
    await page.waitForTimeout(300);

    report.suites.suite1_launchPipeline = {
      profile1LaunchMs: bothReady.r1.launchMs,
      profile2LaunchMs: bothReady.r2.launchMs,
      drawerLaunchBadge: launchBadgeText,
      initialLiveTabsCount: initialLiveTabs.length,
    };
    console.log('[Suite 1] PASS:', JSON.stringify(report.suites.suite1_launchPipeline));

    // =========================================================================
    // SUITE 2: Ctrl+K Live Cross-Window Tab Search, Instant Activate & In-Palette Close
    // =========================================================================
    console.log('[Suite 2] Testing Ctrl+K cross-window live tab search, activation & inline close...');
    await page.click('[data-testid="topbar-cmd-k"]');
    await page.waitForSelector('[data-testid="cmd-live-tabs-header"]', { timeout: 6000 });
    await waitForCondition(
      () => page.evaluate(() => document.querySelectorAll('[data-testid^="cmd-live-tab-"]').length >= 3),
      8000,
      150,
      'Ctrl+K displays >= 3 live tabs'
    );
    await page.waitForTimeout(200);
    const shot2 = path.join(OUT_DIR, '02-cmd-k-live-tabs-light.png');
    await page.screenshot({ path: shot2 });
    report.screenshots.push(shot2);

    // Filter for Shopify tab and activate via Enter
    const shopTab = initialLiveTabs.find((t) => t.title.includes('Shopify'));
    await page.fill('[data-testid="cmd-palette-input"]', 'Shopify');
    await page.waitForSelector(`[data-testid="cmd-live-tab-${shopTab.targetId}"]`, { timeout: 5000 });
    await page.keyboard.press('Enter');
    await page.waitForSelector('[data-testid="cmd-palette-input"]', { state: 'detached', timeout: 5000 });
    await page.waitForTimeout(350);

    // Switch to Dark mode, re-open Ctrl+K, capture Dark screenshot, then close the Shopify tab inside Ctrl+K!
    await page.keyboard.press('Control+Shift+D');
    await page.waitForTimeout(300);
    await page.click('[data-testid="topbar-cmd-k"]');
    await page.waitForSelector(`[data-testid="cmd-close-tab-${shopTab.targetId}"]`, { timeout: 6000 });
    await page.waitForTimeout(200);
    const shot3 = path.join(OUT_DIR, '03-cmd-k-live-tabs-dark.png');
    await page.screenshot({ path: shot3 });
    report.screenshots.push(shot3);

    await page.click(`[data-testid="cmd-close-tab-${shopTab.targetId}"]`);
    await waitForCondition(
      async () => {
        const tabs = await invoke(page, 'list_all_running_tabs');
        return !tabs.some((t) => t.targetId === shopTab.targetId);
      },
      8000,
      200,
      'Shopify tab closed from Ctrl+K'
    );
    const tabsAfterClose = await invoke(page, 'list_all_running_tabs');
    await page.keyboard.press('Escape');
    await page.waitForTimeout(200);
    // Switch back to Light mode
    await page.keyboard.press('Control+Shift+D');
    await page.waitForTimeout(250);

    report.suites.suite2_cmdKLiveTabs = {
      liveTabsBeforeClose: initialLiveTabs.length,
      activatedTargetId: shopTab.targetId,
      closedTargetId: shopTab.targetId,
      liveTabsAfterClose: tabsAfterClose.length,
    };
    console.log('[Suite 2] PASS:', JSON.stringify(report.suites.suite2_cmdKLiveTabs));

    // =========================================================================
    // SUITE 3: WindowsPage Quick-Filter Chips & One-Click Reset (inside Aggregated Filter Popover)
    // =========================================================================
    console.log('[Suite 3] Testing WindowsPage Quick-Filter Chips & Reset...');
    await page.click('[data-testid="filter-popover-btn"]');
    await page.waitForSelector('[data-testid="quick-filter-bar"]', { timeout: 5000 });

    const chipTexts = {
      running: await page.locator('[data-testid="qf-chip-running"]').innerText(),
      direct: await page.locator('[data-testid="qf-chip-direct"]').innerText(),
      proxy_err: await page.locator('[data-testid="qf-chip-proxy_err"]').innerText(),
      today: await page.locator('[data-testid="qf-chip-today"]').innerText(),
      favorite: await page.locator('[data-testid="qf-chip-favorite"]').innerText(),
    };

    // Running chip -> exactly 2 rows
    await page.click('[data-testid="qf-chip-running"]');
    await page.waitForTimeout(200);
    const runningRowIds = await page.evaluate(() =>
      [...document.querySelectorAll('tr[data-row-profile-id]')].map((el) => Number(el.getAttribute('data-row-profile-id')))
    );
    if (runningRowIds.length !== 2 || !runningRowIds.includes(1) || !runningRowIds.includes(p2Id)) {
      throw new Error(`qf-chip-running expected [1, ${p2Id}], got ${JSON.stringify(runningRowIds)}`);
    }

    // Proxy Error chip -> strictly Profile #3 (dead proxy)
    await page.click('[data-testid="qf-chip-proxy_err"]');
    await page.waitForTimeout(200);
    const errRowIds = await page.evaluate(() =>
      [...document.querySelectorAll('tr[data-row-profile-id]')].map((el) => Number(el.getAttribute('data-row-profile-id')))
    );
    if (errRowIds.length !== 1 || errRowIds[0] !== p3Id) {
      throw new Error(`qf-chip-proxy_err expected [${p3Id}], got ${JSON.stringify(errRowIds)}`);
    }
    const shot4 = path.join(OUT_DIR, '04-quick-filters-proxy-err-light.png');
    await page.screenshot({ path: shot4 });
    report.screenshots.push(shot4);

    // Direct chip -> strictly 3 direct profiles (#1, #2, #4)
    await page.click('[data-testid="qf-chip-direct"]');
    await page.waitForTimeout(200);
    const directRowIds = await page.evaluate(() =>
      [...document.querySelectorAll('tr[data-row-profile-id]')].map((el) => Number(el.getAttribute('data-row-profile-id')))
    );
    if (directRowIds.length !== 3 || directRowIds.includes(p3Id)) {
      throw new Error(`qf-chip-direct expected 3 direct profiles without #${p3Id}, got ${JSON.stringify(directRowIds)}`);
    }

    // Close filter popover, then One-click Reset restores all 4 rows
    await page.keyboard.press('Escape');
    await page.waitForTimeout(120);
    await page.click('[data-testid="reset-all-filters-btn"]');
    await page.waitForTimeout(200);
    const allRowIds = await page.evaluate(() =>
      [...document.querySelectorAll('tr[data-row-profile-id]')].map((el) => Number(el.getAttribute('data-row-profile-id')))
    );
    if (allRowIds.length !== 4) {
      throw new Error(`reset-all-filters-btn expected 4 rows, got ${allRowIds.length}`);
    }

    report.suites.suite3_quickFilters = {
      chipTexts,
      runningRowIds,
      errRowIds,
      directRowIds,
      restoredTotalRows: allRowIds.length,
    };
    console.log('[Suite 3] PASS:', JSON.stringify(report.suites.suite3_quickFilters));

    // =========================================================================
    // SUITE 4: BatchProgressPill Dynamic Lift Above Floating Bulk Bar (Zero Overlap)
    // =========================================================================
    console.log('[Suite 4] Verifying BatchProgressPill lifts cleanly above bottom Bulk Action Bar...');
    await page.click('[data-testid="row-checkbox-1"]');
    await page.click(`[data-testid="row-checkbox-${p2Id}"]`);
    await page.waitForSelector('[data-testid="bulk-action-bar"]', { timeout: 5000 });

    // Trigger real proxy probe via backend so proxy-probe-progress shows BatchProgressPill simultaneously with bulk bar!
    await invoke(page, 'probe_proxies', { routeIds: [deadRoute.id] });
    await page.waitForSelector('[data-testid="batch-progress-pill"]', { timeout: 8000 });
    await page.hover('[data-testid="batch-progress-pill"]');
    await page.waitForTimeout(200);

    const clearance = await page.evaluate(() => {
      const pill = document.querySelector('[data-testid="batch-progress-pill"]');
      const bulk = document.querySelector('[data-testid="bulk-action-bar"]');
      const pr = pill?.getBoundingClientRect();
      const br = bulk?.getBoundingClientRect();
      const docOverflow = document.documentElement.scrollWidth - document.documentElement.clientWidth;
      return {
        liftedAttr: pill?.getAttribute('data-batch-lifted'),
        pillBottom: pr ? Math.round(pr.bottom) : 0,
        bulkTop: br ? Math.round(br.top) : 0,
        gapPx: pr && br ? Math.round(br.top - pr.bottom) : -999,
        noOverlap: Boolean(pr && br && pr.bottom <= br.top),
        docOverflow,
      };
    });
    const shot5 = path.join(OUT_DIR, '05-bulk-bar-pill-no-overlap-light.png');
    await page.screenshot({ path: shot5 });
    report.screenshots.push(shot5);

    if (!clearance.noOverlap || clearance.liftedAttr !== '1' || clearance.docOverflow > 1) {
      throw new Error(`Bulk bar vs BatchProgressPill clearance failed: ${JSON.stringify(clearance)}`);
    }

    report.suites.suite4_pillBulkClearance = clearance;
    console.log('[Suite 4] PASS:', JSON.stringify(clearance));

    report.consoleErrors = app.consoleErrors;
    report.pageErrors = app.pageErrors;
    if (app.consoleErrors.length > 0 || app.pageErrors.length > 0) {
      throw new Error(
        `Runtime errors detected: console=${JSON.stringify(app.consoleErrors)} page=${JSON.stringify(app.pageErrors)}`
      );
    }
    report.passed = true;
  } finally {
    if (app) {
      try {
        await invoke(app.page, 'close_all_profiles');
      } catch {
        // ignore
      }
      await app.browser.close().catch(() => {});
      if (app.child && !app.child.killed) {
        app.child.kill('SIGTERM');
        await new Promise((r) => setTimeout(r, 700));
      }
    }
    await fixture.close().catch(() => {});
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
    throw new Error('v2.12.0 power ops suite failed');
  }
  console.log('ALL v2.12.0 POWER OPS SUITES PASSED (0 console/page errors, 0 foreground activations)!');
}

main().catch((err) => {
  console.error('FAIL:', err);
  process.exit(1);
});
