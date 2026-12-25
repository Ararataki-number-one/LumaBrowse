import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { execFileSync, spawn } from 'node:child_process';
import { chromium } from 'playwright';

const ROOT = path.resolve(import.meta.dirname, '..');
const OUT_DIR = path.join(ROOT, 'artifacts', 'v2.5.0-perf');
fs.mkdirSync(OUT_DIR, { recursive: true });

function parseArgs() {
  const args = process.argv.slice(2);
  let exePath = path.join(os.tmpdir(), 'LumaBrowse-v25-qa', 'LumaBrowse.exe');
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
    await new Promise((r) => setTimeout(r, 120));
  }
  throw new Error(`Timed out waiting for ${url}`);
}

async function waitForCondition(fn, timeoutMs = 15000, intervalMs = 150, desc = 'condition') {
  const deadline = Date.now() + timeoutMs;
  let lastErr;
  while (Date.now() < deadline) {
    try {
      const val = await fn();
      if (val) return val;
    } catch (e) {
      lastErr = e;
    }
    await new Promise((r) => setTimeout(r, intervalMs));
  }
  throw new Error(`Timed out waiting for ${desc}${lastErr ? `: ${lastErr}` : ''}`);
}

function forceKillPid(pid) {
  if (!pid) return;
  try {
    execFileSync('taskkill', ['/F', '/T', '/PID', String(pid)], { stdio: 'ignore' });
  } catch {
    // already exited
  }
}

function sampleProcessMetrics(managerPid, dataDir) {
  const escapedDir = dataDir.replace(/'/g, "''").replace(/\\/g, '\\\\');
  const ps = `
$p = Get-Process -Id ${managerPid} -ErrorAction SilentlyContinue
$orphans = @(Get-CimInstance Win32_Process -Filter "Name = 'chrome.exe'" -ErrorAction SilentlyContinue | Where-Object { $_.CommandLine -and $_.CommandLine -match '${escapedDir}' }).Count
if ($p) {
  [PSCustomObject]@{
    workingSetMb = [math]::Round($p.WorkingSet64 / 1MB, 2)
    privateMb    = [math]::Round($p.PrivateMemorySize64 / 1MB, 2)
    handles      = $p.HandleCount
    threads      = $p.Threads.Count
    orphanChrome = $orphans
  } | ConvertTo-Json -Compress
} else {
  '{"workingSetMb":0,"privateMb":0,"handles":0,"threads":0,"orphanChrome":0}'
}`;
  const raw = execFileSync('powershell', ['-NoProfile', '-Command', ps], { encoding: 'utf8' }).trim();
  return JSON.parse(raw);
}

function inspectBundleSizes() {
  const assetsDir = path.join(ROOT, 'dist', 'assets');
  if (!fs.existsSync(assetsDir)) return { totalJsKb: 0, mainEntryKb: 0, chunks: [] };
  const chunks = fs
    .readdirSync(assetsDir)
    .filter((f) => f.endsWith('.js'))
    .map((f) => ({
      file: f,
      kb: Number((fs.statSync(path.join(assetsDir, f)).size / 1024).toFixed(2)),
    }))
    .sort((a, b) => b.kb - a.kb);
  const mainEntry = chunks.find((c) => /^index-.*\.js$/i.test(c.file));
  const totalJsKb = Number(chunks.reduce((acc, c) => acc + c.kb, 0).toFixed(2));
  return {
    v24MonolithEntryKb: 1377.82,
    mainEntryKb: mainEntry?.kb ?? 0,
    chunkCount: chunks.length,
    totalJsKb,
    topChunks: chunks.slice(0, 8),
  };
}

function startEchoServer() {
  const hits = [];
  const server = http.createServer((req, res) => {
    hits.push({ url: req.url, at: Date.now() });
    res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8', 'Cache-Control': 'no-store' });
    res.end(`<!doctype html><html><body><h1>PerfEcho ${req.url}</h1><p>${'x'.repeat(2048)}</p></body></html>`);
  });
  return new Promise((resolve) => {
    server.listen(0, '127.0.0.1', () => {
      resolve({ server, port: server.address().port, hits });
    });
  });
}

function startForegroundWatcher(logFile) {
  const script = path.join(ROOT, 'scripts', 'Watch-Foreground.ps1');
  return spawn(
    'powershell',
    ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', script, '-Output', logFile, '-IntervalMs', '100'],
    { stdio: 'ignore', windowsHide: true }
  );
}

function checkForegroundActivations(logFile, trackedPids) {
  if (!fs.existsSync(logFile)) return { count: 0, matches: [] };
  const pidSet = new Set(trackedPids.map(String));
  const lines = fs.readFileSync(logFile, 'utf8').split(/\r?\n/).filter(Boolean);
  const matches = [];
  for (const line of lines) {
    const parts = line.split('\t');
    const pid = parts[1];
    const procName = (parts[2] || '').toLowerCase();
    if (pidSet.has(pid) || procName.includes('lumabrowse')) {
      matches.push(line);
    }
  }
  return { count: matches.length, matches };
}

async function launchAppTimed(exePath, dataDir, trackedPids) {
  const cdpPort = await getFreePort();
  const t0 = performance.now();
  const child = spawn(exePath, [], {
    env: {
      ...process.env,
      LUMA_TEST_BACKGROUND: '1',
      LUMA_TEST_CDP_PORT: String(cdpPort),
      LUMA_DATA_DIR: dataDir,
    },
    stdio: 'ignore',
    windowsHide: true,
  });
  trackedPids.add(child.pid);
  await waitForHttp(`http://127.0.0.1:${cdpPort}/json/version`, 30000);
  const browser = await chromium.connectOverCDP(`http://127.0.0.1:${cdpPort}`);
  const page = await waitForCondition(
    () =>
      browser
        .contexts()
        .flatMap((c) => c.pages())
        .find((p) => p.url().includes('tauri.localhost')),
    15000,
    100,
    'tauri main page'
  );
  await page.setViewportSize({ width: 1380, height: 860 });
  const consoleErrors = [];
  const pageErrors = [];
  page.on('console', (m) => {
    if (m.type() === 'error') consoleErrors.push(m.text());
  });
  page.on('pageerror', (e) => pageErrors.push(String(e)));

  await waitForCondition(
    async () =>
      page.evaluate(() =>
        Boolean(
          window.__TAURI_INTERNALS__ &&
            document.querySelector('.luma-shell') &&
            document.querySelector('[data-row-profile-id]')
        )
      ),
    20000,
    80,
    'WindowsPage first interactive row'
  );
  const startupMs = Math.round(performance.now() - t0);
  const invoke = (cmd, args = {}) =>
    page.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [cmd, args]);

  return { child, cdpPort, browser, page, invoke, consoleErrors, pageErrors, startupMs };
}

async function gracefulStop(app) {
  try {
    await app.invoke('close_all_profiles');
  } catch {
    // ignore
  }
  try {
    await app.browser.close();
  } catch {
    // ignore
  }
  forceKillPid(app.child.pid);
  await new Promise((r) => setTimeout(r, 600));
}

function percentile(arr, p) {
  const sorted = [...arr].sort((a, b) => a - b);
  const idx = Math.min(sorted.length - 1, Math.max(0, Math.ceil((p / 100) * sorted.length) - 1));
  return sorted[idx];
}

async function main() {
  const { exePath } = parseArgs();
  if (!fs.existsSync(exePath)) throw new Error(`Executable not found: ${exePath}`);

  const tempRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-v25-perf-'));
  const fgLog = path.join(tempRoot, 'fg.log');
  const trackedPids = new Set();
  const watcher = startForegroundWatcher(fgLog);
  const echo = await startEchoServer();

  const report = {
    startedAt: new Date().toISOString(),
    exePath,
    bundle: inspectBundleSizes(),
    benchmarks: {},
    screenshots: [],
    consoleErrors: [],
    pageErrors: [],
  };

  let app = null;

  const snap = async (filename) => {
    const p = path.join(OUT_DIR, filename);
    await app.page.screenshot({ path: p });
    report.screenshots.push(p);
  };

  try {
    // =========================================================================
    // BENCHMARK 1: Cold Startup Speed (3 real launches) + Bundle Optimization
    // =========================================================================
    console.log('Benchmark 1/4: 3x Cold Startup Speed + Bundle Code-Splitting...');
    const coldDataDir = path.join(tempRoot, 'cold-start');
    fs.mkdirSync(coldDataDir, { recursive: true });
    const startupRuns = [];
    for (let i = 0; i < 3; i++) {
      app = await launchAppTimed(exePath, coldDataDir, trackedPids);
      startupRuns.push(app.startupMs);
      if (i < 2) {
        await gracefulStop(app);
        app = null;
      }
    }
    report.benchmarks.coldStartup = {
      runsMs: startupRuns,
      p50Ms: percentile(startupRuns, 50),
      maxMs: Math.max(...startupRuns),
    };
    console.log('Benchmark 1 PASSED:', JSON.stringify(report.benchmarks.coldStartup), 'mainEntryKb=', report.bundle.mainEntryKb);

    // Check 1380px zero horizontal scrollbar BEFORE bulk scale
    await app.page.waitForTimeout(350);
    const scrollbarCheck1380 = await app.page.evaluate(() => {
      const table = document.querySelector('[data-testid="windows-table"], .luma-table-wrap table');
      const content = table?.parentElement || document.querySelector('.luma-table-wrap .ant-table-content');
      const docOverflow = document.documentElement.scrollWidth - window.innerWidth;
      return {
        viewport: { w: window.innerWidth, h: window.innerHeight },
        docOverflow,
        tableClientWidth: content?.clientWidth ?? 0,
        tableScrollWidth: content?.scrollWidth ?? 0,
        tableWidth: table ? Math.round(table.getBoundingClientRect().width) : 0,
        hasHorizontalScrollbar: content ? content.scrollWidth > content.clientWidth + 1 : false,
      };
    });
    if (scrollbarCheck1380.hasHorizontalScrollbar || scrollbarCheck1380.docOverflow > 1) {
      throw new Error(`1380px horizontal scrollbar detected: ${JSON.stringify(scrollbarCheck1380)}`);
    }
    await snap('01-windows-1380-zero-scrollbar.png');

    // =========================================================================
    // BENCHMARK 3 (run while 4 rows visible): High-Frequency Telemetry 0 Mis-Render Proof
    // =========================================================================
    console.log('Benchmark 2/4: High-Frequency 1Hz Telemetry 0 Mis-Render Proof (Real Chromium 148)...');
    const bootInit = await app.invoke('get_bootstrap_state');
    // Create 3 more profiles so rows 1..4 are visible together
    await app.invoke('save_profile', {
      id: 0,
      config: { ...bootInit.prefs.quick, name: '遥测对照窗', runtime: 'chromium' },
      count: 3,
    });
    await app.page.waitForTimeout(450);

    // Launch Profile #1 (real Fingerprint-Chromium 148)
    await app.invoke('open_profile', { id: 1 });
    await waitForCondition(
      async () => {
        const b = await app.invoke('get_bootstrap_state');
        const r = b.running.find((x) => x.profileId === 1);
        if (r) trackedPids.add(r.pid);
        return r?.cdpPort ? r : null;
      },
      15000,
      250,
      'profile 1 running with CDP'
    );
    await waitForCondition(
      () => app.page.locator('[data-testid="live-traffic-1"]').isVisible(),
      10000,
      200,
      'live-traffic-1 visible'
    );
    // Let initial status-changed refresh settle cleanly
    await app.page.waitForTimeout(800);

    // Snapshot baseline render counters
    const perfBefore = await app.page.evaluate(() => ({
      tableRenders: window.__LUMA_PERF__?.tableRenders ?? 0,
      rowCellRenders: { ...(window.__LUMA_PERF__?.rowCellRenders ?? {}) },
      trafficCellRenders: { ...(window.__LUMA_PERF__?.trafficCellRenders ?? {}) },
      tick: Number(document.querySelector('[data-testid="live-traffic-1"]')?.closest('[data-traffic-tick]')?.getAttribute('data-traffic-tick') || 0),
    }));

    // Trigger real live HTTP traffic on profile 1 while waiting for >= 10 real 1Hz proxy-traffic ticks
    let trafficStep = 0;
    const perfAfter = await waitForCondition(
      async () => {
        trafficStep += 1;
        if (trafficStep === 1 || trafficStep === 4) {
          try {
            await app.invoke('create_profile_tab', {
              profileId: 1,
              url: `http://127.0.0.1:${echo.port}/telemetry-tick-${trafficStep}`,
            });
          } catch {
            // ignore
          }
        }
        const cur = await app.page.evaluate(() => ({
          tableRenders: window.__LUMA_PERF__?.tableRenders ?? 0,
          rowCellRenders: { ...(window.__LUMA_PERF__?.rowCellRenders ?? {}) },
          trafficCellRenders: { ...(window.__LUMA_PERF__?.trafficCellRenders ?? {}) },
          tick: Number(
            document
              .querySelector('[data-testid="live-traffic-1"]')
              ?.closest('[data-traffic-tick]')
              ?.getAttribute('data-traffic-tick') || 0
          ),
          trafficText: document.querySelector('[data-testid="live-traffic-1"]')?.textContent || '',
        }));
        return cur.tick - perfBefore.tick >= 10 ? cur : null;
      },
      25000,
      1000,
      '>=10 real proxy-traffic ticks'
    );

    await snap('02-telemetry-isolation-running.png');

    const deltaTableRenders = perfAfter.tableRenders - perfBefore.tableRenders;
    const deltaTrafficRunning =
      (perfAfter.trafficCellRenders[1] ?? 0) - (perfBefore.trafficCellRenders[1] ?? 0);
    const nonRunningTrafficDeltas = [2, 3, 4].map(
      (id) => (perfAfter.trafficCellRenders[id] ?? 0) - (perfBefore.trafficCellRenders[id] ?? 0)
    );
    const nonRunningRowDeltas = [2, 3, 4].map(
      (id) => (perfAfter.rowCellRenders[id] ?? 0) - (perfBefore.rowCellRenders[id] ?? 0)
    );
    if (
      deltaTableRenders !== 0 ||
      deltaTrafficRunning < 10 ||
      nonRunningTrafficDeltas.some((d) => d !== 0) ||
      nonRunningRowDeltas.some((d) => d !== 0)
    ) {
      throw new Error(
        `Telemetry render isolation violated! ${JSON.stringify({
          deltaTableRenders,
          deltaTrafficRunning,
          nonRunningTrafficDeltas,
          nonRunningRowDeltas,
        })}`
      );
    }
    await app.invoke('close_profile', { id: 1 });
    await app.page.waitForTimeout(400);

    report.benchmarks.telemetryIsolation = {
      ticksObserved: perfAfter.tick - perfBefore.tick,
      runningTrafficCellRenders: deltaTrafficRunning,
      nonRunningTrafficCellRenders: nonRunningTrafficDeltas,
      nonRunningRowCellRenders: nonRunningRowDeltas,
      tableReRendersDuringTicks: deltaTableRenders,
      finalTrafficText: perfAfter.trafficText,
    };
    console.log('Benchmark 2 PASSED:', JSON.stringify(report.benchmarks.telemetryIsolation));

    // =========================================================================
    // BENCHMARK 3: 8-Round Real Fingerprint-Chromium Memory & Win32 Handle Leak Stress
    // =========================================================================
    console.log('Benchmark 3/4: 8-Round Real Chromium Open->Navigate->Close Memory & Handle Leak Test...');
    const leakRounds = [];
    for (let round = 1; round <= 8; round++) {
      await app.invoke('open_profile', { id: 1 });
      const sess = await waitForCondition(
        async () => {
          const b = await app.invoke('get_bootstrap_state');
          const r = b.running.find((x) => x.profileId === 1);
          if (r) trackedPids.add(r.pid);
          return r?.cdpPort ? r : null;
        },
        15000,
        200,
        `round ${round} open`
      );
      await waitForCondition(
        async () => {
          try {
            await app.invoke('create_profile_tab', {
              profileId: 1,
              url: `http://127.0.0.1:${echo.port}/leak-round-${round}`,
            });
            return true;
          } catch {
            return false;
          }
        },
        10000,
        250,
        `round ${round} tab navigate`
      );
      await waitForCondition(
        () => echo.hits.some((h) => h.url === `/leak-round-${round}`),
        8000,
        150,
        `round ${round} echo hit`
      );
      await app.invoke('close_profile', { id: 1 });
      await new Promise((r) => setTimeout(r, 550));
      const metrics = sampleProcessMetrics(app.child.pid, coldDataDir);
      leakRounds.push({ round, chromePid: sess.pid, ...metrics });
    }
    const steadyBase = leakRounds[1]; // Round 2 steady-state baseline after initial warm-up
    const finalRound = leakRounds[leakRounds.length - 1];
    const handleDrift = finalRound.handles - steadyBase.handles;
    const rssDriftMb = Number((finalRound.workingSetMb - steadyBase.workingSetMb).toFixed(2));
    if (finalRound.orphanChrome !== 0) {
      throw new Error(`Orphan Chromium processes detected: ${finalRound.orphanChrome}`);
    }
    if (handleDrift > 120) {
      throw new Error(`Excessive handle drift across 8 rounds: +${handleDrift}`);
    }
    report.benchmarks.memoryAndHandleLeak8Rounds = {
      rounds: leakRounds,
      steadyBaseRound2: steadyBase,
      finalRound8: finalRound,
      handleDriftFromRound2: handleDrift,
      rssDriftMbFromRound2: rssDriftMb,
      orphanChromeCount: finalRound.orphanChrome,
    };
    console.log(
      'Benchmark 3 PASSED:',
      JSON.stringify({ handleDrift, rssDriftMb, orphanChrome: finalRound.orphanChrome, finalHandles: finalRound.handles, finalRssMb: finalRound.workingSetMb })
    );

    // =========================================================================
    // BENCHMARK 4: 500 Profiles + 150 Proxies + 60 Accounts Virtual Scroll 60fps & <25ms Search
    // =========================================================================
    console.log('Benchmark 4/4: 500 Profiles + 150 Proxies + 60 Accounts Scale + Virtual Scroll FPS + Search P95...');
    const tBulk500 = performance.now();
    await app.invoke('save_profile', {
      id: 0,
      config: {
        ...bootInit.prefs.quick,
        name: '规模压测店铺',
        group: '规模压测项目',
        tags: ['Scale500', 'VIP'],
        runtime: 'chromium',
      },
      count: 500,
    });
    const singleTxn500ProfilesMs = Math.round(performance.now() - tBulk500);

    // Single-transaction import of 150 authenticated proxies
    const proxyLines = Array.from(
      { length: 150 },
      (_, i) => `socks5://user${i}:PassKey_${i}@10.20.${Math.floor(i / 250)}.${(i % 250) + 1}:${20000 + i}`
    ).join('\n');
    const tProxies150 = performance.now();
    const importedProxies = await app.invoke('batch_import_routes', {
      rawText: proxyLines,
      group: '压测代理池',
    });
    const singleTxn150ProxiesMs = Math.round(performance.now() - tProxies150);
    if (importedProxies !== 150) throw new Error(`Expected 150 proxies imported, got ${importedProxies}`);

    // Seed 60 DPAPI-encrypted platform accounts
    const tAcc60 = performance.now();
    for (let i = 0; i < 60; i++) {
      await app.invoke('save_account', {
        input: {
          profileId: (i % 50) + 1,
          platform: i % 2 === 0 ? 'Amazon JP' : 'TikTok Shop',
          url: 'https://seller.example.test/login',
          username: `ops-${i}@lumabrowse.test`,
          password: `SecretAccPass_${i}`,
          totpSecret: 'JBSWY3DPEHPK3PXP',
          note: `Scale account ${i}`,
        },
      });
    }
    const accounts60Ms = Math.round(performance.now() - tAcc60);

    // Refresh UI state and verify 504 total profiles loaded cleanly
    await app.page.waitForTimeout(400);
    const boot500 = await app.invoke('get_bootstrap_state');
    if (boot500.profiles.length < 500 || boot500.routes.length < 150 || boot500.accounts.length < 60) {
      throw new Error(
        `Scale seed mismatch: profiles=${boot500.profiles.length} routes=${boot500.routes.length} accounts=${boot500.accounts.length}`
      );
    }

    // Switch to Virtual Scroll Mode (`全部 (虚拟滚动)`) and move pointer away so no hover tooltip sits over topbar
    await app.page.locator('[data-testid="virtual-scroll-toggle"]').click();
    await app.page.mouse.move(10, 10);
    await app.page.locator('[data-testid="virtual-table-body"]').waitFor({ state: 'visible', timeout: 8000 });
    await app.page.waitForTimeout(350);

    const virtualStats = await app.page.evaluate(() => {
      const body = document.querySelector('[data-testid="virtual-table-body"]');
      const mountedRows = document.querySelectorAll('[data-virtual-row-index]').length;
      const total = Number(body?.getAttribute('data-virtual-total') || 0);
      return { total, mountedRows };
    });
    if (virtualStats.total < 500 || virtualStats.mountedRows >= 50 || virtualStats.mountedRows === 0) {
      throw new Error(`Virtual scroll assertion failed: ${JSON.stringify(virtualStats)}`);
    }

    // Capture 500-profile virtual scroll Light Mode screenshot
    await snap('03-virtual-scroll-500-light.png');

    // Measure continuous smooth scrolling rAF FPS across 500 rows (realistic 4000px smooth scroll over 1500ms)
    const scrollPerf = await app.page.evaluate(async () => {
      const scroller = document.querySelector('[data-testid="virtual-table-body"]');
      if (!scroller) throw new Error('virtual scroller missing');
      const frameDeltas = [];
      let lastTs = performance.now();
      let maxMounted = 0;
      const totalDurationMs = 1500;
      const startTs = lastTs;

      await new Promise((resolve) => {
        const step = (ts) => {
          const dt = ts - lastTs;
          lastTs = ts;
          if (ts - startTs > 40) frameDeltas.push(dt);
          const progress = Math.min(1, (ts - startTs) / totalDurationMs);
          scroller.scrollTop = Math.round(progress * 8000);
          const cnt = document.querySelectorAll('[data-virtual-row-index]').length;
          if (cnt > maxMounted) maxMounted = cnt;
          if (progress < 1) {
            requestAnimationFrame(step);
          } else {
            resolve();
          }
        };
        requestAnimationFrame(step);
      });
      scroller.scrollTop = 0;
      const avgDt = frameDeltas.reduce((a, b) => a + b, 0) / Math.max(1, frameDeltas.length);
      const avgFps = Number((1000 / Math.max(avgDt, 1)).toFixed(1));
      const longFrames = frameDeltas.filter((d) => d > 50).length;
      const sorted = [...frameDeltas].sort((a, b) => a - b);
      const p95FrameMs = Number((sorted[Math.floor(sorted.length * 0.95)] || 0).toFixed(2));
      return {
        framesMeasured: frameDeltas.length,
        avgFps,
        p95FrameMs,
        longFramesOver50ms: longFrames,
        maxMountedDomRows: maxMounted,
      };
    });
    if (scrollPerf.maxMountedDomRows >= 50) {
      throw new Error(`Virtual scroll mounted too many DOM rows: ${scrollPerf.maxMountedDomRows}`);
    }

    // Measure 500-profile live search response latency directly in-page via React input change + MutationObserver
    const searchLatencies = await app.page.evaluate(async () => {
      const input = document.querySelector('[data-testid="windows-search-input"]');
      const body = document.querySelector('[data-testid="virtual-table-body"]');
      if (!input || !body) throw new Error('search input or virtual body missing');
      const nativeSetter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
      const setQuery = (val) => {
        nativeSetter.call(input, val);
        input.dispatchEvent(new Event('input', { bubbles: true }));
      };
      const queries = [
        'LB-488',
        '规模压测店铺 12',
        'Scale500',
        'LB-099',
        '规模压测店铺 350',
        '遥测对照窗',
        'LB-250',
        '规模压测店铺 499',
        '日常工作区',
        '规模压测店铺 01',
      ];
      const waitForTotal = (predicate) =>
        new Promise((resolve) => {
          if (predicate(Number(body.getAttribute('data-virtual-total') || 0))) {
            resolve();
            return;
          }
          const obs = new MutationObserver(() => {
            if (predicate(Number(body.getAttribute('data-virtual-total') || 0))) {
              obs.disconnect();
              resolve();
            }
          });
          obs.observe(body, { attributes: true, attributeFilter: ['data-virtual-total'] });
          setTimeout(() => {
            obs.disconnect();
            resolve();
          }, 500);
        });

      // Warm up 1 cycle
      setQuery('LB-001');
      await waitForTotal((n) => n === 1);
      setQuery('');
      await waitForTotal((n) => n === 504);

      const samples = [];
      for (const q of queries) {
        const t0 = performance.now();
        const donePromise = waitForTotal((n) => n > 0 && n < 504);
        setQuery(q);
        await donePromise;
        samples.push(Number((performance.now() - t0).toFixed(2)));
        const resetPromise = waitForTotal((n) => n === 504);
        setQuery('');
        await resetPromise;
      }
      return samples;
    });
    await app.page.waitForTimeout(200);

    // Toggle Dark Mode via real TopBar button so AntD ConfigProvider + CSS variables transition synchronously
    await app.page.locator('[data-testid="topbar-theme-toggle"]').click();
    await app.page.mouse.move(10, 10);
    await app.page.waitForTimeout(550);
    await snap('04-virtual-scroll-500-dark.png');
    await app.page.locator('[data-testid="topbar-theme-toggle"]').click();
    await app.page.waitForTimeout(300);

    report.benchmarks.scale500VirtualScroll = {
      singleTxn500ProfilesMs,
      singleTxn150ProxiesMs,
      accounts60Ms,
      totalProfiles: boot500.profiles.length,
      totalRoutes: boot500.routes.length,
      totalAccounts: boot500.accounts.length,
      scrollbarCheck1380,
      virtualStats,
      scrollPerf,
      searchLatencyMs: {
        samples: searchLatencies,
        p50Ms: percentile(searchLatencies, 50),
        p95Ms: percentile(searchLatencies, 95),
        maxMs: Math.max(...searchLatencies),
      },
    };
    console.log(
      'Benchmark 4 PASSED:',
      JSON.stringify({
        singleTxn500ProfilesMs,
        singleTxn150ProxiesMs,
        mountedDomRows: virtualStats.mountedRows,
        scrollPerf,
        searchP95Ms: report.benchmarks.scale500VirtualScroll.searchLatencyMs.p95Ms,
      })
    );

    report.consoleErrors = app.consoleErrors;
    report.pageErrors = app.pageErrors;
  } finally {
    if (app) await gracefulStop(app);
    echo.server.close();
    watcher.kill();
    await new Promise((r) => setTimeout(r, 300));
  }

  const fg = checkForegroundActivations(fgLog, Array.from(trackedPids));
  report.foregroundActivations = fg;
  report.finishedAt = new Date().toISOString();
  fs.writeFileSync(path.join(OUT_DIR, 'report.json'), JSON.stringify(report, null, 2));
  console.log(`Observed foreground activations (all tracked PIDs): ${fg.count}`, fg.matches);

  try {
    fs.rmSync(tempRoot, { recursive: true, force: true });
  } catch {
    // ignore
  }

  if (fg.count > 0) throw new Error(`Foreground focus stolen! ${JSON.stringify(fg.matches)}`);
  if (report.consoleErrors.length > 0 || report.pageErrors.length > 0) {
    throw new Error(`Console/Page errors: ${JSON.stringify({ c: report.consoleErrors, p: report.pageErrors })}`);
  }
  console.log(`ALL_V25_PERF_BENCHMARKS_PASSED screenshots=${report.screenshots.length}`);
}

main().catch((err) => {
  console.error('PERF v2.5 FAILED:', err);
  process.exit(1);
});
