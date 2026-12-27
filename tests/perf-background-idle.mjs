// Compare two hidden managers simultaneously. Count only their WebView2 descendants.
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
const report = { schema: 1, duration: 600, samples: [] };
function sample() {
  const script = `
 $all=Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'"
 foreach($root in @(${apps.map((a) => a.child.pid).join(',')})){
   $ids=@($root)
   for($i=0;$i -lt 4;$i++){
     $ids+=@($all|Where-Object {$_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids}|ForEach-Object ProcessId)
   }
   $p=Get-Process -Id $ids -ErrorAction SilentlyContinue
   [pscustomobject]@{cpu=($p|Measure-Object CPU -Sum).Sum;bytes=($p|Measure-Object PrivateMemorySize64 -Sum).Sum;processes=$p.Count}|ConvertTo-Json -Compress
 }`;
  const result = execFileSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', script], {
    windowsHide: true,
    encoding: 'utf8',
    timeout: 30000,
  })
    .trim()
    .split(/\r?\n/)
    .map((line) => JSON.parse(line));
  if (result.length !== 2 || result.some((r) => r.processes < 2))
    throw Error('Missing WebView2 process attribution');
  report.samples.push(result);
  return result;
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
    return { child, browser, page };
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
  for (const [i, exe] of binaries.entries()) {
    const dir = path.join(tmp, String(i));
    fs.mkdirSync(dir);
    fs.copyFileSync(path.join(tmp, 'lumabrowse.redb'), path.join(dir, 'lumabrowse.redb'));
    const app = await launch(exe, dir);
    apps.push(app);
    await app.page.waitForFunction(() =>
      document.querySelector('[data-testid=tab-all]').textContent.includes('1000')
    );
  }
  await sleep(5000);
  sample();
  for (const a of apps) await invoke(a.page, 'window_minimize');
  await sleep(3000);
  const start = sample(),
    t = Date.now();
  for (let i = 1; i <= 10; i++) {
    await sleep(Math.max(0, t + 60000 * i - Date.now()));
    sample();
    console.log('minute', i);
  }
  report.results = start.map((s, i) => ({
    cpuSeconds: report.samples.at(-1)[i].cpu - s.cpu,
    sampledPeakBytes: Math.max(...report.samples.map((row) => row[i].bytes)),
  }));
  report.actualDurationMs = Date.now() - t;
  console.log(report.results);
} finally {
  for (const a of apps) {
    await a.browser.close().catch(() => {});
    a.child.kill();
  }
  const fg = await watch.stopAndCount(tracked);
  report.foregroundActivations = fg.count;
  console.log('Observed foreground activations: ' + fg.count);
  fs.mkdirSync('artifacts/w3', { recursive: true });
  fs.writeFileSync('artifacts/w3/idle.json', JSON.stringify(report, null, 2));
  try {
    fs.rmSync(tmp, { recursive: true, force: true, maxRetries: 5 });
  } catch {}
  if (fg.count) throw Error('Foreground activation');
}
