// Real packaged WebView. Only counters and timings leave the page.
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
  await page.waitForTimeout(1200);
  const counts = () =>
    page.evaluate(() => ({
      renders: window.__LUMA_PERF__.tableRenders,
      bootstrap: window.__LUMA_PERF__.bootstrapFetchCalls,
    }));
  const before = await counts();
  for (let id = 1; id <= 100; id++) {
    await invoke(page, 'plugin:event|emit', {
      event: 'activity-logged',
      payload: { id, at: 1, level: 'info', message: 'synthetic', detail: '' },
    });
  }
  await page.waitForTimeout(450);
  const after = await counts();
  report.tableCommits = after.renders - before.renders;
  report.bootstrapDelta = after.bootstrap - before.bootstrap;
  report.events = 100;
  console.log(report);
  if (process.argv[4] !== '--baseline') {
    assert.equal(report.tableCommits, 0);
    assert.equal(report.bootstrapDelta, 0);
  }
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
