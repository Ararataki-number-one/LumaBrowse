// Real packaged WebView. Only counters and timings leave the page.
import { assertMinimized } from './minimized-window.mjs';
import { chromium } from 'playwright';
import assert from 'node:assert/strict';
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
const exe = path.resolve(process.argv[2]),
  out = path.resolve(process.argv[3]);
const watcher = startForegroundWatcher(),
  tracked = new Set();
await watcher.ready;
const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-live-'));
const report = {};
let app, browser;
try {
  const port = await getFreePort(),
    url = 'http://127.0.0.1:' + port;
  app = spawn(exe, [], {
    cwd: path.dirname(exe),
    windowsHide: true,
    stdio: 'ignore',
    env: {
      ...process.env,
      LUMA_DATA_DIR: dir,
      LUMA_TEST_BACKGROUND: '1',
      LUMA_TEST_CDP_PORT: String(port),
    },
  });
  tracked.add(app.pid);
  await waitForHttp(url + '/json/version', 30000);
  browser = await chromium.connectOverCDP(url);
  const page = browser.contexts()[0].pages()[0];
  await page.setViewportSize({ width: 1380, height: 860 });
  await page.waitForSelector('[data-row-profile-id]');
  await page.evaluate(() => {
    window.__taskSpans = [];
    const obs = new PerformanceObserver((entries) => {
      for (const t of entries.getEntries()) window.__taskSpans.push([t.startTime, t.duration]);
    });
    obs.observe({ type: 'longtask', buffered: true });
  });
  await page.waitForTimeout(4200);
  Object.assign(
    report,
    await page.evaluate(() => {
      const spans = performance.getEntriesByName('luma-preload');
      return {
        initial: window.__LUMA_PERF__.bootstrapFetchCalls,
        preload: window.__LUMA_PRELOAD__,
        longTasks: window.__taskSpans.filter(([s, d]) =>
          spans.some((t) => s < t.startTime + t.duration && s + d > t.startTime)
        ).length,
      };
    })
  );
  console.log(report);
  assert.equal(report.initial, 1);
  assert(report.preload.peak <= 2 && report.preload.early <= 2);
  assert.equal(report.preload.failed, 0);
  const boot = await invoke(page, 'get_bootstrap_state');
  async function seed(n) {
    while (n) {
      const count = Math.min(500, n);
      await invoke(page, 'save_profile', {
        id: 0,
        count,
        config: { ...boot.prefs.quick, name: 'sample-window', proxy: '' },
      });
      n -= count;
    }
  }
  await seed(999);
  await page.waitForFunction(() =>
    document.querySelector('[data-testid=tab-all]').textContent.includes('1000')
  );
  await page.waitForTimeout(400);
  const before = await page.evaluate(() => structuredClone(window.__LUMA_PERF__));
  await page.locator('[data-testid^=fav-star-btn-]').first().click();
  await page.waitForTimeout(350);
  const after = await page.evaluate(() => structuredClone(window.__LUMA_PERF__));
  report.favoriteBootstrap = after.bootstrapFetchCalls - before.bootstrapFetchCalls;
  report.rowsChanged = Object.keys(after.pagedRows).filter(
    (k) => after.pagedRows[k] !== before.pagedRows[k]
  ).length;
  assert.equal(report.favoriteBootstrap, 0);
  assert.equal(report.rowsChanged, 1);
  const priorNotes = await page.evaluate(() => ({ ...window.__LUMA_PERF__.pagedRows }));
  await page.getByTestId('inline-note-cell-1').click();
  const note = page.getByTestId('inline-note-input-1');
  await note.fill('local benchmark note');
  await note.press('Escape');
  await page.waitForTimeout(200);
  const notes = await page.evaluate(() => ({ ...window.__LUMA_PERF__.pagedRows }));
  report.unrelatedNoteRenders = Object.keys(priorNotes).filter(
    (id) => id !== '1' && notes[id] !== priorNotes[id]
  ).length;
  assert.equal(report.unrelatedNoteRenders, 0);
  await page.getByTestId('sort-field-select').click();
  await page.locator('[role=option]').first().waitFor({ timeout: 4000 });
  await page.keyboard.press('Escape');
  await page.getByRole('button', { name: '排列运行窗口' }).click();
  await page.locator('[role=menuitem]').first().waitFor({ timeout: 4000 });
  await page.keyboard.press('Escape');
  await page.getByTestId('virtual-scroll-toggle').click();
  await page.getByTestId('virtual-table-body').waitFor();
  await page.waitForTimeout(500);
  await page.getByTestId('sort-col-name').click();
  await page.waitForTimeout(300);
  report.search = await page.evaluate(async () => {
    const el = document.querySelector('[data-testid=windows-search-input]');
    const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
    const samples = [],
      frames = [],
      sort = window.__LUMA_PERF__.sortRuns;
    for (let i = 0; i < 30; i++) {
      const query = i % 2 ? '' : 'sample-window',
        expected = i % 2 ? '1000' : '999';
      const t = performance.now();
      set.call(el, query);
      el.dispatchEvent(new Event('input', { bubbles: true }));
      while (
        document.querySelector('[data-testid=virtual-table-body]')?.dataset.virtualTotal !== expected
      ) {
        if (performance.now() - t > 1000) throw Error('wrong search total');
        await new Promise((resolve) => setTimeout(resolve, 0));
      }
      if (
        query &&
        !document.querySelector('[data-testid=virtual-table-body]').innerText.includes(query)
      )
        throw Error('wrong visible row');
      samples.push(performance.now() - t);
      await new Promise(requestAnimationFrame);
      frames.push(performance.now() - t);
      await new Promise((resolve) => setTimeout(resolve, 35));
    }
    return {
      samples,
      p95: samples.slice().sort((a, b) => a - b)[28],
      nextFrameP95: frames.sort((a, b) => a - b)[28],
      extraSorts: window.__LUMA_PERF__.sortRuns - sort,
    };
  });
  assert.equal(report.search.extraSorts, 0);
  await seed(2000);
  await page.waitForFunction(
    () => document.querySelector('[data-testid=virtual-table-body]')?.dataset.virtualTotal === '3000'
  );
  report.scroll3000 = await page.evaluate(async () => {
    const el = document.querySelector('[data-testid=virtual-table-body]');
    const frames = [];
    let prev = null,
      max = 0;
    for (let i = 0; i < 320; i++) {
      const t = await new Promise(requestAnimationFrame);
      if (prev !== null) frames.push(t - prev);
      prev = t;
      el.scrollTop = i * 50;
      max = Math.max(max, document.querySelectorAll('.luma-vtable-row').length);
    }
    return {
      mounted: max,
      p95: frames.sort((a, b) => a - b)[Math.ceil(0.95 * frames.length) - 1],
      over50: frames.filter((x) => x > 50).length,
    };
  });
  await page.click('[data-nav=data]');
  await page.getByTestId('data-tab-backup').click();
  await page.getByTestId('lpenv-select-profile-1').waitFor();
  await page.waitForTimeout(800);
  report.select3000 = await page.evaluate(async () => {
    const panel = document.querySelector('[data-testid=lpenv-export-panel]'),
      buttons = [...panel.querySelectorAll('button')];
    const samples = [];
    for (let i = 0; i < 30; i++) {
      const label = i % 2 ? '清空' : '全选',
        num = i % 2 ? 0 : 3000;
      const btn = buttons.find((b) => b.textContent.trim() === label);
      const t = performance.now();
      btn.click();
      while (!panel.textContent.includes('已选 ' + num + ' / 3000')) {
        if (performance.now() - t > 1000) throw Error('wrong selection total');
        await new Promise((resolve) => setTimeout(resolve, 0));
      }
      samples.push(performance.now() - t);
      await new Promise(requestAnimationFrame);
    }
    return {
      p95: samples.sort((a, b) => a - b)[28],
      mounted: panel.querySelectorAll('[data-testid^=lpenv-select-profile-]').length,
    };
  });
  await invoke(page, 'batch_save_accounts', {
    inputs: Array.from({ length: 120 }, (_, i) => ({
      profileId: i + 1,
      platform: 'offline',
      url: 'https://example.test/',
      username: 'fixture' + i,
      password: 'local-only',
      totpSecret: 'JBSWY3DPEHPK3PXP',
      note: '',
    })),
  });
  await page.waitForTimeout(450);
  await page.click('[data-nav=accounts]');
  await page.waitForSelector('[data-testid^=totp-code-]');
  report.totpStart = await page.evaluate(() => window.__LUMA_PERF__.totpBatches);
  await page.waitForTimeout(60000);
  report.totpBatches60s =
    1 + (await page.evaluate(() => window.__LUMA_PERF__.totpBatches)) - report.totpStart;
  assert(report.totpBatches60s <= 3);
  console.log(report);
  assert(report.scroll3000.mounted <= 25 && report.scroll3000.p95 <= 20);
  assert(report.select3000.p95 <= 20 && report.search.p95 <= 16.7);
  assert.equal(report.longTasks, 0);
  // Reload with the correct prediction and then an intentionally stale one.
  // Rust preferences win in both cases. Exercise real visibility transitions
  // without activating a window (the native background hook vetoes activation).
  const prefs = (await invoke(page, 'get_bootstrap_state')).prefs;
  await invoke(page, 'save_prefs', { prefs: { ...prefs, perPage: 0 } });
  for (const prediction of ['1', '0']) {
    await page.evaluate((value) => localStorage.setItem('luma.virtual', value), prediction);
    await page.reload();
    await page.waitForSelector('[data-testid=virtual-table-body] [data-row-profile-id]');
    assert.equal(await page.evaluate(() => window.__LUMA_PERF__.bootstrapFetchCalls), 1);
    assert.equal(await page.evaluate(() => localStorage.getItem('luma.virtual')), '1');
  }
  await invoke(page, 'window_minimize');
  // CDP can emulate visibility. Verify native iconification and resume
  // externally, including a grace period for idle suspension.
  assertMinimized(app.pid);
  await new Promise((resolve) => setTimeout(resolve, 10000));
  assertMinimized(app.pid, true);
  await page.waitForFunction(() => !document.hidden, null, { polling: 100, timeout: 4000 });
  await page.waitForSelector('[data-testid=windows-search-input]');
  await page.evaluate(() => new Promise((resolve) => requestAnimationFrame(() => resolve(true))));
  report.restored = true;
  report.passed = true;
} finally {
  if (browser) await browser.close().catch(() => {});
  if (app) app.kill();
  const fg = await watcher.stopAndCount(tracked);
  report.foregroundActivations = fg.count;
  console.log('Observed foreground activations: ' + fg.count);
  fs.mkdirSync(path.dirname(out), { recursive: true });
  fs.writeFileSync(out, JSON.stringify(report, null, 2));
  try {
    fs.rmSync(dir, { force: true, recursive: true, maxRetries: 5 });
  } catch {}
  assert.equal(fg.count, 0);
}
