// Measure each manager and its WebView2 descendants separately.
import { assertMinimized } from './minimized-window.mjs';
import { chromium } from 'playwright';
import { spawn, execFileSync } from 'node:child_process';
import path from 'node:path';
import fs from 'node:fs';
import os from 'node:os';
import {
  startForegroundWatcher,
  invoke,
  waitForHttp,
  getFreePort,
} from './e2e-v340-phase3-companions-cloud.mjs';
const binaries = process.argv.slice(2, 4).map((x) => path.resolve(x));
if (binaries.length !== 2) throw Error('Supply baseline and candidate EXEs');
const watch = startForegroundWatcher(),
  tracked = new Set(),
  apps = [],
  sleep = (ms) => new Promise((r) => setTimeout(r, ms));
await watch.ready;
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-idle-'));
const output = path.resolve(process.argv[4] ?? 'artifacts/w3/idle.json');
const reverse = process.argv.includes('--reverse');
const report = { schema: 3, duration: 600, reverse, samples: [], results: [] };
function sample(rows) {
  const script = `
 $all=Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'"
 foreach($root in @(${apps.map((a) => a.child.pid).join(',')})){
   $ids=@($root)
   for($i=0;$i -lt 4;$i++){
     $ids+=@($all|Where-Object {$_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids}|ForEach-Object ProcessId)
   }
   $p=Get-Process -Id $ids -ErrorAction SilentlyContinue
   $cpu=@{}; $roles=@{}
   foreach($item in $all){if($item.ProcessId -in $ids){$role=[regex]::Match($item.CommandLine,"--type=([a-z-]+)").Groups[1].Value; if(!$role){$role="browser"};$roles[[string]$item.ProcessId]=$role}}
   foreach($item in $p){$cpu[[string]$item.Id]=$item.CPU}
   [pscustomobject]@{roles=$roles;cpu=$cpu;bytes=($p|Measure-Object PrivateMemorySize64 -Sum).Sum;processes=$p.Count}|ConvertTo-Json -Compress
 }`;
  const result = execFileSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', script], {
    windowsHide: true,
    encoding: 'utf8',
    timeout: 30000,
  })
    .trim()
    .split(/\r?\n/)
    .map((line) => JSON.parse(line));
  if (result.length !== 1 || result.some((r) => r.processes < 2))
    throw Error('Missing WebView2 process attribution');
  rows.push(result[0]);
  return result[0];
}
async function launch(exe, dir) {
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
  try {
    await waitForHttp(url + '/json/version', 30000);
    const browser = await chromium.connectOverCDP(url);
    const page = browser.contexts()[0].pages()[0];
    await page.waitForSelector('[data-row-profile-id]');
    const origin = await page.evaluate(() => performance.timeOrigin);
    return { child, browser, page, url, origin };
  } catch (e) {
    child.kill();
    throw e;
  }
}
try {
  const seed = await launch(binaries[0], tmp);
  try {
    const boot = await invoke(seed.page, 'get_bootstrap_state');
    for (const count of [500, 499])
      await invoke(seed.page, 'save_profile', {
        id: 0,
        count,
        config: { ...boot.prefs.quick, name: 'scale', proxy: '' },
      });
  } finally {
    await seed.browser.close();
    seed.child.kill();
    await sleep(800);
  }
  for (const i of reverse ? [1, 0] : [0, 1]) {
    const exe = binaries[i];
    const dir = path.join(tmp, String(i));
    fs.mkdirSync(dir);
    fs.copyFileSync(path.join(tmp, 'lumabrowse.redb'), path.join(dir, 'lumabrowse.redb'));
    const app = await launch(exe, dir);
    apps.push(app);
    const rows = [];
    report.samples[i] = rows;
    await app.page.waitForFunction(() =>
      document.querySelector('[data-testid=tab-all]').textContent.includes('1000')
    );
    await sleep(5000);
    sample(rows);
    await invoke(app.page, 'window_minimize');
    // Detach the CDP client for both observation windows. Its own activity
    // and debugger disconnect on suspension must not bias one side.
    await app.browser.close();
    await sleep(3000);
    assertMinimized(app.child.pid);
    const first = sample(rows),
      t = Date.now(),
      last = { ...first.cpu };
    let manager = 0,
      webview = 0;
    for (let j = 1; j <= 10; j++) {
      await sleep(Math.max(0, t + 60000 * j - Date.now()));
      const current = sample(rows);
      if (!(app.child.pid in current.cpu)) throw Error('Manager exited');
      for (const [pid, value] of Object.entries(current.cpu)) {
        const delta = Math.max(0, value - (last[pid] ?? 0));
        if (Number(pid) === app.child.pid) manager += delta;
        else webview += delta;
        last[pid] = value;
      }
      console.log(i ? 'candidate' : 'baseline', 'minute', j, manager, webview, current.bytes);
    }
    const result = (report.results[i] = {
      cpuSeconds: manager + webview,
      manager,
      webview,
      sampledPeakBytes: Math.max(...rows.map((r) => r.bytes)),
      lastBytes: rows.at(-1).bytes,
      minimizedPeakBytes: Math.max(...rows.slice(1).map((r) => r.bytes)),
      actualDurationMs: Date.now() - t,
    });
    if (app.child.exitCode !== null) throw Error('Manager exited before restore');
    assertMinimized(app.child.pid, true);
    app.browser = await chromium.connectOverCDP(app.url, { timeout: 10000 });
    app.page = app.browser.contexts()[0].pages()[0];
    await app.page.waitForFunction(
      () =>
        !document.hidden &&
        document.querySelector('[data-row-profile-id]') &&
        document.querySelector('[data-testid=windows-search-input]'),
      null,
      { polling: 100, timeout: 8000 }
    );
    const origin = await app.page.evaluate(
      () => new Promise((resolve) => requestAnimationFrame(() => resolve(performance.timeOrigin)))
    );
    if (app.child.exitCode !== null || origin !== app.origin)
      throw Error('Manager exited or page reloaded');
    result.restored = true;
    console.log('Restored original page', result);

    await invoke(app.page, 'window_close').catch(() => {});
    await app.browser.close().catch(() => {});
    await sleep(1000);
    if (app.child.exitCode === null) app.child.kill();
    apps.pop();
    await sleep(2000);
  }
  console.log(report.results);
} finally {
  for (const a of apps) {
    await a.browser.close().catch(() => {});
    a.child.kill();
  }
  const fg = await watch.stopAndCount(tracked);
  report.foregroundActivations = fg.count;
  console.log('Observed foreground activations: ' + fg.count);
  fs.mkdirSync(path.dirname(output), { recursive: true });
  fs.writeFileSync(output, JSON.stringify(report, null, 2));
  try {
    fs.rmSync(tmp, { recursive: true, force: true, maxRetries: 5 });
  } catch {}
  if (fg.count) throw Error('Foreground activation');
}
