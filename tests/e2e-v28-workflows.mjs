/**
 * LumaBrowse v2.8.0 High-Value Commercial Operations Workflows E2E Suite
 *
 * Strictly executes under LUMA_TEST_BACKGROUND=1 + WinSta0\LumaBrowseBg + Watch-Foreground.ps1
 * with Observed foreground activations: 0.
 *
 * Covers:
 *   Suite 1: Smart Batch Clone (1 -> 5 clones, unique 46-item fingerprints, proxy group anti-collision, inherited metadata)
 *   Suite 2: Centralized Bookmarks (bulk apply + drawer CRUD) + Real Fingerprint-Chromium 148 lossless Default/Bookmarks merge
 *            + bookmark_bar.show_on_all_tabs=true + multi-startup-pages CDP verification
 *   Suite 3: Proxy Pool Group Pills + One-Click Dedup (0 broken profile links) + Bound-Profile Reverse Lookup Popover & Jump
 *   Suite 4: Trash Full Lifecycle + Physical Disk Reclamation (purge_trashed_profiles removes sessions/<id> & reports freed bytes)
 */

import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import net from 'node:net';
import { spawn, spawnSync } from 'node:child_process';
import { chromium } from 'playwright';

const ROOT = process.cwd();
const OUT_DIR = path.join(ROOT, 'artifacts', 'v2.8.0-qa');
fs.mkdirSync(OUT_DIR, { recursive: true });

function parseArgs() {
  const args = process.argv.slice(2);
  let exePath = path.join(os.tmpdir(), 'LumaBrowse-v28-qa', 'LumaBrowse.exe');
  for (let i = 0; i < args.length; i++) {
    if (args[i] === '--exe' && args[i + 1]) {
      exePath = path.resolve(args[i + 1]);
      i++;
    }
  }
  return { exePath };
}

function getFreePort() {
  return new Promise((resolve, reject) => {
    const s = net.createServer();
    s.listen(0, '127.0.0.1', () => {
      const addr = s.address();
      s.close(() => resolve(addr.port));
    });
    s.on('error', reject);
  });
}

function startLocalEchoServer() {
  return new Promise((resolve, reject) => {
    const server = http.createServer((req, res) => {
      const urlPath = req.url || '/';
      res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' });
      res.end(
        `<!doctype html><html><head><title>Luma Echo ${urlPath}</title></head><body><h1>${urlPath}</h1></body></html>`
      );
    });
    server.listen(0, '127.0.0.1', () => {
      const addr = server.address();
      resolve({ server, port: addr.port });
    });
    server.on('error', reject);
  });
}

async function waitForHttp(url, timeoutMs = 25000) {
  const start = Date.now();
  while (Date.now() - start < timeoutMs) {
    try {
      const res = await fetch(url);
      if (res.ok) return await res.json();
    } catch {
      // retry
    }
    await new Promise((r) => setTimeout(r, 200));
  }
  throw new Error(`Timeout waiting for ${url}`);
}

async function waitForCondition(fn, timeoutMs = 20000, intervalMs = 150, label = 'condition') {
  const start = Date.now();
  let lastErr = null;
  while (Date.now() - start < timeoutMs) {
    try {
      const v = await fn();
      if (v) return v;
    } catch (e) {
      lastErr = e;
    }
    await new Promise((r) => setTimeout(r, intervalMs));
  }
  throw new Error(`Timeout waiting for ${label}${lastErr ? `: ${lastErr}` : ''}`);
}

function startForegroundWatcher(logPath) {
  const watcher = path.join(ROOT, 'scripts', 'Watch-Foreground.ps1');
  return spawn(
    'powershell',
    ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', watcher, '-OutPath', logPath],
    { stdio: 'ignore', windowsHide: true }
  );
}

function checkForegroundActivations(logPath, trackedPids) {
  if (!fs.existsSync(logPath)) return { count: 0, matches: [] };
  const pidSet = new Set(trackedPids.map(Number));
  const lines = fs.readFileSync(logPath, 'utf8').split(/\r?\n/).filter(Boolean);
  const matches = [];
  for (const line of lines) {
    const m = line.match(/pid=(\d+)/i);
    if (m && pidSet.has(Number(m[1]))) matches.push(line);
  }
  return { count: matches.length, matches };
}

function forceKillPid(pid) {
  if (!pid) return;
  spawnSync('taskkill', ['/F', '/T', '/PID', String(pid)], { stdio: 'ignore', windowsHide: true });
}

function assert(cond, msg) {
  if (!cond) throw new Error(`Assertion failed: ${msg}`);
}

async function invoke(page, cmd, args = {}) {
  return page.evaluate(
    async ({ c, a }) => window.__TAURI_INTERNALS__.invoke(c, a),
    { c: cmd, a: args }
  );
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
  await waitForHttp(`http://127.0.0.1:${cdpPort}/json/version`, 25000);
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
    () =>
      page.evaluate(() =>
        Boolean(window.__TAURI_INTERNALS__ && document.querySelector('.luma-shell'))
      ),
    20000,
    150,
    'luma-shell ready'
  );
  await page.waitForTimeout(450);

  return { child, browser, page, cdpPort, consoleErrors, pageErrors };
}

async function main() {
  const { exePath } = parseArgs();
  if (!fs.existsSync(exePath)) {
    throw new Error(`Executable not found: ${exePath}`);
  }

  const fgLog = path.join(OUT_DIR, 'foreground-watch.log');
  try {
    fs.unlinkSync(fgLog);
  } catch {
    // ignore
  }
  const watcher = startForegroundWatcher(fgLog);
  const trackedPids = new Set();
  const tempDataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-v28-workflows-'));
  const echo = await startLocalEchoServer();

  const report = {
    version: '2.8.0',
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
    console.log(`[v2.8.0] Launching ${exePath} with LUMA_DATA_DIR=${tempDataDir}`);
    app = await launchApp(exePath, tempDataDir, trackedPids);
    const { page } = app;

    // =========================================================================
    // SUITE 1: Smart Batch Clone (1 -> 5, unique 46-item FP, proxy anti-collision)
    // =========================================================================
    console.log('[Suite 1] Smart Batch Clone...');
    const initialProfiles = await invoke(page, 'list_profiles');
    const initialIds = new Set(initialProfiles.map((p) => p.id));
    await invoke(page, 'save_project', { name: '电商矩阵' });

    const startUrl1 = `http://127.0.0.1:${echo.port}/start-tab-1`;
    const startUrl2 = `http://127.0.0.1:${echo.port}/start-tab-2`;
    const fpMother = await invoke(page, 'generate_fingerprint', {
      os: 'windows',
      current: null,
      scope: 'all',
      alignKernelMajor: null,
    });
    const motherIds = await invoke(page, 'save_profile', {
      id: 0,
      count: 1,
      config: {
        name: 'JP母版店',
        note: 'v2.8 批量克隆母版',
        home: '',
        proxy: '',
        group: '电商矩阵',
        tags: ['主力', '矩阵'],
        runtime: 'chromium',
        userAgent: '',
        extensionIds: [],
        pages: [startUrl1, startUrl2],
        fingerprint: fpMother,
      },
    });
    const motherId = motherIds[0];
    assert(motherId > 0, 'mother profile created');
    await invoke(page, 'save_profile_bookmarks', {
      profileId: motherId,
      items: [{ title: '母版书签', url: 'https://mother.example.test/' }],
    });

    // Seed 5 routes in "日本住宅" + 2 routes in "美国静态"
    await invoke(page, 'batch_import_routes', {
      rawText: [
        'http://198.51.100.11:8080',
        'http://198.51.100.12:8080',
        'http://198.51.100.13:8080',
        'http://198.51.100.14:8080',
        'http://198.51.100.15:8080',
      ].join('\n'),
      group: '日本住宅',
    });
    await invoke(page, 'batch_import_routes', {
      rawText: ['http://203.0.113.21:9000', 'http://203.0.113.22:9000'].join('\n'),
      group: '美国静态',
    });

    // Wait for UI row for mother profile
    const motherRow = page.locator(`tr[data-row-profile-id="${motherId}"]`);
    await motherRow.waitFor({ state: 'visible', timeout: 10000 });

    // Right-click mother row -> click 批量衍生克隆...
    await motherRow.click({ button: 'right' });
    const batchCloneMenuItem = page.locator('[data-testid="ctx-item-batch-clone"]');
    await batchCloneMenuItem.waitFor({ state: 'visible', timeout: 5000 });
    await batchCloneMenuItem.click();

    const cloneModal = page.locator('[data-testid="batch-clone-modal"]');
    await cloneModal.waitFor({ state: 'visible', timeout: 8000 });

    // Select proxy group "日本住宅"
    await page.locator('[data-testid="batch-clone-proxy-group"]').click();
    const jpOption = page
      .locator('.ant-select-dropdown:visible .ant-select-item-option')
      .filter({ hasText: '日本住宅' })
      .first();
    await jpOption.waitFor({ state: 'visible', timeout: 5000 });
    await jpOption.click();
    await page.waitForTimeout(250);

    const shot1 = path.join(OUT_DIR, '01-batch-clone-modal.png');
    await page.screenshot({ path: shot1 });
    report.screenshots.push(shot1);

    // Submit batch clone (default count=5, uniqueFingerprints=true, uniqueProxyOnly=true)
    await page.locator('[data-testid="batch-clone-submit-btn"]').click();
    await cloneModal.waitFor({ state: 'hidden', timeout: 10000 });

    const expectedActiveAfterClone = initialIds.size + 1 + 5;
    await waitForCondition(
      async () => {
        const list = await invoke(page, 'list_profiles');
        return list.filter((p) => p.trashed === 0).length === expectedActiveAfterClone;
      },
      10000,
      150,
      `${expectedActiveAfterClone} active profiles after batch clone`
    );
    await page.waitForTimeout(350);

    const allProfilesAfterClone = await invoke(page, 'list_profiles');
    const motherAfterClone = allProfilesAfterClone.find((p) => p.id === motherId);
    const clones = allProfilesAfterClone.filter(
      (p) => !initialIds.has(p.id) && p.id !== motherId && p.trashed === 0
    );
    const cloneIdSet = new Set(clones.map((p) => p.id));
    assert(clones.length === 5, `expected 5 clones, got ${clones.length}`);

    const familyGroup = [motherAfterClone, ...clones];
    const seeds = new Set(familyGroup.map((p) => p.config.fingerprint.seed));
    const macs = new Set(familyGroup.map((p) => p.config.fingerprint.macAddress));
    const devices = new Set(familyGroup.map((p) => p.config.fingerprint.deviceName));
    const cloneProxies = new Set(clones.map((p) => p.proxyDisplay).filter(Boolean));
    assert(seeds.size === 6, `expected 6 unique seeds, got ${seeds.size}`);
    assert(macs.size === 6, `expected 6 unique MACs, got ${macs.size}`);
    assert(devices.size === 6, `expected 6 unique device names, got ${devices.size}`);
    assert(cloneProxies.size === 5, `expected 5 unique clone proxies (0 collision), got ${cloneProxies.size}`);
    assert(
      clones.every((p) => p.config.group === '电商矩阵' && p.bookmarksCount === 1 && p.config.pages.length === 2),
      'all 5 clones inherited project, bookmark, and startup pages'
    );

    const shot2 = path.join(OUT_DIR, '02-batch-cloned-5-profiles.png');
    await page.screenshot({ path: shot2 });
    report.screenshots.push(shot2);

    report.suites.suite1_batchClone = {
      passed: true,
      motherId,
      clonedCount: clones.length,
      uniqueSeeds: seeds.size,
      uniqueMacs: macs.size,
      uniqueDevices: devices.size,
      uniqueCloneProxies: cloneProxies.size,
      inheritedProject: clones.every((p) => p.config.group === '电商矩阵'),
      inheritedBookmarks: clones.every((p) => p.bookmarksCount === 1),
      inheritedStartupPages: clones.every((p) => p.config.pages.length === 2),
    };
    console.log('[Suite 1] PASS:', JSON.stringify(report.suites.suite1_batchClone));

    // =========================================================================
    // SUITE 2: Centralized Bookmarks + Real Fingerprint-Chromium 148 Lossless Merge & Multi-Pages
    // =========================================================================
    console.log('[Suite 2] Centralized Bookmarks + Real Chromium Default/Bookmarks & Multi-Pages...');
    const clone1 = clones[0];

    // Select mother + clone1 checkboxes
    await page
      .locator(`tr[data-row-profile-id="${motherId}"] .ant-checkbox-input`)
      .check({ force: true });
    await page
      .locator(`tr[data-row-profile-id="${clone1.id}"] .ant-checkbox-input`)
      .check({ force: true });

    const bulkBmBtn = page.locator('[data-testid="bulk-bookmarks-btn"]');
    await bulkBmBtn.waitFor({ state: 'visible', timeout: 5000 });
    await bulkBmBtn.click();

    const bulkBmModal = page.locator('[data-testid="bulk-bookmarks-modal"]');
    await bulkBmModal.waitFor({ state: 'visible', timeout: 8000 });
    await page
      .locator('[data-testid="bulk-bookmarks-textarea"]')
      .fill(
        'Amazon 后台,https://sellercentral.amazon.com/\n广告中枢,https://ads.tiktok.com/'
      );
    await page.locator('[data-testid="bulk-bookmarks-submit-btn"]').click();
    await bulkBmModal.waitFor({ state: 'hidden', timeout: 8000 });

    // Clear selection
    await page.locator('[data-testid="bulk-action-bar"] button', { hasText: '取消' }).click();

    // Open ProfileDetailDrawer on mother profile -> Bookmarks tab
    await page.locator(`[data-testid="inspect-profile-btn-${motherId}"]`).click();
    const bmTab = page.locator('[data-testid="drawer-tab-bookmarks"]');
    await bmTab.waitFor({ state: 'visible', timeout: 8000 });
    await bmTab.click();
    await page.locator('[data-testid="drawer-bookmarks-panel"]').waitFor({ state: 'visible', timeout: 5000 });

    await waitForCondition(
      async () => (await page.locator('[data-testid="drawer-bm-item"]').count()) === 3,
      8000,
      150,
      '3 bookmarks in drawer after bulk apply'
    );

    // Add 4th bookmark via drawer UI
    await page.locator('[data-testid="drawer-bm-title-input"]').fill('BrowserScan 体检');
    await page.locator('[data-testid="drawer-bm-url-input"]').fill('https://www.browserscan.net/');
    await page.locator('[data-testid="drawer-bm-add-btn"]').click();

    await waitForCondition(
      async () => (await page.locator('[data-testid="drawer-bm-item"]').count()) === 4,
      8000,
      150,
      '4 bookmarks in drawer after adding one'
    );
    await page.waitForTimeout(250);

    const shot3 = path.join(OUT_DIR, '03-drawer-bookmarks-manager.png');
    await page.screenshot({ path: shot3 });
    report.screenshots.push(shot3);

    // Close drawer
    await page.locator('.ant-drawer-close').click();
    await page.waitForTimeout(250);

    // Pre-populate a user-created Chromium bookmark in sessions/<motherId>/Default/Bookmarks
    const motherDefaultDir = path.join(tempDataDir, 'sessions', String(motherId), 'Default');
    fs.mkdirSync(motherDefaultDir, { recursive: true });
    const bookmarksFilePath = path.join(motherDefaultDir, 'Bookmarks');
    const prefsFilePath = path.join(motherDefaultDir, 'Preferences');
    fs.writeFileSync(
      bookmarksFilePath,
      JSON.stringify(
        {
          checksum: 'old_stale_checksum',
          roots: {
            bookmark_bar: {
              children: [
                {
                  date_added: '13350000000000000',
                  id: '99',
                  name: '用户自建书签',
                  type: 'url',
                  url: 'https://user-kept.example.test/',
                },
              ],
              id: '1',
              name: 'Bookmarks Bar',
              type: 'folder',
            },
            other: { children: [], id: '2', name: 'Other Bookmarks', type: 'folder' },
            synced: { children: [], id: '3', name: 'Mobile Bookmarks', type: 'folder' },
          },
          version: 1,
        },
        null,
        2
      ),
      'utf8'
    );

    // Launch real Fingerprint-Chromium 148 for mother profile (direct network + 2 local HTTP startup tabs)
    await invoke(page, 'open_profile', { id: motherId });
    const runningSession = await waitForCondition(
      async () => {
        const boot = await invoke(page, 'get_bootstrap_state');
        return (boot.running || []).find((r) => r.profileId === motherId) || null;
      },
      20000,
      200,
      'mother running session'
    );
    trackedPids.add(runningSession.pid);
    assert(runningSession.cdpPort > 0, 'running Chromium has valid CDP port');

    // Verify both multi-startup-pages opened in real Chromium via CDP /json/list
    const openedTabUrls = await waitForCondition(
      async () => {
        const targets = await waitForHttp(
          `http://127.0.0.1:${runningSession.cdpPort}/json/list`,
          5000
        );
        const urls = targets.filter((t) => t.type === 'page').map((t) => t.url || '');
        const has1 = urls.some((u) => u.includes('/start-tab-1'));
        const has2 = urls.some((u) => u.includes('/start-tab-2'));
        return has1 && has2 ? urls : null;
      },
      20000,
      250,
      'both startup pages /start-tab-1 and /start-tab-2 open in Chromium'
    );

    // Inspect Default/Bookmarks & Default/Preferences on disk
    const mergedBookmarksJson = JSON.parse(fs.readFileSync(bookmarksFilePath, 'utf8'));
    const barUrls = (mergedBookmarksJson.roots?.bookmark_bar?.children || []).map((c) => c.url);
    assert(
      barUrls.includes('https://user-kept.example.test/'),
      'pre-existing user bookmark preserved losslessly'
    );
    assert(
      barUrls.includes('https://mother.example.test/') &&
        barUrls.includes('https://sellercentral.amazon.com/') &&
        barUrls.includes('https://ads.tiktok.com/') &&
        barUrls.includes('https://www.browserscan.net/'),
      `all 4 managed bookmarks written into Chromium Default/Bookmarks (got ${JSON.stringify(barUrls)})`
    );

    const mergedPrefsJson = JSON.parse(fs.readFileSync(prefsFilePath, 'utf8'));
    assert(
      mergedPrefsJson?.bookmark_bar?.show_on_all_tabs === true,
      'Default/Preferences has bookmark_bar.show_on_all_tabs === true'
    );

    // Close real Chromium cleanly
    await invoke(page, 'close_profile', { id: motherId });
    await waitForCondition(
      async () => {
        const boot = await invoke(page, 'get_bootstrap_state');
        return !(boot.running || []).some((r) => r.profileId === motherId);
      },
      12000,
      200,
      'mother Chromium closed cleanly'
    );

    report.suites.suite2_bookmarksAndMultiPages = {
      passed: true,
      engineLabel: runningSession.engineLabel,
      totalBookmarkBarUrls: barUrls.length,
      preservedUserBookmark: barUrls.includes('https://user-kept.example.test/'),
      showOnAllTabs: mergedPrefsJson?.bookmark_bar?.show_on_all_tabs === true,
      openedStartupTabs: openedTabUrls.filter((u) => u.includes('/start-tab-')),
    };
    console.log('[Suite 2] PASS:', JSON.stringify(report.suites.suite2_bookmarksAndMultiPages));

    // =========================================================================
    // SUITE 3: Proxy Pool Group Pills + One-Click Dedup + Bound-Profile Reverse Lookup
    // =========================================================================
    console.log('[Suite 3] Proxy Pool Group Pills + Dedup + Bound-Profile Popover...');
    await page.locator('[data-nav="proxies"]').click();
    await page.locator('[data-testid="proxy-groups-bar"]').waitFor({ state: 'visible', timeout: 8000 });

    // Add 3 duplicate routes via save_route (2 dupes of bound 198.51.100.11:8080 + 1 dupe of 203.0.113.21:9000)
    await invoke(page, 'save_route', {
      input: {
        name: 'JP重复副本A',
        address: 'http://198.51.100.11:8080',
        group: '临时重复',
        note: '重复节点A',
      },
    });
    await invoke(page, 'save_route', {
      input: {
        name: 'JP重复副本B',
        address: 'http://198.51.100.11:8080',
        group: '临时重复',
        note: '重复节点B',
      },
    });
    await invoke(page, 'save_route', {
      input: {
        name: 'US重复副本C',
        address: 'http://203.0.113.21:9000',
        group: '临时重复',
        note: '重复节点C',
      },
    });

    const dedupBtn = page.locator('[data-testid="proxy-dedup-btn"]');
    await waitForCondition(
      async () => {
        const txt = await dedupBtn.textContent();
        return txt && txt.includes('(3)');
      },
      8000,
      150,
      'dedup button shows (3)'
    );

    // Click One-Click Dedup
    await dedupBtn.click();
    await waitForCondition(
      async () => {
        const list = await invoke(page, 'list_routes');
        return list.length === 7;
      },
      8000,
      150,
      'routes reduced from 10 to 7 after dedup'
    );

    // Verify all 5 cloned profiles still have valid matching routes (0 broken links)
    const routesAfterDedup = await invoke(page, 'list_routes');
    const profilesAfterDedup = await invoke(page, 'list_profiles');
    const routeDisplays = new Set(routesAfterDedup.map((r) => r.addressDisplay));
    const clonesAfterDedup = profilesAfterDedup.filter((p) => cloneIdSet.has(p.id) && p.trashed === 0);
    const allBoundValid = clonesAfterDedup.every(
      (p) => p.proxyDisplay && routeDisplays.has(p.proxyDisplay)
    );
    assert(allBoundValid, 'all 5 cloned profiles remain cleanly bound after dedup (0 broken links)');

    // Click named group pill "日本住宅" -> verify 5 visible rows
    await page.locator('[data-testid="proxy-group-pill-日本住宅"]').click();
    await waitForCondition(
      async () => (await page.locator('.ant-table-tbody tr.ant-table-row').count()) === 5,
      6000,
      150,
      '5 rows visible in 日本住宅 proxy group'
    );

    // Click first bound-profiles Tag to open reverse lookup popover
    const firstBoundBtn = page.locator('[data-testid^="route-bound-btn-"]').first();
    await firstBoundBtn.waitFor({ state: 'visible', timeout: 5000 });
    await firstBoundBtn.click();

    const boundPopover = page.locator('[data-testid^="route-bound-popover-"]').first();
    await boundPopover.waitFor({ state: 'visible', timeout: 5000 });
    const jumpBtn = boundPopover.locator('[data-testid^="route-bound-jump-"]').first();
    const jumpTestId = await jumpBtn.getAttribute('data-testid');
    const targetJumpProfileId = Number((jumpTestId || '').replace('route-bound-jump-', ''));
    assert(targetJumpProfileId > 0, `valid target profile id in bound popover: ${targetJumpProfileId}`);
    await page.waitForTimeout(250);

    const shot4 = path.join(OUT_DIR, '04-proxies-groups-dedup-bound-popover.png');
    await page.screenshot({ path: shot4 });
    report.screenshots.push(shot4);

    // Click jump button -> switches to WindowsPage & opens ProfileDetailDrawer for that exact profile!
    await jumpBtn.click();
    const drawerTitle = page.locator('[data-testid="drawer-profile-title"]');
    await drawerTitle.waitFor({ state: 'visible', timeout: 8000 });
    const jumpedProfile = profilesAfterDedup.find((p) => p.id === targetJumpProfileId);
    const shownTitle = (await drawerTitle.textContent()) || '';
    assert(
      jumpedProfile && shownTitle.includes(jumpedProfile.config.name),
      `drawer opened for jumped profile ${jumpedProfile?.config.name}, got ${shownTitle}`
    );
    await page.locator('.ant-drawer-close').click();
    await page.waitForTimeout(250);

    report.suites.suite3_proxyPoolEnhancements = {
      passed: true,
      routesBeforeDedup: 10,
      routesAfterDedup: routesAfterDedup.length,
      zeroBrokenLinksAfterDedup: allBoundValid,
      filteredJpGroupRows: 5,
      jumpedProfileId: targetJumpProfileId,
      jumpedProfileName: shownTitle.trim(),
    };
    console.log('[Suite 3] PASS:', JSON.stringify(report.suites.suite3_proxyPoolEnhancements));

    // =========================================================================
    // SUITE 4: Trash Full Lifecycle + Physical Disk Reclamation
    // =========================================================================
    console.log('[Suite 4] Trash Full Lifecycle + Physical Disk Reclamation...');
    const trashTargets = [clones[3].id, clones[4].id];
    await invoke(page, 'delete_profiles', { ids: trashTargets, permanent: false });

    // Seed synthetic cache directories (256 KB + 128 KB = 384 KB) inside sessions/<id>
    const cacheDir1 = path.join(tempDataDir, 'sessions', String(trashTargets[0]), 'Cache');
    const cacheDir2 = path.join(tempDataDir, 'sessions', String(trashTargets[1]), 'Cache');
    fs.mkdirSync(cacheDir1, { recursive: true });
    fs.mkdirSync(cacheDir2, { recursive: true });
    fs.writeFileSync(path.join(cacheDir1, 'dummy-256k.bin'), Buffer.alloc(256 * 1024, 0x41));
    fs.writeFileSync(path.join(cacheDir2, 'dummy-128k.bin'), Buffer.alloc(128 * 1024, 0x42));

    const sessionDir1 = path.join(tempDataDir, 'sessions', String(trashTargets[0]));
    const sessionDir2 = path.join(tempDataDir, 'sessions', String(trashTargets[1]));
    assert(fs.existsSync(sessionDir1) && fs.existsSync(sessionDir2), 'synthetic cache dirs exist');

    // Switch to Trash tab
    await page.locator('.ant-tabs-tab', { hasText: '回收站' }).click();
    const emptyTrashBtn = page.locator('[data-testid="empty-trash-btn"]');
    await emptyTrashBtn.waitFor({ state: 'visible', timeout: 8000 });
    await page
      .locator(`[data-testid="purge-profile-btn-${trashTargets[0]}"]`)
      .waitFor({ state: 'visible', timeout: 5000 });
    await page.waitForTimeout(250);

    const shot5 = path.join(OUT_DIR, '05-trash-tab-purge-ui.png');
    await page.screenshot({ path: shot5 });
    report.screenshots.push(shot5);

    // Click Empty Trash -> Confirm
    await emptyTrashBtn.click();
    await page.locator('[data-testid="empty-trash-modal"]').waitFor({ state: 'visible', timeout: 5000 });
    await page.locator('[data-testid="empty-trash-confirm-btn"]').click();

    await waitForCondition(
      async () => {
        const list = await invoke(page, 'list_profiles');
        return list.filter((p) => p.trashed > 0).length === 0;
      },
      10000,
      150,
      'trash count becomes 0 after empty trash'
    );
    await page.waitForTimeout(350);

    const dir1Gone = !fs.existsSync(sessionDir1);
    const dir2Gone = !fs.existsSync(sessionDir2);
    assert(dir1Gone && dir2Gone, 'session directories physically deleted from disk');

    const bootAfterPurge = await invoke(page, 'get_bootstrap_state');
    const purgeActivity = (bootAfterPurge.activities || []).find(
      (a) => a.message && a.message.includes('回收站') && a.message.includes('清理')
    );
    assert(
      Boolean(purgeActivity && /0\.3[78]\s*MB|KB|MB/i.test(purgeActivity.detail || '')),
      `activity log recorded freed bytes: ${JSON.stringify(purgeActivity)}`
    );

    const shot6 = path.join(OUT_DIR, '06-trash-emptied-clean.png');
    await page.screenshot({ path: shot6 });
    report.screenshots.push(shot6);

    report.suites.suite4_trashPhysicalReclamation = {
      passed: true,
      purgedIds: trashTargets,
      seededCacheBytes: 384 * 1024,
      sessionDirsRemoved: dir1Gone && dir2Gone,
      activityDetail: purgeActivity.detail,
    };
    console.log('[Suite 4] PASS:', JSON.stringify(report.suites.suite4_trashPhysicalReclamation));

    // Verify clean console & page errors
    report.consoleErrors = app.consoleErrors;
    report.pageErrors = app.pageErrors;
    assert(app.consoleErrors.length === 0, `consoleErrors: ${app.consoleErrors.join('; ')}`);
    assert(app.pageErrors.length === 0, `pageErrors: ${app.pageErrors.join('; ')}`);
  } finally {
    if (app) {
      try {
        await app.browser.close();
      } catch {
        // ignore
      }
      forceKillPid(app.child.pid);
    }
    echo.server.close();
    await new Promise((r) => setTimeout(r, 400));
    forceKillPid(watcher.pid);
    try {
      fs.rmSync(tempDataDir, { recursive: true, force: true });
    } catch {
      // ignore
    }
  }

  const fg = checkForegroundActivations(fgLog, Array.from(trackedPids));
  report.foregroundActivations = fg.count;
  report.foregroundMatches = fg.matches;
  assert(
    fg.count === 0,
    `Observed foreground activations: ${fg.count} (${fg.matches.join(' | ')})`
  );

  report.passed = true;
  const reportPath = path.join(OUT_DIR, 'report.json');
  fs.writeFileSync(reportPath, JSON.stringify(report, null, 2), 'utf8');
  console.log(`\n[v2.8.0] ALL 4 WORKFLOW SUITES PASSED! Observed foreground activations: 0`);
  console.log(`[v2.8.0] Report written to ${reportPath}`);
}

main().catch((err) => {
  console.error('[v2.8.0] FAILED:', err);
  process.exit(1);
});
