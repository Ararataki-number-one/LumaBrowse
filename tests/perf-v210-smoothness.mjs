/**
 * LumaBrowse v2.10.0 Zero-Latency Optimistic UI, Global Running Quick-Control & Batch Progress Pill Suite
 *
 * Strictly executes under LUMA_TEST_BACKGROUND=1 + WinSta0\LumaBrowseBg + Watch-Foreground.ps1
 * with Observed foreground activations: 0.
 *
 * Covers:
 *   Suite 1: 504-Profile Zero-Latency Optimistic UI (Fav Star, 7-Color Dot, Inline Note, Inline Tag,
 *            Trash/Restore) — asserts click-to-DOM P95 < 25ms, get_bootstrap_state delta === 0,
 *            and illegal empty-name automatic optimistic rollback!
 *   Suite 2: Global Running-Windows Quick-Control Popover (2 real Fingerprint-Chromium 148 instances,
 *            cross-page control from ProxiesPage: live rows, Grid Arrange, Close All + Light/Dark shots)
 *   Suite 3: Non-Blocking Floating Batch Progress Pill (live & done states + pagination non-overlap check)
 */

import fs from 'node:fs';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { spawn, spawnSync } from 'node:child_process';
import { chromium } from 'playwright';

const ROOT = process.cwd();
const OUT_DIR = path.join(process.env.LUMA_QA_ROOT || path.join(ROOT, 'artifacts'), 'v2.10.0-qa');
fs.mkdirSync(OUT_DIR, { recursive: true });

function parseArgs() {
  const args = process.argv.slice(2);
  let exePath = path.join(os.tmpdir(), 'LumaBrowse-v210-qa', 'LumaBrowse.exe');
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
      const a = s.address();
      s.close(() => resolve(a.port));
    });
    s.on('error', reject);
  });
}

async function waitForHttp(url, timeoutMs = 25000) {
  const start = Date.now();
  while (Date.now() - start < timeoutMs) {
    try {
      const res = await fetch(url);
      if (res.ok) return await res.json();
    } catch {}
    await new Promise((r) => setTimeout(r, 200));
  }
  throw new Error(`Timeout waiting for ${url}`);
}

async function waitForCondition(fn, timeoutMs = 20000, intervalMs = 100, label = 'condition') {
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
      const pidSet = new Set(trackedPids.filter(Boolean).map(String));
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

function forceKillPid(pid) {
  if (!pid) return;
  spawnSync('taskkill', ['/F', '/T', '/PID', String(pid)], { stdio: 'ignore', windowsHide: true });
}

function assert(cond, msg) {
  if (!cond) throw new Error(`Assertion failed: ${msg}`);
}

function percentile(values, p) {
  const sorted = [...values].sort((a, b) => a - b);
  if (sorted.length === 0) return 0;
  const idx = Math.min(sorted.length - 1, Math.ceil((p / 100) * sorted.length) - 1);
  return Number(sorted[idx].toFixed(2));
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

  const watcher = startForegroundWatcher();
  await watcher.ready;
  const trackedPids = new Set();
  const tempDataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-v210-smooth-'));

  const report = {
    version: '2.10.0',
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
    console.log(`[v2.10.0] Launching ${exePath} with LUMA_DATA_DIR=${tempDataDir}`);
    app = await launchApp(exePath, tempDataDir, trackedPids);
    const { page } = app;

    // =========================================================================
    // SUITE 1: 504-Profile Zero-Latency Optimistic UI + 0 Bootstrap Reload + Rollback
    // =========================================================================
    console.log('[Suite 1] Seeding 504 profiles & measuring optimistic UI latency...');
    const initBoot = await invoke(page, 'get_bootstrap_state');
    let remaining = Math.max(0, 504 - initBoot.profiles.length);
    if (remaining > 0) {
      const fpTpl = await invoke(page, 'generate_fingerprint', {
        os: 'windows',
        current: null,
        scope: 'all',
        alignKernelMajor: '148',
      });
      while (remaining > 0) {
        const chunk = Math.min(500, remaining);
        await invoke(page, 'save_profile', {
          id: 0,
          count: chunk,
          config: {
            ...initBoot.prefs.quick,
            name: '矩阵环境',
            note: 'v2.10 乐观压测',
            proxy: '',
            home: '',
            pages: [],
            fingerprint: fpTpl,
          },
        });
        remaining -= chunk;
      }
    }
    await waitForCondition(
      async () =>
        page.evaluate(() => {
          const text = document.body?.innerText || '';
          return text.includes('总计 504 个窗口') || /全部窗口\s*\(?504\)?/.test(text);
        }),
      15000,
      150,
      'UI loaded 504 profiles'
    );
    await page.waitForTimeout(500);

    // Snapshot bootstrapFetchCalls baseline BEFORE high-frequency optimistic operations!
    const bootstrapBefore = await page.evaluate(
      () => window.__LUMA_PERF__?.bootstrapFetchCalls ?? 0
    );

    const latenciesMs = [];

    // 1A. Favorite star x4 rapid toggles in standard table at 504-profile scale
    for (let i = 0; i < 4; i++) {
      const ms = await page.evaluate(
        () =>
          new Promise((resolve, reject) => {
            const btn = document.querySelector('[data-testid="fav-star-btn-1"]');
            if (!btn) return reject(new Error('fav-star-btn-1 missing'));
            const before = btn.getAttribute('data-fav');
            const t0 = performance.now();
            const obs = new MutationObserver(() => {
              if (btn.getAttribute('data-fav') !== before) {
                obs.disconnect();
                resolve(performance.now() - t0);
              }
            });
            obs.observe(btn, { attributes: true, attributeFilter: ['data-fav'] });
            btn.click();
            setTimeout(() => {
              obs.disconnect();
              reject(new Error('fav-star-btn-1 mutation timeout'));
            }, 2000);
          })
      );
      latenciesMs.push(ms);
      await page.waitForTimeout(80);
    }

    // 1B. 7-Color dot switches x2 (color 3 -> color 5)
    for (const colorId of [3, 5]) {
      await page.locator('[data-testid="color-dot-btn-1"]').click();
      await page.locator(`[data-testid="color-dot-opt-${colorId}"]`).waitFor({ state: 'visible', timeout: 4000 });
      const ms = await page.evaluate(
        (cid) =>
          new Promise((resolve, reject) => {
            const trigger = document.querySelector('[data-testid="color-dot-btn-1"]');
            const opt = document.querySelector(`[data-testid="color-dot-opt-${cid}"]`);
            if (!trigger || !opt) return reject(new Error('color dot trigger/opt missing'));
            const t0 = performance.now();
            const obs = new MutationObserver(() => {
              if (trigger.getAttribute('data-color-id') === String(cid)) {
                obs.disconnect();
                resolve(performance.now() - t0);
              }
            });
            obs.observe(trigger, { attributes: true, attributeFilter: ['data-color-id'] });
            opt.click();
            setTimeout(() => {
              obs.disconnect();
              reject(new Error(`color dot ${cid} mutation timeout`));
            }, 2000);
          }),
        colorId
      );
      latenciesMs.push(ms);
      await page.waitForTimeout(80);
    }

    // 1C. Inline note update
    await page.locator('[data-testid="inline-note-cell-1"]').click();
    const noteInput = page.locator('[data-testid="inline-note-input-1"]');
    await noteInput.waitFor({ state: 'visible', timeout: 4000 });
    await noteInput.fill('v2.10零延迟乐观备注');
    const noteMs = await page.evaluate(
      () =>
        new Promise((resolve, reject) => {
          const inp = document.querySelector('[data-testid="inline-note-input-1"]');
          const row = document.querySelector('tr[data-row-profile-id="1"]');
          if (!inp || !row) return reject(new Error('note input/row missing'));
          const t0 = performance.now();
          const obs = new MutationObserver(() => {
            const cell = document.querySelector('[data-testid="inline-note-cell-1"]');
            if (cell && cell.textContent?.includes('v2.10零延迟乐观备注')) {
              obs.disconnect();
              resolve(performance.now() - t0);
            }
          });
          obs.observe(row, { childList: true, subtree: true, characterData: true });
          inp.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
          setTimeout(() => {
            obs.disconnect();
            reject(new Error('inline note DOM update timeout'));
          }, 2000);
        })
    );
    latenciesMs.push(noteMs);
    await page.waitForTimeout(100);

    // 1D. Inline tag creation
    await page.locator('[data-testid="inline-tags-cell-1"]').click();
    const tagInput = page.locator('[data-testid="inline-tag-create-input"]');
    await tagInput.waitFor({ state: 'visible', timeout: 4000 });
    await tagInput.fill('极速乐观');
    const tagMs = await page.evaluate(
      () =>
        new Promise((resolve, reject) => {
          const inp = document.querySelector('[data-testid="inline-tag-create-input"]');
          const cell = document.querySelector('[data-testid="inline-tags-cell-1"]');
          if (!inp || !cell) return reject(new Error('tag input/cell missing'));
          const t0 = performance.now();
          const obs = new MutationObserver(() => {
            if (cell.textContent?.includes('极速乐观')) {
              obs.disconnect();
              resolve(performance.now() - t0);
            }
          });
          obs.observe(cell, { childList: true, subtree: true, characterData: true });
          inp.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
          setTimeout(() => {
            obs.disconnect();
            reject(new Error('inline tag DOM update timeout'));
          }, 2000);
        })
    );
    latenciesMs.push(tagMs);
    await page.keyboard.press('Escape');
    await page.waitForTimeout(150);

    // 1E. Soft-delete Profile 3 to Trash & Restore optimistically (0 full bootstrap!)
    await page.locator('tr[data-row-profile-id="3"]').click({ button: 'right' });
    await page.locator('[data-testid="ctx-item-trash"]').click();
    await page.locator('[data-testid="delete-confirm-ok-btn"]').click();
    await waitForCondition(
      async () => page.evaluate(() => (document.querySelector('[data-testid="tab-trash"]')?.textContent || '').includes('1')),
      5000,
      50,
      'trash count 1 optimistically'
    );
    await page.locator('[data-testid="tab-trash"]').click();
    await page.locator('[data-testid="restore-profile-btn-3"]').waitFor({ state: 'visible', timeout: 5000 });
    await page.locator('[data-testid="restore-profile-btn-3"]').click();
    await waitForCondition(
      async () => page.evaluate(() => (document.querySelector('[data-testid="tab-trash"]')?.textContent || '').includes('0')),
      5000,
      50,
      'trash count 0 after restore'
    );
    await page.locator('[data-testid="tab-all"]').click();
    await page.waitForTimeout(150);

    // 1F. Also measure Favorite Star toggle in 504-profile Virtual Scroll mode
    await page.locator('[data-testid="virtual-scroll-toggle"]').click();
    await page.locator('[data-testid="virtual-table-shell"]').waitFor({ state: 'visible', timeout: 6000 });
    await page.waitForTimeout(200);
    const vFavMs = await page.evaluate(
      () =>
        new Promise((resolve, reject) => {
          const btn = document.querySelector('[data-testid="fav-star-btn-1"]');
          if (!btn) return reject(new Error('virtual fav-star-btn-1 missing'));
          const before = btn.getAttribute('data-fav');
          const t0 = performance.now();
          const obs = new MutationObserver(() => {
            if (btn.getAttribute('data-fav') !== before) {
              obs.disconnect();
              resolve(performance.now() - t0);
            }
          });
          obs.observe(btn, { attributes: true, attributeFilter: ['data-fav'] });
          btn.click();
          setTimeout(() => {
            obs.disconnect();
            reject(new Error('virtual fav mutation timeout'));
          }, 2000);
        })
    );
    latenciesMs.push(vFavMs);

    // Wait 700ms (well past 90ms debounce!) to verify ZERO full get_bootstrap_state reload fired!
    await page.waitForTimeout(700);
    const bootstrapAfter = await page.evaluate(
      () => window.__LUMA_PERF__?.bootstrapFetchCalls ?? 0
    );
    const bootstrapDelta = bootstrapAfter - bootstrapBefore;
    const p95Ms = percentile(latenciesMs, 95);
    assert(
      bootstrapDelta === 0,
      `Expected 0 get_bootstrap_state reloads during optimistic mutations, got ${bootstrapDelta}`
    );
    assert(p95Ms < 25, `Expected click-to-DOM P95 < 25ms, got ${p95Ms}ms (${JSON.stringify(latenciesMs)})`);

    // Switch back to paged view & prove illegal empty name triggers automatic optimistic rollback!
    await page.locator('[data-testid="virtual-scroll-toggle"]').click();
    await page.locator('[data-testid="inline-name-btn-1"]').waitFor({ state: 'visible', timeout: 5000 });
    const rollbacksBefore = await page.evaluate(
      () => window.__LUMA_PERF__?.optimisticRollbacks ?? 0
    );
    const origName = (await invoke(page, 'list_profiles')).find((p) => p.id === 1).config.name;
    await page.locator('[data-testid="inline-name-btn-1"]').click();
    const nameInp = page.locator('[data-testid="inline-name-input-1"]');
    await nameInp.waitFor({ state: 'visible', timeout: 4000 });
    await nameInp.fill('   ');
    await nameInp.press('Enter');
    await waitForCondition(
      async () =>
        page.evaluate((prev) => (window.__LUMA_PERF__?.optimisticRollbacks ?? 0) > prev, rollbacksBefore),
      5000,
      100,
      'optimistic rollback counter increment'
    );
    await page.waitForTimeout(250);
    const restoredNameInDom = await page
      .locator('tr[data-row-profile-id="1"]')
      .textContent();
    assert(
      restoredNameInDom && restoredNameInDom.includes(origName),
      `Expected rollback to restore original name "${origName}", got "${restoredNameInDom}"`
    );

    const shot1 = path.join(OUT_DIR, '01-optimistic-504-zero-reload.png');
    await page.screenshot({ path: shot1 });
    report.screenshots.push(shot1);

    report.suites.suite1_optimistic504 = {
      passed: true,
      profileCount: 504,
      samplesCount: latenciesMs.length,
      latenciesMs: latenciesMs.map((v) => Number(v.toFixed(2))),
      p95ClickToDomMs: p95Ms,
      bootstrapFetchCallsDelta: bootstrapDelta,
      rollbackTriggeredAndRestoredName: origName,
    };
    console.log('[Suite 1] PASS:', JSON.stringify(report.suites.suite1_optimistic504));

    // =========================================================================
    // SUITE 2: Global Running-Windows Quick-Control Popover (Cross-Page Real Chromium Control)
    // =========================================================================
    console.log('[Suite 2] Global Running-Windows Quick-Control Popover...');
    await invoke(page, 'open_profile', { id: 1 });
    await invoke(page, 'open_profile', { id: 2 });
    const runningPair = await waitForCondition(
      async () => {
        const b = await invoke(page, 'get_bootstrap_state');
        const list = (b.running || []).filter((r) => r.profileId === 1 || r.profileId === 2);
        return list.length === 2 ? list : null;
      },
      25000,
      250,
      '2 real Chromium instances running'
    );
    for (const s of runningPair) trackedPids.add(s.pid);

    // Navigate AWAY to ProxiesPage -> verify topbar running pill works globally across pages!
    await page.locator('[data-nav="proxies"]').click();
    const runPill = page.locator('[data-testid="topbar-running-pill"]');
    await runPill.waitFor({ state: 'visible', timeout: 8000 });
    const pillTxt = (await runPill.textContent()) || '';
    assert(pillTxt.includes('2 运行中'), `expected "2 运行中" pill, got "${pillTxt}"`);

    await runPill.click();
    const quickPop = page.locator('[data-testid="running-quick-control-popover"]');
    await quickPop.waitFor({ state: 'visible', timeout: 6000 });
    await page.locator('[data-testid="quick-run-row-1"]').waitFor({ state: 'visible', timeout: 4000 });
    await page.locator('[data-testid="quick-run-row-2"]').waitFor({ state: 'visible', timeout: 4000 });
    await page.waitForTimeout(300);

    const shot2Light = path.join(OUT_DIR, '02-running-quick-control-light.png');
    await page.screenshot({ path: shot2Light });
    report.screenshots.push(shot2Light);

    // Test Grid Arrange directly from ProxiesPage via Quick-Control Popover!
    await page.locator('[data-testid="quick-run-arrange-grid"]').click();
    await page.waitForTimeout(500);
    const rects = await invoke(page, 'list_running_window_rects', { ids: [1, 2] });
    assert(Array.isArray(rects) && rects.length === 2, `expected 2 arranged Win32 rects, got ${JSON.stringify(rects)}`);

    // Switch to Dark Mode and capture Dark Quick-Control Popover!
    await invoke(page, 'window_set_theme', { theme: 'dark' });
    await page.waitForTimeout(350);
    if (!(await quickPop.isVisible())) {
      await runPill.click();
      await quickPop.waitFor({ state: 'visible', timeout: 5000 });
    }
    await page.waitForTimeout(250);
    const shot2Dark = path.join(OUT_DIR, '03-running-quick-control-dark.png');
    await page.screenshot({ path: shot2Dark });
    report.screenshots.push(shot2Dark);

    // Test Close All directly from ProxiesPage Quick-Control Popover!
    await page.locator('[data-testid="quick-run-close-all"]').click();
    await waitForCondition(
      async () => (await invoke(page, 'get_bootstrap_state')).running.length === 0,
      15000,
      200,
      'all running Chromium instances closed via Quick-Control Popover'
    );
    await runPill.waitFor({ state: 'hidden', timeout: 6000 });
    await invoke(page, 'window_set_theme', { theme: 'light' });
    await page.waitForTimeout(250);

    report.suites.suite2_runningQuickControl = {
      passed: true,
      crossPageOrigin: 'proxies',
      runningCountShown: 2,
      arrangedRectsCount: rects.length,
      closedAllFromPopover: true,
    };
    console.log('[Suite 2] PASS:', JSON.stringify(report.suites.suite2_runningQuickControl));

    // =========================================================================
    // SUITE 3: Non-Blocking Floating Batch Progress Pill (Live + Done + Pagination Clearance)
    // =========================================================================
    console.log('[Suite 3] Non-Blocking Batch Progress Pill...');
    await invoke(page, 'batch_import_routes', {
      rawText: [
        'http://127.0.0.1:18991',
        'http://127.0.0.1:18992',
        'http://127.0.0.1:18993',
        'http://127.0.0.1:18994',
        'http://127.0.0.1:18995',
        'http://127.0.0.1:18996',
      ].join('\n'),
      group: '进度测试组',
    });
    await page.waitForTimeout(350);

    // Click 并发测速全部 -> capture live/done floating pill & verify zero pagination overlap
    const probeBtn = page.locator('button', { hasText: '并发测速全部' });
    await probeBtn.waitFor({ state: 'visible', timeout: 5000 });
    await probeBtn.click();

    const batchPill = page.locator('[data-testid="batch-progress-pill"]');
    await batchPill.waitFor({ state: 'visible', timeout: 8000 });
    await page.waitForTimeout(120);

    const shot3Live = path.join(OUT_DIR, '04-batch-progress-pill-live.png');
    await page.screenshot({ path: shot3Live });
    report.screenshots.push(shot3Live);

    // Wait for completion state (data-batch-status="done")
    await waitForCondition(
      async () => (await batchPill.getAttribute('data-batch-status')) === 'done',
      15000,
      100,
      'batch progress pill reaches done status'
    );
    const counterText = (await page.locator('[data-testid="batch-progress-counter"]').textContent()) || '';
    assert(counterText.includes('6 / 6'), `expected 6 / 6 counter, got "${counterText}"`);

    // Verify pill does NOT overlap table pagination bar
    const clearance = await page.evaluate(() => {
      const pill = document.querySelector('[data-testid="batch-progress-pill"]')?.getBoundingClientRect();
      const pag = document.querySelector('.border-t.border-hairline')?.getBoundingClientRect();
      if (!pill || !pag) return { ok: true, pillBottom: pill?.bottom ?? 0, pagTop: pag?.top ?? 9999 };
      return {
        ok: pill.bottom <= pag.top + 2,
        pillBottom: Math.round(pill.bottom),
        pagTop: Math.round(pag.top),
      };
    });
    assert(clearance.ok, `BatchProgressPill overlaps pagination: ${JSON.stringify(clearance)}`);

    const shot3Done = path.join(OUT_DIR, '05-batch-progress-pill-done.png');
    await page.screenshot({ path: shot3Done });
    report.screenshots.push(shot3Done);

    report.suites.suite3_batchProgressPill = {
      passed: true,
      finalCounter: counterText.trim(),
      paginationClearance: clearance,
    };
    console.log('[Suite 3] PASS:', JSON.stringify(report.suites.suite3_batchProgressPill));

    report.consoleErrors = app.consoleErrors;
    report.pageErrors = app.pageErrors;
    assert(app.consoleErrors.length === 0, `consoleErrors: ${app.consoleErrors.join('; ')}`);
    assert(app.pageErrors.length === 0, `pageErrors: ${app.pageErrors.join('; ')}`);
  } finally {
    if (app) {
      try {
        await app.browser.close();
      } catch {}
      forceKillPid(app.child.pid);
    }
    await new Promise((r) => setTimeout(r, 500));
    const fg = await watcher.stopAndCount(Array.from(trackedPids));
    report.foregroundActivations = fg.count;
    report.foregroundMatches = fg.matches;
    try {
      fs.rmSync(tempDataDir, { recursive: true, force: true });
    } catch {}
  }

  assert(
    report.foregroundActivations === 0,
    `Observed foreground activations: ${report.foregroundActivations} (${JSON.stringify(report.foregroundMatches)})`
  );
  report.passed = true;
  const reportPath = path.join(OUT_DIR, 'report.json');
  fs.writeFileSync(reportPath, JSON.stringify(report, null, 2), 'utf8');
  console.log(`\n[v2.10.0] ALL 3 SMOOTHNESS & UX SUITES PASSED! Observed foreground activations: 0`);
  console.log(`[v2.10.0] Report written to ${reportPath}`);
}

main().catch((err) => {
  console.error('[v2.10.0] FAILED:', err);
  process.exit(1);
});
