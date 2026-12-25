import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { execFileSync, spawn } from 'node:child_process';
import { chromium } from 'playwright';

const ROOT = path.resolve(import.meta.dirname, '..');
const OUT_DIR = path.join(ROOT, 'artifacts', 'v2.4.0-qa');
fs.mkdirSync(OUT_DIR, { recursive: true });

function parseArgs() {
  const args = process.argv.slice(2);
  let exePath = path.join(os.tmpdir(), 'LumaBrowse-v24-qa', 'LumaBrowse.exe');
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

async function waitForCondition(fn, timeoutMs = 15000, intervalMs = 200, desc = 'condition') {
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

function getClipboardText() {
  return execFileSync(
    'powershell',
    ['-NoProfile', '-Command', '[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-Clipboard -Raw'],
    { encoding: 'utf8' }
  ).trim();
}

function forceKillPid(pid) {
  if (!pid) return;
  try {
    execFileSync('taskkill', ['/F', '/T', '/PID', String(pid)], { stdio: 'ignore' });
  } catch {
    // already exited
  }
}

function crc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i++) {
    c ^= buf[i];
    for (let k = 0; k < 8; k++) c = (c >>> 1) ^ (0xedb88320 & -(c & 1));
  }
  return (c ^ 0xffffffff) >>> 0;
}

function buildStoreZip(entries) {
  const locals = [];
  const centrals = [];
  let offset = 0;
  for (const { name, content } of entries) {
    const nameBuf = Buffer.from(name, 'utf8');
    const dataBuf = Buffer.isBuffer(content) ? content : Buffer.from(content, 'utf8');
    const crc = crc32(dataBuf);

    const lh = Buffer.alloc(30 + nameBuf.length);
    lh.writeUInt32LE(0x04034b50, 0);
    lh.writeUInt16LE(20, 4);
    lh.writeUInt16LE(0, 6);
    lh.writeUInt16LE(0, 8);
    lh.writeUInt32LE(crc, 14);
    lh.writeUInt32LE(dataBuf.length, 18);
    lh.writeUInt32LE(dataBuf.length, 22);
    lh.writeUInt16LE(nameBuf.length, 26);
    nameBuf.copy(lh, 30);

    const ch = Buffer.alloc(46 + nameBuf.length);
    ch.writeUInt32LE(0x02014b50, 0);
    ch.writeUInt16LE(20, 4);
    ch.writeUInt16LE(20, 6);
    ch.writeUInt16LE(0, 8);
    ch.writeUInt32LE(crc, 16);
    ch.writeUInt32LE(dataBuf.length, 20);
    ch.writeUInt32LE(dataBuf.length, 24);
    ch.writeUInt16LE(nameBuf.length, 28);
    ch.writeUInt32LE(offset, 42);
    nameBuf.copy(ch, 46);

    locals.push(lh, dataBuf);
    centrals.push(ch);
    offset += lh.length + dataBuf.length;
  }
  const cdBuf = Buffer.concat(centrals);
  const eocd = Buffer.alloc(22);
  eocd.writeUInt32LE(0x06054b50, 0);
  eocd.writeUInt16LE(entries.length, 8);
  eocd.writeUInt16LE(entries.length, 10);
  eocd.writeUInt32LE(cdBuf.length, 12);
  eocd.writeUInt32LE(offset, 16);
  return Buffer.concat([...locals, cdBuf, eocd]);
}

function startLocalServers() {
  const hits = [];
  const echoServer = http.createServer((req, res) => {
    hits.push({
      url: req.url,
      ua: req.headers['user-agent'] || '',
      at: Date.now(),
    });
    res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8', 'Cache-Control': 'no-store' });
    res.end(
      `<!doctype html><html><head><title>LumaV24 ${req.url}</title></head>` +
        `<body><h1 id="path">${req.url}</h1><pre id="ua">${req.headers['user-agent'] || ''}</pre></body></html>`
    );
  });

  // Throttled streaming server for testing real-time speed/ETA + cancel_kernel_download
  const slowServer = http.createServer((req, res) => {
    const total = 12 * 1024 * 1024;
    res.writeHead(200, {
      'Content-Type': 'application/zip',
      'Content-Length': String(total),
    });
    const chunk = Buffer.alloc(48 * 1024, 0x55);
    let sent = 0;
    const timer = setInterval(() => {
      if (res.destroyed || sent >= total) {
        clearInterval(timer);
        if (!res.destroyed) res.end();
        return;
      }
      const rem = Math.min(chunk.length, total - sent);
      res.write(chunk.subarray(0, rem));
      sent += rem;
    }, 100);
    req.on('close', () => clearInterval(timer));
  });

  return Promise.all([
    new Promise((resolve) =>
      echoServer.listen(0, '127.0.0.1', () => resolve({ server: echoServer, port: echoServer.address().port }))
    ),
    new Promise((resolve) =>
      slowServer.listen(0, '127.0.0.1', () => resolve({ server: slowServer, port: slowServer.address().port }))
    ),
  ]).then(([echo, slow]) => ({ echo, slow, hits }));
}

function startForegroundWatcher(logFile) {
  const script = path.join(ROOT, 'scripts', 'Watch-Foreground.ps1');
  const child = spawn(
    'powershell',
    ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', script, '-Output', logFile, '-IntervalMs', '100'],
    { stdio: 'ignore', windowsHide: true }
  );
  return child;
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
    if (pidSet.has(pid) || procName.includes('lumabrowse') || procName.includes('camoucat')) {
      matches.push(line);
    }
  }
  return { count: matches.length, matches };
}

async function launchApp(exePath, dataDir, trackedPids) {
  const cdpPort = await getFreePort();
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
    200,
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
      page.evaluate(() => Boolean(window.__TAURI_INTERNALS__ && document.querySelector('.luma-shell'))),
    20000,
    200,
    'LumaBrowse UI ready'
  );

  const invoke = (cmd, args = {}) =>
    page.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [cmd, args]);

  return { child, cdpPort, browser, page, invoke, consoleErrors, pageErrors };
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
  await new Promise((r) => setTimeout(r, 700));
}

async function main() {
  const { exePath } = parseArgs();
  if (!fs.existsSync(exePath)) {
    throw new Error(`Executable not found: ${exePath}`);
  }
  const tempRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-v24-res-'));
  const dataDir = path.join(tempRoot, 'data');
  const fgLog = path.join(tempRoot, 'fg.log');
  fs.mkdirSync(dataDir, { recursive: true });

  const trackedPids = new Set();
  const watcher = startForegroundWatcher(fgLog);
  const servers = await startLocalServers();
  const report = {
    startedAt: new Date().toISOString(),
    exePath,
    suites: {},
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
    console.log(`Launching LumaBrowse v2.4.0: ${exePath}`);
    app = await launchApp(exePath, dataDir, trackedPids);

    // Verify Fingerprint-Chromium 148 is active
    const boot0 = await app.invoke('get_bootstrap_state');
    const crEng = boot0.detectedEngines.find((e) => e.family === 'chromium');
    if (!crEng?.available || !crEng.isFingerprintPatched) {
      throw new Error(`Expected active Fingerprint-Chromium, got: ${JSON.stringify(crEng)}`);
    }
    console.log(`Active kernel: ${crEng.detectedName} ${crEng.version}`);

    // =========================================================================
    // SUITE 1: Win32 DPI Multi-Window Arrangement (3 real Fingerprint-Chromium)
    // =========================================================================
    console.log('Suite 1/5: Real 3x Fingerprint-Chromium Win32 DPI Layout (grid / cascade / split)...');
    const layoutProject = '多窗排布实测';
    await app.invoke('save_project', { name: layoutProject });
    await app.invoke('set_project_layout', { name: layoutProject, layout: 'grid' });

    const layoutIds = [];
    for (const label of ['排布窗口 A', '排布窗口 B', '排布窗口 C']) {
      const fp = await app.invoke('generate_fingerprint', { os: 'windows' });
      const cfg = {
        ...boot0.prefs.quick,
        name: label,
        group: layoutProject,
        runtime: 'chromium',
        fingerprint: fp,
      };
      const [id] = await app.invoke('save_profile', { id: 0, config: cfg, count: 1 });
      layoutIds.push(id);
    }

    // Call open_project_profiles -> verifies async HWND wait + immediate grid layout
    const openedProjIds = await app.invoke('open_project_profiles', { name: layoutProject });
    if (openedProjIds.length !== 3) {
      throw new Error(`Expected 3 project profiles opened, got ${JSON.stringify(openedProjIds)}`);
    }
    const bootRunning = await app.invoke('get_bootstrap_state');
    for (const r of bootRunning.running) trackedPids.add(r.pid);

    const gridRects = await waitForCondition(
      async () => {
        const rects = await app.invoke('list_running_window_rects', { ids: layoutIds });
        return rects.length === 3 ? rects : null;
      },
      10000,
      200,
      '3 grid HWNDs'
    );
    // Assert 2x2 grid geometry: win0 top-left, win1 right of win0, win2 below win0
    const [g0, g1, g2] = gridRects;
    if (!(g1.left >= g0.right - 24 && Math.abs(g1.top - g0.top) <= 24)) {
      throw new Error(`Grid row 0 geometry invalid: ${JSON.stringify(gridRects)}`);
    }
    if (!(g2.top >= g0.bottom - 24 && Math.abs(g2.left - g0.left) <= 24)) {
      throw new Error(`Grid row 1 geometry invalid: ${JSON.stringify(gridRects)}`);
    }

    // Screenshot running 3x windows in WindowsPage
    await app.page.waitForTimeout(500);
    await snap('01-multi-window-running-3x.png');

    // Cascade layout
    const movedCascade = await app.invoke('arrange_windows', { mode: 'cascade', ids: layoutIds });
    if (movedCascade !== 3) throw new Error(`Expected 3 windows cascaded, moved=${movedCascade}`);
    await new Promise((r) => setTimeout(r, 300));
    const cascadeRects = await app.invoke('list_running_window_rects', { ids: layoutIds });
    const [c0, c1, c2] = cascadeRects;
    const dx01 = c1.left - c0.left;
    const dy01 = c1.top - c0.top;
    const dx12 = c2.left - c1.left;
    const dy12 = c2.top - c1.top;
    if (
      Math.abs(dx01 - 36) > 8 ||
      Math.abs(dy01 - 36) > 8 ||
      Math.abs(dx12 - 36) > 8 ||
      Math.abs(dy12 - 36) > 8
    ) {
      throw new Error(`Cascade geometry invalid: ${JSON.stringify(cascadeRects)}`);
    }

    // Split layout (3 vertical columns side-by-side)
    const movedSplit = await app.invoke('arrange_windows', { mode: 'split', ids: layoutIds });
    if (movedSplit !== 3) throw new Error(`Expected 3 windows split, moved=${movedSplit}`);
    await new Promise((r) => setTimeout(r, 300));
    const splitRects = await app.invoke('list_running_window_rects', { ids: layoutIds });
    const [s0, s1, s2] = splitRects;
    if (
      !(
        s0.left < s1.left &&
        s1.left < s2.left &&
        Math.abs(s0.top - s1.top) <= 24 &&
        Math.abs(s1.top - s2.top) <= 24 &&
        s0.height > g0.height + 100
      )
    ) {
      throw new Error(`Split 3-column geometry invalid: ${JSON.stringify(splitRects)}`);
    }

    const closedProj = await app.invoke('close_project_profiles', { name: layoutProject });
    if (closedProj !== 3) throw new Error(`Expected 3 closed, got ${closedProj}`);

    report.suites.suite1_win32Layout = {
      openedViaProjectAsyncWait: openedProjIds.length,
      gridRects,
      cascadeRects,
      splitRects,
      cascadeDeltas: { dx01, dy01, dx12, dy12 },
      closedProj,
    };
    console.log('Suite 1 PASSED:', JSON.stringify({ movedCascade, movedSplit, dx01, dy01 }));

    // =========================================================================
    // SUITE 2: Real Hard-Crash Live Recovery (Kill -> Banner -> Restore URLs -> Dismiss)
    // =========================================================================
    console.log('Suite 2/5: Real Hard-Crash LiveSession Recovery...');
    const [recA, recB] = [layoutIds[0], layoutIds[1]];
    const urlA = `http://127.0.0.1:${servers.echo.port}/recover-a`;
    const urlB = `http://127.0.0.1:${servers.echo.port}/recover-b`;
    await app.invoke('open_profile', { id: recA });
    await app.invoke('open_profile', { id: recB });

    // Wait for CDP ready and create target tabs /recover-a & /recover-b
    await waitForCondition(
      async () => {
        try {
          await app.invoke('create_profile_tab', { profileId: recA, url: urlA });
          return true;
        } catch {
          return false;
        }
      },
      12000,
      300,
      'create_profile_tab recA'
    );
    await waitForCondition(
      async () => {
        try {
          await app.invoke('create_profile_tab', { profileId: recB, url: urlB });
          return true;
        } catch {
          return false;
        }
      },
      12000,
      300,
      'create_profile_tab recB'
    );

    const liveJsonPath = path.join(dataDir, 'live_session.json');
    const liveSnap = await waitForCondition(
      () => {
        if (!fs.existsSync(liveJsonPath)) return null;
        const parsed = JSON.parse(fs.readFileSync(liveJsonPath, 'utf8'));
        const wA = parsed.windows?.find((w) => w.id === recA);
        const wB = parsed.windows?.find((w) => w.id === recB);
        if (wA?.tabs?.some((u) => u.includes('/recover-a')) && wB?.tabs?.some((u) => u.includes('/recover-b'))) {
          return parsed;
        }
        return null;
      },
      12000,
      250,
      'live_session.json with /recover-a and /recover-b'
    );

    const preCrashBoot = await app.invoke('get_bootstrap_state');
    const preCrashChildPids = preCrashBoot.running.map((r) => r.pid);
    for (const pid of preCrashChildPids) trackedPids.add(pid);

    // HARD KILL LumaBrowse.exe + Chromium children (NO graceful shutdown!)
    const killedManagerPid = app.child.pid;
    try {
      await app.browser.close();
    } catch {
      // ignore
    }
    forceKillPid(killedManagerPid);
    for (const pid of preCrashChildPids) forceKillPid(pid);
    await new Promise((r) => setTimeout(r, 900));

    if (!fs.existsSync(liveJsonPath)) {
      throw new Error('live_session.json disappeared after hard kill!');
    }

    // Relaunch LumaBrowse.exe -> expect gentle recovery banner
    app = await launchApp(exePath, dataDir, trackedPids);
    const banner = app.page.locator('[data-testid="recovery-banner"]');
    await banner.waitFor({ state: 'visible', timeout: 10000 });
    const bannerText = await banner.textContent();
    if (!bannerText?.includes('2 个窗口待恢复')) {
      throw new Error(`Unexpected recovery banner text: ${bannerText}`);
    }
    await snap('02-crash-recovery-banner.png');

    // Click One-Click Restore -> verify both windows relaunch with /recover-a and /recover-b!
    await app.page.locator('[data-testid="recovery-restore-btn"]').click();
    await banner.waitFor({ state: 'hidden', timeout: 10000 });

    const restoredTabsA = await waitForCondition(
      async () => {
        try {
          const tabs = await app.invoke('list_profile_tabs', { profileId: recA });
          return tabs.some((t) => t.url.includes('/recover-a')) ? tabs : null;
        } catch {
          return null;
        }
      },
      15000,
      300,
      'restored /recover-a tab'
    );
    const restoredTabsB = await waitForCondition(
      async () => {
        try {
          const tabs = await app.invoke('list_profile_tabs', { profileId: recB });
          return tabs.some((t) => t.url.includes('/recover-b')) ? tabs : null;
        } catch {
          return null;
        }
      },
      15000,
      300,
      'restored /recover-b tab'
    );
    await app.page.waitForTimeout(500);
    await snap('03-crash-recovery-restored.png');

    const postRestoreBoot = await app.invoke('get_bootstrap_state');
    for (const r of postRestoreBoot.running) trackedPids.add(r.pid);

    // Test Dismiss flow: keep recA running -> hard kill -> relaunch -> click Dismiss -> relaunch -> verify NO banner
    await app.invoke('close_profile', { id: recB });
    await waitForCondition(
      () => {
        if (!fs.existsSync(liveJsonPath)) return false;
        const p = JSON.parse(fs.readFileSync(liveJsonPath, 'utf8'));
        return p.windows?.length === 1 && p.windows[0].id === recA;
      },
      8000,
      200,
      'live_session.json updated to 1 window'
    );
    const killPid2 = app.child.pid;
    const recAPid = (await app.invoke('get_bootstrap_state')).running[0]?.pid;
    try {
      await app.browser.close();
    } catch {
      // ignore
    }
    forceKillPid(killPid2);
    forceKillPid(recAPid);
    await new Promise((r) => setTimeout(r, 900));

    app = await launchApp(exePath, dataDir, trackedPids);
    await app.page.locator('[data-testid="recovery-banner"]').waitFor({ state: 'visible', timeout: 10000 });
    await app.page.locator('[data-testid="recovery-dismiss-btn"]').click();
    await app.page.locator('[data-testid="recovery-banner"]').waitFor({ state: 'hidden', timeout: 8000 });
    if (fs.existsSync(liveJsonPath)) {
      throw new Error('live_session.json still exists after dismissRecovery!');
    }
    // Relaunch once more to verify banner stays gone
    await gracefulStop(app);
    app = await launchApp(exePath, dataDir, trackedPids);
    const bannerCountAfterDismiss = await app.page.locator('[data-testid="recovery-banner"]').count();
    if (bannerCountAfterDismiss !== 0) {
      throw new Error('Recovery banner reappeared after dismiss + restart!');
    }

    report.suites.suite2_hardCrashRecovery = {
      liveSnapshotWindows: liveSnap.windows.length,
      bannerText: bannerText.trim(),
      restoredUrlA: restoredTabsA.find((t) => t.url.includes('/recover-a'))?.url,
      restoredUrlB: restoredTabsB.find((t) => t.url.includes('/recover-b'))?.url,
      dismissCleanedDiskAndRestart: true,
    };
    console.log('Suite 2 PASSED:', JSON.stringify(report.suites.suite2_hardCrashRecovery));

    // =========================================================================
    // SUITE 3: Row Drag-Reorder + 7-Color Dots + Filter + Restart Persistence
    // =========================================================================
    console.log('Suite 3/5: Row Drag-and-Drop Reorder + 7-Color Dots + Persistence...');
    const beforeBoot = await app.invoke('get_bootstrap_state');
    const beforeOrder = beforeBoot.profiles.map((p) => p.id);
    const [pFirst, pSecond, pThird] = beforeOrder;

    // Set color dots: pFirst -> 4 (red), pSecond -> 2 (green via context menu), pThird -> 5 (purple)
    await app.page.locator(`[data-testid="color-dot-btn-${pFirst}"]`).click();
    await app.page.locator('[data-testid="color-dot-opt-4"]').click();
    await app.page.waitForTimeout(200);

    await app.page.locator(`tr[data-row-profile-id="${pSecond}"]`).click({ button: 'right' });
    await app.page.locator('[data-testid="ctx-color-dot-2"]').click();
    await app.page.waitForTimeout(200);

    await app.page.locator(`[data-testid="color-dot-btn-${pThird}"]`).click();
    await app.page.locator('[data-testid="color-dot-opt-5"]').click();
    await app.page.waitForTimeout(250);

    // Filter by red color dot (4) inside Filter Popover and assert only pFirst is shown
    await app.page.locator('[data-testid="filter-popover-btn"]').click();
    await app.page.locator('[data-testid="color-filter-select"]').waitFor({ state: 'visible', timeout: 5000 });
    await app.page.locator('[data-testid="color-filter-select"]').click();
    await app.page.locator('[role="option"]', { hasText: '红 · 观察' }).click();
    await app.page.keyboard.press('Escape');
    await app.page.waitForTimeout(200);
    const filteredIds = await app.page.evaluate(() =>
      Array.from(document.querySelectorAll('tr[data-row-profile-id]')).map((tr) =>
        Number(tr.getAttribute('data-row-profile-id'))
      )
    );
    if (filteredIds.length !== 1 || filteredIds[0] !== pFirst) {
      throw new Error(`Color filter failed, expected [${pFirst}], got ${JSON.stringify(filteredIds)}`);
    }
    // Clear color filter
    await app.page.locator('[data-testid="reset-all-filters-btn"]').click();
    await app.page.waitForTimeout(200);

    // Perform real HTML5 drag-and-drop: drag pThird onto pFirst
    await app.page.evaluate(
      ([srcId, dstId]) => {
        const handle = document.querySelector(`[data-testid="drag-handle-${srcId}"]`);
        const targetRow = document.querySelector(`tr[data-row-profile-id="${dstId}"]`);
        if (!handle || !targetRow) throw new Error('Drag elements missing');
        const dt = new DataTransfer();
        dt.setData('text/plain', String(srcId));
        handle.dispatchEvent(new DragEvent('dragstart', { bubbles: true, cancelable: true, dataTransfer: dt }));
        targetRow.dispatchEvent(new DragEvent('dragover', { bubbles: true, cancelable: true, dataTransfer: dt }));
        targetRow.dispatchEvent(new DragEvent('drop', { bubbles: true, cancelable: true, dataTransfer: dt }));
        handle.dispatchEvent(new DragEvent('dragend', { bubbles: true, dataTransfer: dt }));
      },
      [pThird, pFirst]
    );
    await waitForCondition(
      async () => {
        const b = await app.invoke('get_bootstrap_state');
        return b.profiles[0]?.id === pThird;
      },
      5000,
      150,
      'drag reorder persisted in state'
    );
    await app.page.waitForTimeout(300);
    await snap('04-drag-reorder-color-dots.png');

    // Restart LumaBrowse.exe to verify reorder + color dots survive restart 100%
    await gracefulStop(app);
    app = await launchApp(exePath, dataDir, trackedPids);
    const afterRestartBoot = await app.invoke('get_bootstrap_state');
    const afterOrder = afterRestartBoot.profiles.map((p) => p.id);
    if (afterOrder[0] !== pThird) {
      throw new Error(`Custom order did not persist after restart: ${JSON.stringify(afterOrder)}`);
    }
    const cMap = Object.fromEntries(afterRestartBoot.profiles.map((p) => [p.id, p.color]));
    if (cMap[pFirst] !== 4 || cMap[pSecond] !== 2 || cMap[pThird] !== 5) {
      throw new Error(`Color dots did not persist after restart: ${JSON.stringify(cMap)}`);
    }
    report.suites.suite3_dragReorderAndColorDots = {
      beforeOrder,
      afterOrder,
      colorFilterVerified: true,
      persistedColors: { [pFirst]: cMap[pFirst], [pSecond]: cMap[pSecond], [pThird]: cMap[pThird] },
    };
    console.log('Suite 3 PASSED:', JSON.stringify(report.suites.suite3_dragReorderAndColorDots));

    // =========================================================================
    // SUITE 4: Cancellable Speed Download + Multi-Kernel Hot-Switch + Camoucat Check
    // =========================================================================
    console.log('Suite 4/5: Cancellable Speed Download + Multi-Kernel Switch + Camoucat Zip/Check...');
    await app.page.locator('[data-nav="kernels"]').click();
    await app.page.waitForTimeout(400);

    // Start throttled download via real install_kernel_from_catalog IPC using an uninstalled catalog item's ID
    // so KernelsPage renders the real live progress bar + MB/s + ETA + red Cancel button!
    const fpKernelId = 'fp-chromium-148.0.7778.215';
    const catalogNow = await app.invoke('fetch_kernel_catalog', { forceRefresh: false });
    const installedIdsNow = new Set((await app.invoke('list_installed_kernels')).map((k) => k.id));
    const targetCatalog =
      catalogNow.find((c) => !installedIdsNow.has(c.id)) || {
        id: 'ungoogled-chromium-159.0.8154.112-1.1',
        family: 'chromium',
        name: 'Ungoogled-Chromium',
        version: '159.0.8154.112-1.1',
        sha256: '',
        sizeHint: '12 MiB',
        notes: 'Local throttled stream for cancel E2E',
        recommended: false,
        source: 'builtin-fallback',
      };
    const slowCatalogKernel = {
      ...targetCatalog,
      url: `http://127.0.0.1:${servers.slow.port}/slow-kernel.zip`,
      sha256: '',
    };

    await app.page.evaluate((kernel) => {
      window.__dlDone = null;
      window.__TAURI_INTERNALS__
        .invoke('install_kernel_from_catalog', { kernel })
        .then((res) => (window.__dlDone = { ok: true, res }))
        .catch((err) => (window.__dlDone = { ok: false, err: String(err) }));
    }, slowCatalogKernel);

    // Wait until KernelsPage renders the live progress bar with MB/s speed & Cancel button AND .part exists on disk
    const cancelBtn = app.page.locator(`[data-testid="cancel-dl-btn-${slowCatalogKernel.id}"]`);
    const progWrap = app.page.locator(`[data-testid="kernel-dl-progress-${slowCatalogKernel.id}"]`);
    await cancelBtn.waitFor({ state: 'visible', timeout: 10000 });
    await progWrap.waitFor({ state: 'visible', timeout: 10000 });
    const dlProg = await waitForCondition(
      async () => {
        const txt = (await progWrap.textContent()) || '';
        const engDir = path.join(dataDir, 'engines');
        let bytes = 0;
        if (fs.existsSync(engDir)) {
          for (const d of fs.readdirSync(engDir)) {
            if (d.startsWith('.staging')) {
              const part = path.join(engDir, d, 'package.zip.part');
              if (fs.existsSync(part)) bytes = fs.statSync(part).size;
            }
          }
        }
        return bytes > 120000 && txt.includes('/s') ? { bytes, progressText: txt.trim() } : null;
      },
      10000,
      150,
      'live speed/ETA UI progress + .part file'
    );
    await cancelBtn.scrollIntoViewIfNeeded();
    await app.page.waitForTimeout(200);
    await snap('05a-kernel-download-speed-cancel.png');

    // Click the REAL UI Cancel Download button!
    const cancelStarted = Date.now();
    await cancelBtn.click();
    const dlResult = await waitForCondition(
      () => app.page.evaluate(() => window.__dlDone),
      5000,
      100,
      'download promise settled after UI cancel'
    );
    const cancelMs = Date.now() - cancelStarted;
    if (dlResult.ok !== false || !String(dlResult.err).includes('取消')) {
      throw new Error(`UI cancel failed: dlResult=${JSON.stringify(dlResult)}`);
    }
    await cancelBtn.waitFor({ state: 'hidden', timeout: 5000 });
    // Verify ZERO .staging / .part remnants left in dataDir/engines
    const leftoverStages = fs.existsSync(path.join(dataDir, 'engines'))
      ? fs.readdirSync(path.join(dataDir, 'engines')).filter((n) => n.startsWith('.staging'))
      : [];
    if (leftoverStages.length > 0) {
      throw new Error(`Leftover staging dirs after cancel: ${JSON.stringify(leftoverStages)}`);
    }

    // Also test real install_kernel_from_zip with Camoucat-structured ZIP and remove cleanly
    const mockCamouZip = path.join(tempRoot, 'camoucat-contract.zip');
    fs.writeFileSync(
      mockCamouZip,
      buildStoreZip([
        { name: 'camoucat/camoucat.exe', content: Buffer.from('MZ-mock-camoucat-binary') },
        { name: 'camoucat/application.ini', content: '[App]\nName=Camoucat\nVersion=159.0-beta.52\n' },
      ])
    );
    const installedMockCat = await app.invoke('install_kernel_from_zip', {
      family: 'camoucat',
      name: 'Camoucat Local ZIP',
      version: '159.0-test',
      zipPath: mockCamouZip,
      expectedSha256: '',
    });
    if (!installedMockCat?.executable?.endsWith('camoucat.exe')) {
      throw new Error(`Camoucat ZIP install failed: ${JSON.stringify(installedMockCat)}`);
    }
    await app.invoke('remove_installed_kernel', { kernelId: installedMockCat.id });

    // Test multi-kernel hot-switch between Fingerprint-Chromium 148 and System Google Chrome
    const beforePill = (await app.page.locator('[data-testid="topbar-kernel-pill"]').textContent())?.trim();
    const sysSwitchBtn = app.page.locator('[data-testid="activate-kernel-system"]');
    let switchedPill = '';
    let restoredPill = '';
    if ((await sysSwitchBtn.count()) > 0) {
      await sysSwitchBtn.click();
      await waitForCondition(
        async () => {
          const txt = (await app.page.locator('[data-testid="topbar-kernel-pill"]').textContent())?.trim();
          return txt && txt !== beforePill ? txt : null;
        },
        5000,
        150,
        'topbar kernel pill switched to system Chrome'
      );
      switchedPill = (await app.page.locator('[data-testid="topbar-kernel-pill"]').textContent())?.trim();
      await app.page.waitForTimeout(300);
      await snap('05-kernels-multi-switch-system.png');

      // Switch back to Fingerprint-Chromium 148
      await app.page.locator(`[data-testid="activate-kernel-${fpKernelId}"]`).click();
      await waitForCondition(
        async () => {
          const txt = (await app.page.locator('[data-testid="topbar-kernel-pill"]').textContent())?.trim();
          return txt && txt.includes('FP-Chromium');
        },
        5000,
        150,
        'topbar kernel pill restored to FP-Chromium'
      );
      restoredPill = (await app.page.locator('[data-testid="topbar-kernel-pill"]').textContent())?.trim();
    }
    await app.page.waitForTimeout(300);
    await snap('06-kernels-fp-chromium-active.png');

    // Optional: if REAL Camoucat is installed in shared engines, run real Gecko launch test!
    let realCamoucatTest = { installed: false };
    const kernelsNow = await app.invoke('list_installed_kernels');
    const realCat = kernelsNow.find((k) => k.family === 'camoucat');
    if (realCat) {
      console.log(`Real Camoucat detected (${realCat.version}), launching under WinSta0\\LumaBrowseBg...`);
      const fpCat = await app.invoke('generate_fingerprint', { os: 'windows' });
      const [catId] = await app.invoke('save_profile', {
        id: 0,
        config: {
          ...boot0.prefs.quick,
          name: 'Camoucat Gecko 实测',
          runtime: 'camoucat',
          home: `http://127.0.0.1:${servers.echo.port}/camoucat-gecko-ok`,
          fingerprint: fpCat,
        },
        count: 1,
      });
      await app.invoke('open_profile', { id: catId });
      const catBoot = await app.invoke('get_bootstrap_state');
      const catSess = catBoot.running.find((r) => r.profileId === catId);
      if (catSess) trackedPids.add(catSess.pid);
      const geckoHit = await waitForCondition(
        () => servers.hits.find((h) => h.url === '/camoucat-gecko-ok'),
        25000,
        400,
        'real Camoucat HTTP hit'
      );
      const userJsPath = path.join(dataDir, 'sessions', String(catId), 'user.js');
      const userJsOk = fs.existsSync(userJsPath) && fs.readFileSync(userJsPath, 'utf8').includes('network.proxy.http_port');
      await app.invoke('close_profile', { id: catId });
      realCamoucatTest = {
        installed: true,
        version: realCat.version,
        geckoHitUrl: geckoHit.url,
        geckoUserAgent: geckoHit.ua,
        userJsVerified: userJsOk,
      };
    }

    report.suites.suite4_kernelsAndCancel = {
      streamingPartBytesBeforeCancel: dlProg.bytes,
      cancelLatencyMs: cancelMs,
      leftoverStagingDirs: leftoverStages.length,
      camoucatZipInstallAndRemoveOk: true,
      kernelSwitchTopbarPills: { beforePill, switchedPill, restoredPill },
      realCamoucatTest,
    };
    console.log('Suite 4 PASSED:', JSON.stringify(report.suites.suite4_kernelsAndCancel));

    // =========================================================================
    // SUITE 5: Refined Activity Drawer (Level Filters + Copy + Dual Theme)
    // =========================================================================
    console.log('Suite 5/5: Refined Activity Drawer (Filters + Copy + Light/Dark)...');
    await app.page.locator('[data-nav="windows"]').click();
    await app.page.waitForTimeout(300);

    await app.page.locator('[data-testid="topbar-activity-btn"]').click();
    await app.page.locator('[data-testid="activity-filter-bar"]').waitFor({ state: 'visible', timeout: 5000 });
    await app.page.waitForTimeout(300);
    await snap('07-activity-drawer-light.png');

    // Filter to warn (should include the cancelled download warning!)
    await app.page.locator('[data-testid="activity-filter-warn"]').click();
    await app.page.waitForTimeout(200);
    const warnCount = await app.page.locator('[data-testid="activity-item-warn"]').count();
    if (warnCount < 1) {
      throw new Error(`Expected >=1 warn activity entry from cancelled download, got ${warnCount}`);
    }
    // Copy detail from first warn item and verify real Windows clipboard
    await app.page.locator('[data-testid^="activity-copy-"]').first().click();
    await app.page.waitForTimeout(200);
    const copiedActivity = getClipboardText();
    if (!copiedActivity.includes('取消')) {
      throw new Error(`Activity clipboard copy mismatch: ${copiedActivity}`);
    }

    // Back to All filter and switch to Dark Mode
    await app.page.locator('[data-testid="activity-filter-all"]').click();
    await app.invoke('window_set_theme', { theme: 'dark' });
    await app.page.waitForTimeout(350);
    await snap('08-activity-drawer-dark.png');

    // Close drawer and capture Dark Mode WindowsPage with color dots & custom order
    await app.page.keyboard.press('Escape');
    await app.page.waitForTimeout(300);
    await snap('09-windows-color-dots-dark.png');

    // Restore light theme and test clear activity logs
    await app.invoke('window_set_theme', { theme: 'light' });
    await app.page.locator('[data-testid="topbar-activity-btn"]').click();
    await app.page.locator('[data-testid="activity-clear-btn"]').click();
    await app.page.waitForTimeout(250);
    const afterClearCount = await app.page.locator('[data-testid^="activity-item-"]').count();
    if (afterClearCount !== 0) {
      throw new Error(`Expected 0 activities after clear, got ${afterClearCount}`);
    }

    report.suites.suite5_activityDrawer = {
      warnEntriesFiltered: warnCount,
      copiedClipboardVerified: true,
      clearedToZero: true,
    };
    console.log('Suite 5 PASSED:', JSON.stringify(report.suites.suite5_activityDrawer));

    report.consoleErrors = app.consoleErrors;
    report.pageErrors = app.pageErrors;
  } finally {
    if (app) await gracefulStop(app);
    servers.echo.server.close();
    servers.slow.server.close();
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

  if (fg.count > 0) {
    throw new Error(`Foreground focus stolen! ${JSON.stringify(fg.matches)}`);
  }
  if (report.consoleErrors.length > 0 || report.pageErrors.length > 0) {
    throw new Error(
      `Console/Page errors: ${JSON.stringify({ c: report.consoleErrors, p: report.pageErrors })}`
    );
  }
  console.log(`ALL_V24_RESILIENCE_SUITES_PASSED screenshots=${report.screenshots.length}`);
}

main().catch((err) => {
  console.error('E2E v2.4 FAILED:', err);
  process.exit(1);
});
