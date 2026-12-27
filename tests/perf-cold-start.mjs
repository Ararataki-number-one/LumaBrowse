import { chromium } from 'playwright';
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { getFreePort, startForegroundWatcher, invoke } from './e2e-v340-phase3-companions-cloud.mjs';
const exe = path.resolve(process.argv[2]),
  out = path.resolve(process.argv[3]),
  runs = Number(process.argv[4] || 20);
const watcher = startForegroundWatcher(),
  pids = new Set(),
  sleep = (ms) => new Promise((r) => setTimeout(r, ms));
await watcher.ready;
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-cold-'));
const reference = process.argv[5] ? path.resolve(process.argv[5]) : null;
const prior = { unit: 'ms', empty: [], scale: [], bootstrap: [], marks: [] };
const candidate = { unit: 'ms', empty: [], scale: [], bootstrap: [], marks: [] };
async function launch(dir, kind, report = candidate, program = exe) {
  const port = await getFreePort(),
    start = performance.now();
  const child = spawn(program, [], {
    windowsHide: true,
    cwd: path.dirname(program),
    stdio: 'ignore',
    env: {
      ...process.env,
      LUMA_DATA_DIR: dir,
      LUMA_TEST_CDP_PORT: String(port),
      LUMA_TEST_BACKGROUND: '1',
    },
  });
  pids.add(child.pid);
  let browser;
  try {
    const address = 'http://127.0.0.1:' + port;
    while (true) {
      try {
        if ((await fetch(address + '/json/version')).ok) break;
      } catch {}
      if (performance.now() - start > 20000) throw Error('CDP timeout');
      await sleep(10);
    }
    browser = await chromium.connectOverCDP(address);
    const page = browser.contexts()[0].pages()[0] || (await browser.contexts()[0].waitForEvent('page'));
    await page.waitForFunction(
      () =>
        document.querySelector(
          '[data-testid=windows-table] tbody tr,[data-testid=virtual-table-body] .luma-vtable-row'
        ) && document.querySelector('[data-testid=windows-search-input]'),
      null,
      { timeout: 20000 }
    );
    const elapsed = Math.round(performance.now() - start);
    if (kind === 'seed') {
      const boot = await invoke(page, 'get_bootstrap_state');
      for (const count of [500, 499])
        await invoke(page, 'save_profile', {
          id: 0,
          count,
          config: { ...boot.prefs.quick, name: 'scale', proxy: '' },
        });
      await sleep(500);
    } else {
      report[kind].push(elapsed);
      const detail = await page.evaluate(() => ({
        calls: window.__LUMA_PERF__?.bootstrapFetchCalls,
        js: performance
          .getEntriesByType('resource')
          .filter((r) => r.name.endsWith('.js'))
          .map((r) => r.name.split('/').pop()),
      }));
      report.marks.push(detail);
      console.log(kind, elapsed);
      if (kind === 'scale' && report.scale.length === 1) {
        report.bootstrap = await page.evaluate(async () => {
          let results = [];
          for (let i = 0; i < 30; i++) {
            const t = performance.now(),
              boot = await window.__TAURI_INTERNALS__.invoke('get_bootstrap_state');
            if (boot.profiles.length !== 1000) throw Error('seed');
            results.push(performance.now() - t);
          }
          return results;
        });
      }
    }
  } finally {
    if (browser) await browser.close();
    child.kill();
    await sleep(380);
  }
}
try {
  const seed = path.join(tmp, 'seed');
  await launch(seed, 'seed', prior, reference ?? exe);
  for (let i = 0; i < runs; i++) {
    for (const kind of ['empty', 'scale']) {
      const pair = reference
        ? [
            [prior, reference],
            [candidate, exe],
          ]
        : [[candidate, exe]];
      if (i % 2) pair.reverse();
      for (const [report, program] of pair) {
        const dir = path.join(tmp, kind + i + (report === prior ? '-old' : '-new'));
        fs.mkdirSync(dir);
        if (kind === 'scale')
          fs.copyFileSync(path.join(seed, 'lumabrowse.redb'), path.join(dir, 'lumabrowse.redb'));
        await launch(dir, kind, report, program);
        try {
          fs.rmSync(dir, { recursive: true, force: true, maxRetries: 4 });
        } catch {}
      }
    }
  }
} finally {
  const fg = await watcher.stopAndCount(pids);
  for (const [report, file] of reference
    ? [
        [prior, out + '.baseline.json'],
        [candidate, out],
      ]
    : [[candidate, out]]) {
    report.foregroundActivations = fg.count;
    console.log('Observed foreground activations: ' + fg.count);
    for (const key of ['empty', 'scale', 'bootstrap']) {
      const a = [...report[key]].sort((a, b) => a - b);
      console.log(key, a.length, a[Math.ceil(0.5 * a.length) - 1], a[Math.ceil(0.95 * a.length) - 1]);
    }
    fs.mkdirSync(path.dirname(out), { recursive: true });
    fs.writeFileSync(file, JSON.stringify(report, null, 2));
  }
  try {
    fs.rmSync(tmp, { recursive: true, force: true, maxRetries: 4 });
  } catch {
    console.warn('Fixture cleanup pending');
  }
  if (fg.count) throw Error('foreground activation');
}
