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
  assertCleanLayout,
  setAppearance,
  waitForHttp,
  getFreePort,
} from './e2e-v340-phase3-companions-cloud.mjs';

const [reference, candidate] = process.argv.slice(2).map((s) => path.resolve(s));
const watcher = startForegroundWatcher(),
  tracked = new Set();
await watcher.ready;
async function measure(exe) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-layout-'));
  const port = await getFreePort(),
    url = 'http://127.0.0.1:' + port;
  const child = spawn(exe, [], {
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
  tracked.add(child.pid);
  let browser;
  const boxes = {},
    report = { layoutAudits: {} };
  try {
    await waitForHttp(url + '/json/version', 30000);
    browser = await chromium.connectOverCDP(url);
    const page = browser.contexts()[0].pages()[0];
    await page.waitForSelector('[data-row-profile-id]');
    const cdp = await page.context().newCDPSession(page);
    for (const theme of ['light', 'dark', 'warm']) {
      await setAppearance(page, theme);
      for (const scale of [1, 1.25, 1.5, 2]) {
        await cdp.send('Emulation.setDeviceMetricsOverride', {
          width: 860,
          height: 620,
          deviceScaleFactor: scale,
          mobile: false,
        });
        for (const [nav, id] of [
          ['windows', 'windows-search-input'],
          ['create', 'editor-name-input'],
          ['data', 'integrity-health-card'],
        ]) {
          if (nav === 'create') {
            await page.getByTestId('sidebar-create-btn').click();
            await page.getByTestId('quick-create-advanced-link').click();
          } else await page.locator('[data-nav=' + nav + ']').click();
          const target = page.getByTestId(id);
          await target.waitFor({ state: 'visible' });
          await page.waitForTimeout(320);
          const key = [theme, scale, nav].join('/');
          await assertCleanLayout(page, key, report);
          const rect = await target.boundingBox();
          assert(rect && rect.width > 0 && rect.height > 0, key);
          boxes[key] = Object.values(rect).map(Math.round);
          assert(Math.abs((await page.evaluate(() => devicePixelRatio)) - scale) < 1e-4);
        }
      }
      await page.locator('[data-nav=windows]').click();
      await page.waitForSelector('[data-row-profile-id]');
    }
    await invoke(page, 'window_close').catch(() => {});
    return boxes;
  } finally {
    if (browser) await browser.close().catch(() => {});
    if (child.exitCode === null) child.kill();
    await new Promise((r) => setTimeout(r, 600));
    try {
      fs.rmSync(dir, { force: true, recursive: true, maxRetries: 6 });
    } catch {}
  }
}
try {
  const previous = await measure(reference),
    current = await measure(candidate);
  assert.deepEqual(current, previous);
  console.log(
    'PASS',
    Object.keys(current).length,
    'matching layout anchors, 860x620, 3 themes, 4 scales'
  );
} finally {
  const fg = await watcher.stopAndCount(tracked);
  console.log('Observed foreground activations: ' + fg.count);
  assert.equal(fg.count, 0);
}
