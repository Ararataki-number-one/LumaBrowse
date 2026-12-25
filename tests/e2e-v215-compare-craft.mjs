import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { chromium } from 'playwright';

const ROOT = path.resolve(import.meta.dirname, '..');
const OUT_DIR = path.join(ROOT, 'artifacts', 'v2.15.0-qa');
fs.mkdirSync(OUT_DIR, { recursive: true });

function parseArgs() {
  const args = process.argv.slice(2);
  let exePath = path.join(os.tmpdir(), 'LumaBrowse-v215-qa', 'LumaBrowse.exe');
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

async function waitForCondition(fn, timeoutMs = 20000, intervalMs = 120, label = 'condition') {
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
    120,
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
  const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-v215-compare-'));

  const report = {
    version: '2.15.0',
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
    console.log(`[v2.15.0] Launching ${exePath} for Fingerprint Compare, Empty States & A11y Craft E2E...`);
    app = await launchApp(exePath, dataDir, trackedPids);
    const { page } = app;

    // =========================================================================
    // SUITE 3A (before seeding proxies/accounts/extensions): Verify Empty States on Proxies/Accounts/Extensions
    // =========================================================================
    console.log('[Suite 3] Verifying Commercial Empty States (Proxies / Accounts / Extensions / Trash / Filtered)...');
    await page.click('[data-nav="proxies"]');
    await page.waitForSelector('[data-testid="proxies-empty-state"]', { timeout: 6000 });
    await page.click('[data-testid="proxies-empty-import-btn"]');
    await page.waitForSelector('[data-testid="proxy-batch-textarea"]', { timeout: 5000 });
    await page.keyboard.press('Escape');
    await page.waitForTimeout(150);

    await page.click('[data-nav="accounts"]');
    await page.waitForSelector('[data-testid="accounts-empty-state"]', { timeout: 6000 });
    await page.waitForTimeout(200);
    const shot5 = path.join(OUT_DIR, '05-empty-state-accounts-light.png');
    await page.screenshot({ path: shot5 });
    report.screenshots.push(shot5);
    await page.click('[data-testid="accounts-empty-add-btn"]');
    await page.waitForSelector('[data-testid="account-platform-input"]', { timeout: 5000 });
    await page.keyboard.press('Escape');
    await page.waitForTimeout(150);

    await page.click('[data-nav="extensions"]');
    await page.waitForSelector('[data-testid="extensions-empty-state"]', { timeout: 6000 });
    const extCtaVisible = await page.locator('[data-testid="extensions-empty-crx-btn"]').isVisible();
    if (!extCtaVisible) throw new Error('Extensions empty state CTA not visible');

    // Return to WindowsPage and check empty trash + filtered-empty CTA
    await page.click('[data-nav="windows"]');
    await page.waitForSelector('.luma-table-wrap', { timeout: 6000 });
    await page.click('[data-testid="tab-trash"]');
    await page.waitForSelector('[data-testid="windows-empty-trash"]', { timeout: 6000 });
    await page.click('[data-testid="tab-all"]');
    await page.waitForTimeout(150);

    await page.fill('[data-testid="windows-search-input"]', '肯定搜不到的随机关键字XYZ999');
    await page.waitForSelector('[data-testid="windows-empty-filtered"]', { timeout: 6000 });
    await page.click('[data-testid="empty-clear-filters-btn"]');
    await waitForCondition(
      () => page.evaluate(() => document.querySelectorAll('tr[data-row-profile-id]').length >= 1),
      5000,
      100,
      'empty-clear-filters-btn restored rows'
    );

    report.suites.suite3_emptyStates = {
      proxiesEmptyWithCta: true,
      accountsEmptyWithCta: true,
      extensionsEmptyWithCta: true,
      windowsTrashEmpty: true,
      windowsFilteredEmptyClearWorks: true,
    };
    console.log('[Suite 3] PASS:', JSON.stringify(report.suites.suite3_emptyStates));

    // =========================================================================
    // SUITE 1: Side-by-Side 46-Item Fingerprint Collision Detection & One-Click Re-Randomize
    // =========================================================================
    console.log('[Suite 1] Testing Dual-Window Fingerprint Collision Compare & One-Click Re-Randomize...');
    const boot0 = await invoke(page, 'get_bootstrap_state');
    const sharedFp = {
      ...boot0.profiles[0].config.fingerprint,
      os: 'windows',
      osVersion: '11',
      browserVersion: '148',
      seed: 99887766,
      macAddress: 'AA:BB:CC:DD:EE:01',
      deviceName: 'DESKTOP-COLLIDE01',
      screenWidth: 1920,
      screenHeight: 1080,
      timezone: 'Asia/Tokyo',
    };
    const sharedProxy = 'socks5://fpuser:FpCollideSecret!15@10.55.0.1:1080';

    const idsA = await invoke(page, 'save_profile', {
      id: 0,
      count: 1,
      config: {
        ...boot0.prefs.quick,
        name: '高危撞库窗 A',
        group: '碰撞核查组',
        tags: ['JP', 'Check'],
        proxy: sharedProxy,
        fingerprint: sharedFp,
      },
    });
    const idsB = await invoke(page, 'save_profile', {
      id: 0,
      count: 1,
      config: {
        ...boot0.prefs.quick,
        name: '高危撞库窗 B',
        group: '碰撞核查组',
        tags: ['JP', 'Check'],
        proxy: sharedProxy,
        fingerprint: sharedFp,
      },
    });
    const idA = idsA[0];
    const idB = idsB[0];

    // Stage an offline DPAPI cookie on Profile B to prove Re-Randomize preserves Cookies 100%!
    await invoke(page, 'import_profile_cookies', {
      profileId: idB,
      rawText: 'luma_keep_cookie=SURVIVE_RERANDOMIZE_215',
      defaultDomain: 'shop.test',
    });
    await invoke(page, 'inline_update_profile', { payload: { id: idA, favorite: true } });
    await page.waitForTimeout(450);

    // Select BOTH rows idA and idB via table row checkboxes -> verify `对比指纹` appears in bulk bar
    await page.click(`[data-testid="row-checkbox-${idA}"]`);
    await page.click(`[data-testid="row-checkbox-${idB}"]`);
    await page.waitForSelector('[data-testid="bulk-compare-fp-btn"]', { timeout: 5000 });
    await page.click('[data-testid="bulk-compare-fp-btn"]');
    await page.waitForSelector('[data-testid="fp-compare-modal"]', { timeout: 6000 });
    await page.waitForTimeout(220);

    const beforeMetrics = await page.evaluate(() => {
      const hdr = document.querySelector('[data-testid="fp-compare-risk-header"]');
      return {
        totalCollisions: Number(hdr?.getAttribute('data-collision-count') || 0),
        fpCollisions: Number(hdr?.getAttribute('data-fp-collision-count') || 0),
        score: Number(hdr?.getAttribute('data-isolation-score') || 0),
        proxyStatus: document.querySelector('[data-testid="fp-compare-row-proxy"]')?.getAttribute('data-status'),
        seedStatus: document.querySelector('[data-testid="fp-compare-row-seed"]')?.getAttribute('data-status'),
        macStatus: document.querySelector('[data-testid="fp-compare-row-mac"]')?.getAttribute('data-status'),
        deviceStatus: document.querySelector('[data-testid="fp-compare-row-device"]')?.getAttribute('data-status'),
      };
    });
    if (
      beforeMetrics.totalCollisions < 4 ||
      beforeMetrics.proxyStatus !== 'collision' ||
      beforeMetrics.seedStatus !== 'collision' ||
      beforeMetrics.macStatus !== 'collision' ||
      beforeMetrics.deviceStatus !== 'collision'
    ) {
      throw new Error(`Expected >=4 high-risk collisions before re-randomize: ${JSON.stringify(beforeMetrics)}`);
    }

    const shot1 = path.join(OUT_DIR, '01-fp-compare-collisions-light.png');
    await page.screenshot({ path: shot1 });
    report.screenshots.push(shot1);

    // Verify 3-mode filter works (`仅看碰撞项` -> only collision rows!)
    await page.locator('[data-testid="fp-compare-filter"] [role="tab"]', { hasText: '仅看碰撞项' }).click();
    await page.waitForTimeout(120);
    const collisionFilterCount = await page.evaluate(
      () => document.querySelectorAll('.luma-fp-compare-table tbody tr[data-status="collision"]').length
    );
    const nonCollisionInFilter = await page.evaluate(
      () => document.querySelectorAll('.luma-fp-compare-table tbody tr:not([data-status="collision"])').length
    );
    if (collisionFilterCount < 4 || nonCollisionInFilter !== 0) {
      throw new Error(`Collision filter mismatch: col=${collisionFilterCount} nonCol=${nonCollisionInFilter}`);
    }
    await page.locator('[data-testid="fp-compare-filter"] [role="tab"]', { hasText: '全部核心维度' }).click();
    await page.waitForTimeout(100);

    // Click One-Click Re-Randomize Profile B Fingerprint!
    await page.click('[data-testid="fp-compare-rerandomize-btn"]');
    await page.waitForSelector('[data-testid="fp-compare-rerandomized-badge"]', { timeout: 8000 });
    await page.waitForTimeout(250);

    const afterMetrics = await page.evaluate(() => {
      const hdr = document.querySelector('[data-testid="fp-compare-risk-header"]');
      return {
        totalCollisions: Number(hdr?.getAttribute('data-collision-count') || 0),
        fpCollisions: Number(hdr?.getAttribute('data-fp-collision-count') || 0),
        score: Number(hdr?.getAttribute('data-isolation-score') || 0),
        seedStatus: document.querySelector('[data-testid="fp-compare-row-seed"]')?.getAttribute('data-status'),
        macStatus: document.querySelector('[data-testid="fp-compare-row-mac"]')?.getAttribute('data-status'),
        deviceStatus: document.querySelector('[data-testid="fp-compare-row-device"]')?.getAttribute('data-status'),
      };
    });

    // Verify Profile B's name, project, proxy AND staged Cookie are 100% preserved!
    const bootAfter = await invoke(page, 'get_bootstrap_state');
    const profBAfter = bootAfter.profiles.find((p) => p.id === idB);
    const cookiesBAfter = await invoke(page, 'list_profile_cookies', { profileId: idB });
    const preservedAll =
      profBAfter?.config?.name === '高危撞库窗 B' &&
      profBAfter?.config?.group === '碰撞核查组' &&
      String(profBAfter?.proxyDisplay || '').includes('10.55.0.1:1080') &&
      (cookiesBAfter?.items || []).some((c) => c.name === 'luma_keep_cookie');

    if (
      afterMetrics.fpCollisions !== 0 ||
      afterMetrics.seedStatus !== 'diff' ||
      afterMetrics.macStatus !== 'diff' ||
      afterMetrics.deviceStatus !== 'diff' ||
      !preservedAll
    ) {
      throw new Error(`Re-randomize failed verification: after=${JSON.stringify(afterMetrics)} preserved=${preservedAll}`);
    }

    const shot2 = path.join(OUT_DIR, '02-fp-compare-resolved-light.png');
    await page.screenshot({ path: shot2 });
    report.screenshots.push(shot2);

    // Press Escape -> modal MUST close cleanly!
    await page.keyboard.press('Escape');
    await waitForCondition(
      () => page.evaluate(() => !document.querySelector('[data-testid="fp-compare-modal"]')),
      4000,
      100,
      'Escape closed FingerprintCompareModal'
    );

    // Dark mode screenshot of resolved comparison modal
    await page.keyboard.press('Control+Shift+D');
    await page.mouse.move(10, 10);
    await page.waitForTimeout(250);
    await page.click('[data-testid="bulk-compare-fp-btn"]');
    await page.waitForSelector('[data-testid="fp-compare-modal"]', { timeout: 5000 });
    await page.waitForTimeout(200);
    const shot3 = path.join(OUT_DIR, '03-fp-compare-resolved-dark.png');
    await page.screenshot({ path: shot3 });
    report.screenshots.push(shot3);
    await page.keyboard.press('Escape');
    await page.waitForTimeout(150);
    await page.keyboard.press('Control+Shift+D');
    await page.waitForTimeout(200);

    // Clear bulk selection
    await page.locator('[data-testid="bulk-action-bar"] button', { hasText: '取消' }).click();
    await page.waitForTimeout(150);

    report.suites.suite1_fingerprintCompare = {
      beforeMetrics,
      afterMetrics,
      collisionFilterCount,
      preservedNameGroupProxyCookie: preservedAll,
      escapeClosedCleanly: true,
    };
    console.log('[Suite 1] PASS:', JSON.stringify(report.suites.suite1_fingerprintCompare));

    // =========================================================================
    // SUITE 2: Single "重置筛选" Uniqueness Assertion (v2.14.0 P2 Closure)
    // =========================================================================
    console.log('[Suite 2] Verifying single unified "重置筛选" button with active Saved View...');
    await page.click('[data-testid="filter-popover-btn"]');
    await page.waitForSelector('[data-testid="qf-chip-favorite"]', { timeout: 5000 });
    await page.click('[data-testid="qf-chip-favorite"]');
    await page.keyboard.press('Escape');
    await page.waitForTimeout(150);
    await page.click('[data-testid="save-filter-btn"]');
    await page.fill('[data-testid="save-filter-name-input"]', '高优单重置视图');
    await page.keyboard.press('Enter');
    await page.waitForSelector('[data-testid="saved-filter-pill-高优单重置视图"]', { timeout: 6000 });
    await page.waitForTimeout(220);

    const resetBtnCount = await page.evaluate(() => {
      const els = [...document.querySelectorAll('button')];
      return els.filter((el) => {
        const style = window.getComputedStyle(el);
        const visible = style.display !== 'none' && style.visibility !== 'hidden' && el.offsetParent !== null;
        return visible && (el.textContent || '').replace(/\s+/g, '') === '重置筛选';
      }).length;
    });
    const shot4 = path.join(OUT_DIR, '04-single-reset-saved-view-light.png');
    await page.screenshot({ path: shot4 });
    report.screenshots.push(shot4);

    if (resetBtnCount !== 1) {
      throw new Error(`Expected exactly 1 visible "重置筛选" button, found ${resetBtnCount}`);
    }
    // Dismiss all transient top-center stacked toasts before clicking top-row delete button
    await page.mouse.move(10, 10);
    for (let i = 0; i < 4; i++) {
      const toastClose = page.locator('button[aria-label="关闭通知"]').first();
      if (!(await toastClose.isVisible().catch(() => false))) break;
      await toastClose.click().catch(() => {});
      await page.waitForTimeout(160);
    }
    await page.mouse.move(10, 10);
    await page.waitForTimeout(150);
    await page.click('[data-testid="saved-filter-delete-高优单重置视图"]');
    await page.click('[data-testid="reset-all-filters-btn"]');
    await page.waitForTimeout(150);

    report.suites.suite2_singleResetButton = { visibleResetFilterButtons: resetBtnCount };
    console.log('[Suite 2] PASS:', JSON.stringify(report.suites.suite2_singleResetButton));

    // =========================================================================
    // SUITE 4: Global A11y Audit (100% Accessible Button Names + Keyboard :focus-visible Ring)
    // =========================================================================
    console.log('[Suite 4] Auditing 100% button accessible names & keyboard :focus-visible ring...');
    const navKeys = ['windows', 'projects', 'proxies', 'accounts', 'extensions', 'kernels', 'api', 'data', 'settings'];
    const a11yViolations = [];
    let totalButtonsAudited = 0;

    for (const nk of navKeys) {
      await page.click(`[data-nav="${nk}"]`);
      await page.waitForTimeout(180);
      const res = await page.evaluate((pageKey) => {
        const btns = [...document.querySelectorAll('button')].filter((b) => {
          const st = window.getComputedStyle(b);
          return (
            st.display !== 'none' &&
            st.visibility !== 'hidden' &&
            b.offsetParent !== null &&
            b.getAttribute('tabindex') !== '-1'
          );
        });
        const bad = [];
        for (const b of btns) {
          const txt = (b.textContent || '').trim();
          const aria = (b.getAttribute('aria-label') || '').trim();
          const labelledBy = (b.getAttribute('aria-labelledby') || '').trim();
          if (!txt && !aria && !labelledBy) {
            bad.push({
              page: pageKey,
              testId: b.getAttribute('data-testid') || '',
              cls: b.className || '',
              title: b.getAttribute('title') || '',
            });
          }
        }
        return { count: btns.length, bad };
      }, nk);
      totalButtonsAudited += res.count;
      a11yViolations.push(...res.bad);
    }

    // Verify keyboard Tab produces visible :focus-visible outline on WindowsPage
    await page.click('[data-nav="windows"]');
    await page.waitForTimeout(180);
    await page.evaluate(() => {
      const first = document.querySelector('[data-testid="sidebar-create-btn"]');
      if (first) first.blur();
    });
    let focusVisibleCheck = null;
    for (let step = 0; step < 8; step++) {
      await page.keyboard.press('Tab');
      focusVisibleCheck = await page.evaluate(() => {
        const el = document.activeElement;
        if (!el || el.tagName !== 'BUTTON') return null;
        const cs = window.getComputedStyle(el);
        return {
          tag: el.tagName,
          matchesFocusVisible: el.matches(':focus-visible'),
          outlineStyle: cs.outlineStyle,
          outlineWidth: cs.outlineWidth,
          ariaLabel: el.getAttribute('aria-label') || (el.textContent || '').trim(),
        };
      });
      if (focusVisibleCheck?.matchesFocusVisible) break;
    }

    if (a11yViolations.length > 0) {
      throw new Error(`A11y unlabeled buttons found: ${JSON.stringify(a11yViolations)}`);
    }
    if (!focusVisibleCheck || !focusVisibleCheck.matchesFocusVisible || focusVisibleCheck.outlineStyle === 'none') {
      throw new Error(`Keyboard :focus-visible ring missing: ${JSON.stringify(focusVisibleCheck)}`);
    }

    report.suites.suite4_a11yAndFocusRing = {
      pagesAudited: navKeys.length,
      totalButtonsAudited,
      unlabeledButtonCount: a11yViolations.length,
      focusVisibleCheck,
    };
    console.log('[Suite 4] PASS:', JSON.stringify(report.suites.suite4_a11yAndFocusRing));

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
      await app.browser.close().catch(() => {});
      if (app.child && !app.child.killed) {
        app.child.kill('SIGTERM');
        await new Promise((r) => setTimeout(r, 700));
      }
    }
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
    throw new Error('v2.15.0 compare-craft E2E failed');
  }
  console.log('ALL v2.15.0 COMPARE, EMPTY-STATE & A11Y SUITES PASSED (0 errors, 0 foreground activations)!');
}

main().catch((err) => {
  console.error('FAIL:', err);
  process.exit(1);
});
