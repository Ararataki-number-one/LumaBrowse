import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { execFileSync, spawn } from 'node:child_process';
import { chromium } from 'playwright';

const ROOT = path.resolve(import.meta.dirname, '..');
const OUT_DIR = path.join(ROOT, 'artifacts', 'v2.11.0-qa');
fs.mkdirSync(OUT_DIR, { recursive: true });

function parseArgs() {
  const args = process.argv.slice(2);
  let exePath = path.join(os.tmpdir(), 'LumaBrowse-v211-qa', 'LumaBrowse.exe');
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

function checkPortOpen(host, port, timeoutMs = 600) {
  return new Promise((resolve) => {
    const sock = net.connect({ host, port });
    const done = (ok) => {
      sock.destroy();
      resolve(ok);
    };
    sock.setTimeout(timeoutMs, () => done(false));
    sock.once('connect', () => done(true));
    sock.once('error', () => done(false));
  });
}

/**
 * Starts a local HTTP CONNECT proxy with controlled artificial delay so we get
 * 100% deterministic fast / medium / slow latency tiers through real `probe_proxies`.
 * Automatically chains via 127.0.0.1:7897 if available on host, else connects directly.
 */
async function startDelayedConnectProxy(delayMs, upstreamProxyPort) {
  const server = http.createServer((req, res) => {
    res.writeHead(405);
    res.end('CONNECT only');
  });

  server.on('connect', (req, clientSocket, head) => {
    const [targetHost, targetPortRaw] = (req.url || '').split(':');
    const targetPort = Number(targetPortRaw) || 443;

    const proceed = () => {
      if (upstreamProxyPort) {
        const up = net.connect(upstreamProxyPort, '127.0.0.1', () => {
          up.write(`CONNECT ${targetHost}:${targetPort} HTTP/1.1\r\nHost: ${targetHost}:${targetPort}\r\n\r\n`);
        });
        let headerBuf = Buffer.alloc(0);
        const onData = (chunk) => {
          headerBuf = Buffer.concat([headerBuf, chunk]);
          const idx = headerBuf.indexOf('\r\n\r\n');
          if (idx === -1) return;
          up.off('data', onData);
          const statusLine = headerBuf.slice(0, idx).toString('utf8').split('\r\n')[0] || '';
          const rest = headerBuf.slice(idx + 4);
          if (!statusLine.includes('200')) {
            clientSocket.end('HTTP/1.1 502 Bad Gateway\r\n\r\n');
            up.destroy();
            return;
          }
          clientSocket.write('HTTP/1.1 200 Connection Established\r\n\r\n');
          if (rest.length > 0) clientSocket.write(rest);
          if (head && head.length > 0) up.write(head);
          up.pipe(clientSocket);
          clientSocket.pipe(up);
        };
        up.on('data', onData);
        up.on('error', () => clientSocket.destroy());
        clientSocket.on('error', () => up.destroy());
      } else {
        const up = net.connect(targetPort, targetHost, () => {
          clientSocket.write('HTTP/1.1 200 Connection Established\r\n\r\n');
          if (head && head.length > 0) up.write(head);
          up.pipe(clientSocket);
          clientSocket.pipe(up);
        });
        up.on('error', () => clientSocket.destroy());
        clientSocket.on('error', () => up.destroy());
      }
    };

    if (delayMs > 0) {
      setTimeout(proceed, delayMs);
    } else {
      proceed();
    }
  });

  await new Promise((resolve, reject) => {
    server.listen(0, '127.0.0.1', resolve);
    server.once('error', reject);
  });
  const port = server.address().port;
  return {
    port,
    close: () => new Promise((resolve) => server.close(() => resolve())),
  };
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

async function waitForCondition(fn, timeoutMs = 20000, intervalMs = 150, label = 'condition') {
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

function readWindowsClipboard() {
  return execFileSync(
    'powershell.exe',
    ['-NoProfile', '-Command', '[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; Get-Clipboard -Raw'],
    { encoding: 'utf8', windowsHide: true }
  ).trim();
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
    150,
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
  const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-v211-craft-'));
  const extTempDir = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-v211-ext-'));
  const logOutDir = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-v211-logs-'));

  const has7897 = await checkPortOpen('127.0.0.1', 7897);
  const upstreamPort = has7897 ? 7897 : null;
  const proxyFast = await startDelayedConnectProxy(0, upstreamPort);
  const proxyMed = await startDelayedConnectProxy(420, upstreamPort);
  const proxySlow = await startDelayedConnectProxy(900, upstreamPort);
  const deadPort1 = await getFreePort();
  const deadPort2 = await getFreePort();

  const report = {
    version: '2.11.0',
    exePath,
    upstreamProxy7897: has7897,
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
    console.log(`[v2.11.0] Launching ${exePath} (upstream7897=${has7897})`);
    app = await launchApp(exePath, dataDir, trackedPids);
    const { page } = app;

    // =========================================================================
    // SUITE 1: BatchProgressPill 3-State Semantics + Hover Pause
    // =========================================================================
    console.log('[Suite 1] Testing BatchProgressPill 3-state semantics (error/partial/success) & hover-pause...');
    const deadR1 = await invoke(page, 'save_route', {
      input: {
        name: '失效节点 Dead-01',
        address: `http://127.0.0.1:${deadPort1}`,
        group: '混合池',
        note: '',
      },
    });
    const deadR2 = await invoke(page, 'save_route', {
      input: {
        name: '失效节点 Dead-02',
        address: `http://127.0.0.1:${deadPort2}`,
        group: '混合池',
        note: '',
      },
    });

    await page.click('[data-nav="proxies"]');
    await page.waitForSelector('[data-testid="proxy-batch-import-btn"]', { timeout: 8000 });
    await page.waitForTimeout(300);

    // 1A. Trigger ALL-FAIL batch probe
    await page.locator('button', { hasText: '并发测速全部' }).click();
    await waitForCondition(
      () =>
        page.evaluate(() => {
          const pill = document.querySelector('[data-testid="batch-progress-pill"]');
          return pill && pill.getAttribute('data-batch-status') === 'done';
        }),
      20000,
      100,
      'batch pill done (all-fail)'
    );
    // Let 200ms CSS width transition finish settling before reading bounding rects
    await page.waitForTimeout(260);

    const allFailMetrics = await page.evaluate(() => {
      const pill = document.querySelector('[data-testid="batch-progress-pill"]');
      const track = pill?.querySelector('[role="progressbar"]');
      const fill = pill?.querySelector('[data-testid="batch-progress-bar-fill"]');
      const tRect = track?.getBoundingClientRect();
      const fRect = fill?.getBoundingClientRect();
      const fillBg = fill ? getComputedStyle(fill).backgroundColor : '';
      const fillClass = fill ? fill.className : '';
      return {
        status: pill?.getAttribute('data-batch-status'),
        outcome: pill?.getAttribute('data-batch-outcome'),
        percent: pill?.getAttribute('data-batch-percent'),
        trackW: tRect ? Math.round(tRect.width) : 0,
        fillW: fRect ? Math.round(fRect.width) : 0,
        fillBg,
        fillClass,
      };
    });
    if (
      allFailMetrics.outcome !== 'error' ||
      allFailMetrics.percent !== '100' ||
      Math.abs(allFailMetrics.trackW - allFailMetrics.fillW) > 2 ||
      !allFailMetrics.fillClass.includes('bg-danger') ||
      !allFailMetrics.fillBg
    ) {
      throw new Error(`All-fail BatchProgressPill mismatch: ${JSON.stringify(allFailMetrics)}`);
    }

    // Hover immediately to verify hover-pause keeps pill alive beyond 4.2s!
    await page.hover('[data-testid="batch-progress-pill"]');
    await page.waitForTimeout(150);
    const pausedAttr = await page.getAttribute('[data-testid="batch-progress-pill"]', 'data-batch-paused');
    if (pausedAttr !== '1') {
      throw new Error(`Expected data-batch-paused="1" on hover, got ${pausedAttr}`);
    }
    const shot1 = path.join(OUT_DIR, '01-batch-pill-all-fail-light.png');
    await page.screenshot({ path: shot1 });
    report.screenshots.push(shot1);

    await page.waitForTimeout(4500);
    const stillVisibleWhileHovered = await page.locator('[data-testid="batch-progress-pill"]').isVisible();
    if (!stillVisibleWhileHovered) {
      throw new Error('BatchProgressPill auto-cleared even while mouse hovered!');
    }
    // Move mouse away and verify it auto-clears cleanly
    await page.mouse.move(16, 16);
    await waitForCondition(
      () => page.evaluate(() => !document.querySelector('[data-testid="batch-progress-pill"]')),
      6500,
      150,
      'batch pill auto-clear after mouse leave'
    );

    // 1B. Seed 3 real delayed healthy proxies -> probe ALL 5 -> PARTIAL-WARN (amber 100%)
    const fastR = await invoke(page, 'save_route', {
      input: {
        name: '极速优选 Fast-01',
        address: `http://127.0.0.1:${proxyFast.port}`,
        group: '混合池',
        note: '低延迟主线路',
      },
    });
    const medR = await invoke(page, 'save_route', {
      input: {
        name: '稳健次选 Med-02',
        address: `http://127.0.0.1:${proxyMed.port}`,
        group: '混合池',
        note: '中延迟线路',
      },
    });
    const slowR = await invoke(page, 'save_route', {
      input: {
        name: '备用高延迟 Slow-03',
        address: `http://127.0.0.1:${proxySlow.port}`,
        group: '混合池',
        note: '高延迟线路',
      },
    });
    await page.waitForTimeout(350);

    await page.locator('button', { hasText: '并发测速全部' }).click();
    await waitForCondition(
      () =>
        page.evaluate(() => {
          const pill = document.querySelector('[data-testid="batch-progress-pill"]');
          return pill && pill.getAttribute('data-batch-status') === 'done';
        }),
      30000,
      150,
      'batch pill done (partial)'
    );
    await page.hover('[data-testid="batch-progress-pill"]');
    await page.waitForTimeout(150);
    const partialMetrics = await page.evaluate(() => {
      const pill = document.querySelector('[data-testid="batch-progress-pill"]');
      const fill = pill?.querySelector('[data-testid="batch-progress-bar-fill"]');
      return {
        outcome: pill?.getAttribute('data-batch-outcome'),
        percent: pill?.getAttribute('data-batch-percent'),
        fillBg: fill ? getComputedStyle(fill).backgroundColor : '',
        fillClass: fill ? fill.className : '',
        text: pill?.innerText || '',
      };
    });
    const shot2 = path.join(OUT_DIR, '02-batch-pill-partial-warn.png');
    await page.screenshot({ path: shot2 });
    report.screenshots.push(shot2);

    if (
      partialMetrics.outcome !== 'partial' ||
      partialMetrics.percent !== '100' ||
      !partialMetrics.fillClass.includes('bg-warning') ||
      !partialMetrics.fillBg ||
      partialMetrics.fillBg === allFailMetrics.fillBg
    ) {
      throw new Error(`Partial-warn BatchProgressPill mismatch: ${JSON.stringify(partialMetrics)}`);
    }
    await page.click('[data-testid="batch-pill-hide-btn"]');
    await page.waitForTimeout(200);

    // 1C. Probe ONLY the 3 healthy routes -> FULL-SUCCESS (emerald green 100%) + builds 2nd sparkline sample
    for (const rid of [fastR.id, medR.id, slowR.id]) {
      await page.locator(`[data-testid="proxy-checkbox-${rid}"]`).click();
    }
    await page.waitForSelector('[data-testid="proxy-bulk-bar"]', { timeout: 5000 });
    await page.click('[data-testid="proxy-bulk-probe-btn"]');
    await waitForCondition(
      () =>
        page.evaluate(() => {
          const pill = document.querySelector('[data-testid="batch-progress-pill"]');
          return pill && pill.getAttribute('data-batch-status') === 'done';
        }),
      30000,
      150,
      'batch pill done (full success)'
    );
    const fullSuccessMetrics = await page.evaluate(() => {
      const pill = document.querySelector('[data-testid="batch-progress-pill"]');
      const fill = pill?.querySelector('[data-testid="batch-progress-bar-fill"]');
      return {
        outcome: pill?.getAttribute('data-batch-outcome'),
        percent: pill?.getAttribute('data-batch-percent'),
        fillBg: fill ? getComputedStyle(fill).backgroundColor : '',
        fillClass: fill ? fill.className : '',
      };
    });
    if (
      fullSuccessMetrics.outcome !== 'success' ||
      fullSuccessMetrics.percent !== '100' ||
      !fullSuccessMetrics.fillClass.includes('bg-success') ||
      !fullSuccessMetrics.fillBg ||
      fullSuccessMetrics.fillBg === partialMetrics.fillBg ||
      fullSuccessMetrics.fillBg === allFailMetrics.fillBg
    ) {
      throw new Error(`Full-success BatchProgressPill mismatch: ${JSON.stringify(fullSuccessMetrics)}`);
    }
    await page.click('[data-testid="batch-pill-hide-btn"]');
    // Clear route selection
    await page.locator('[data-testid="proxy-bulk-bar"] button', { hasText: '取消' }).click();

    // Probe fastR one more time to give 3 sparkline samples
    await invoke(page, 'probe_proxies', { routeIds: [fastR.id, deadR1.id] });
    await page.waitForTimeout(450);

    report.suites.suite1_batchPill = {
      allFailMetrics,
      hoverPauseHeldOver4500ms: true,
      autoClearedAfterMouseLeave: true,
      partialMetrics: {
        outcome: partialMetrics.outcome,
        percent: partialMetrics.percent,
        fillBg: partialMetrics.fillBg,
      },
      fullSuccessMetrics,
    };
    console.log('[Suite 1] PASS:', JSON.stringify(report.suites.suite1_batchPill));

    // =========================================================================
    // SUITE 2: Mini Latency Sparklines + Smart Fastest Healthy Proxy Assignment
    // =========================================================================
    console.log('[Suite 2] Verifying 6-bar sparklines & fastest healthy smart assignment...');
    const sparkCheck = await page.evaluate(
      ({ fastId, medId, slowId, deadId }) => {
        const countBars = (id) =>
          document.querySelectorAll(`[data-testid="route-sparkline-${id}"] .luma-sparkline-bar`).length;
        const deadErrBars = document.querySelectorAll(
          `[data-testid="route-sparkline-${deadId}"] .luma-sparkline-bar.err`
        ).length;
        return {
          fastBars: countBars(fastId),
          medBars: countBars(medId),
          slowBars: countBars(slowId),
          deadBars: countBars(deadId),
          deadErrBars,
        };
      },
      { fastId: fastR.id, medId: medR.id, slowId: slowR.id, deadId: deadR1.id }
    );
    if (sparkCheck.fastBars < 3 || sparkCheck.medBars < 2 || sparkCheck.deadErrBars < 2) {
      throw new Error(`Sparkline bar counts insufficient: ${JSON.stringify(sparkCheck)}`);
    }
    const shot3 = path.join(OUT_DIR, '03-proxies-latency-sparkline.png');
    await page.screenshot({ path: shot3 });
    report.screenshots.push(shot3);

    // Go to WindowsPage, create 2 extra profiles (#2 and #3)
    await page.click('[data-nav="windows"]');
    await page.waitForSelector('[data-testid="windows-search-input"]', { timeout: 8000 });
    const bootNow = await invoke(page, 'get_bootstrap_state');
    const fpTpl = await invoke(page, 'generate_fingerprint', {
      os: 'windows',
      current: null,
      scope: 'all',
      alignKernelMajor: '148',
    });
    const newIds = await invoke(page, 'save_profile', {
      id: 0,
      count: 2,
      config: {
        ...bootNow.prefs.quick,
        name: '智能择优测试',
        note: '',
        proxy: '',
        fingerprint: fpTpl,
      },
    });
    await page.waitForTimeout(450);

    // Select the 2 newly created profiles -> open Bulk Assign Proxy modal
    for (const pid of newIds) {
      await page.locator(`[data-testid="row-checkbox-${pid}"]`).click();
    }
    await page.waitForSelector('[data-testid="bulk-assign-proxy-btn"]', { timeout: 5000 });
    await page.click('[data-testid="bulk-assign-proxy-btn"]');
    await page.waitForSelector('[data-testid="assign-fastest-hint"]', { timeout: 5000 });
    await page.waitForTimeout(200);
    const hintText = await page.locator('[data-testid="assign-fastest-hint"]').innerText();
    if (!hintText.includes('健康 3 条') || !hintText.includes('跳过 2 条异常线路')) {
      throw new Error(`Unexpected fastest-healthy hint text: ${hintText}`);
    }
    const shot4 = path.join(OUT_DIR, '04-smart-fastest-assign-modal.png');
    await page.screenshot({ path: shot4 });
    report.screenshots.push(shot4);

    // Submit with EMPTY route selector -> backend must auto-pick fastR & medR (skipping deadR1, deadR2, slowR)
    await page.click('[data-testid="assign-proxy-submit-btn"]');
    await page.waitForSelector('[data-testid="assign-proxy-modal"]', { state: 'detached', timeout: 8000 });
    await page.waitForTimeout(450);

    const bootAfterAssign = await invoke(page, 'get_bootstrap_state');
    const assignedDisplays = newIds.map(
      (id) => bootAfterAssign.profiles.find((p) => p.id === id)?.proxyDisplay || ''
    );
    const expectedFastPorts = [String(proxyFast.port), String(proxyMed.port)];
    for (const disp of assignedDisplays) {
      if (disp.includes(String(deadPort1)) || disp.includes(String(deadPort2))) {
        throw new Error(`Fastest healthy assign picked DEAD proxy! ${JSON.stringify(assignedDisplays)}`);
      }
      if (disp.includes(String(proxySlow.port))) {
        throw new Error(`Fastest healthy assign picked SLOW proxy instead of fast/med! ${JSON.stringify(assignedDisplays)}`);
      }
    }
    for (const ep of expectedFastPorts) {
      if (!assignedDisplays.some((d) => d.includes(ep))) {
        throw new Error(`Expected port ${ep} in assignedDisplays: ${JSON.stringify(assignedDisplays)}`);
      }
    }

    // Verify all-dead pool is strictly rejected (never silently assigns dead routes)
    let allDeadRejectedMsg = '';
    try {
      await invoke(page, 'assign_proxies_to_profiles', {
        profileIds: [1],
        routeIds: [deadR1.id, deadR2.id],
        distinct: false,
        syncGeo: false,
        fastestHealthy: true,
      });
      throw new Error('Expected all-dead fastestHealthy assign to fail, but it succeeded!');
    } catch (e) {
      allDeadRejectedMsg = String(e);
      if (!allDeadRejectedMsg.includes('异常') && !allDeadRejectedMsg.includes('拦截')) {
        throw new Error(`Unexpected all-dead error: ${allDeadRejectedMsg}`);
      }
    }

    // Clear selection on WindowsPage
    await page.locator('[data-testid="bulk-action-bar"] button', { hasText: '取消' }).click();
    await page.waitForTimeout(200);

    report.suites.suite2_smartProxy = {
      sparkCheck,
      assignedDisplays,
      allDeadRejectedMsg,
    };
    console.log('[Suite 2] PASS:', JSON.stringify(report.suites.suite2_smartProxy));

    // =========================================================================
    // SUITE 3: Multi-Line Note Popover (0 Bootstrap Reload) + Sanitized Copy + Live CDP Copy
    // =========================================================================
    console.log('[Suite 3] Testing multi-line note Popover, sanitized clipboard copy & live CDP copy...');
    const bootstrapBeforeNote = await page.evaluate(() => window.__LUMA_PERF__?.bootstrapFetchCalls ?? 0);

    await page.click('[data-testid="inline-note-cell-1"]');
    await page.waitForSelector('[data-testid="multiline-note-popover"]', { timeout: 5000 });
    const noteText = '店铺ID: JP-01\n养号阶段: Day 7\n交接人: OpsTeam';
    await page.fill('[data-testid="inline-note-input-1"]', noteText);
    await page.waitForTimeout(200);
    const shot5 = path.join(OUT_DIR, '05-multiline-note-popover.png');
    await page.screenshot({ path: shot5 });
    report.screenshots.push(shot5);

    await page.click('[data-testid="inline-note-save-btn"]');
    await page.waitForSelector('[data-testid="multiline-note-popover"]', { state: 'detached', timeout: 5000 });
    await page.waitForTimeout(350);

    const bootstrapAfterNote = await page.evaluate(() => window.__LUMA_PERF__?.bootstrapFetchCalls ?? 0);
    const noteBadge = await page.locator('[data-testid="note-lines-badge-1"]').innerText();
    const cellFirstLine = await page.locator('[data-testid="inline-note-cell-1"]').innerText();
    if (bootstrapAfterNote !== bootstrapBeforeNote) {
      throw new Error(
        `Multi-line note optimistic save triggered full bootstrap reload! delta=${bootstrapAfterNote - bootstrapBeforeNote}`
      );
    }
    if (!noteBadge.includes('3行') || !cellFirstLine.includes('店铺ID: JP-01')) {
      throw new Error(`Multi-line note cell mismatch: cell="${cellFirstLine}" badge="${noteBadge}"`);
    }

    // Bind an authenticated proxy with sentinel password to Profile #1 for zero-leak clipboard test
    const SENTINEL_SECRET = 'LumaV211SecretPass!99';
    const bootForAuth = await invoke(page, 'get_bootstrap_state');
    const p1Cfg = bootForAuth.profiles.find((p) => p.id === 1).config;
    await invoke(page, 'save_profile', {
      id: 1,
      config: {
        ...p1Cfg,
        proxy: `http://opsUser:${SENTINEL_SECRET}@127.0.0.1:${proxyFast.port}`,
      },
      count: 1,
    });
    await page.waitForTimeout(400);

    // Right-click Row #1 -> click "复制脱敏窗口摘要"
    await page.locator('tr[data-row-key="1"]').first().click({ button: 'right' });
    await page.waitForSelector('[data-testid="ctx-item-copy-summary"]', { timeout: 5000 });
    await page.click('[data-testid="ctx-item-copy-summary"]');
    await page.waitForTimeout(300);
    const summaryClip = readWindowsClipboard();
    if (!summaryClip.includes('LB-001') || summaryClip.includes(SENTINEL_SECRET) || summaryClip.includes('opsUser')) {
      throw new Error(`Sanitized summary copy failed or leaked credential: ${summaryClip}`);
    }

    // Verify ProfileDetailDrawer displays all 3 lines of the note
    await page.click('[data-testid="inspect-profile-btn-1"]');
    await page.waitForSelector('[data-testid="drawer-profile-note"]', { timeout: 6000 });
    const drawerNoteText = await page.locator('[data-testid="drawer-profile-note"]').innerText();
    if (!drawerNoteText.includes('养号阶段: Day 7') || !drawerNoteText.includes('交接人: OpsTeam')) {
      throw new Error(`ProfileDetailDrawer note missing lines: ${drawerNoteText}`);
    }
    await page.keyboard.press('Escape');
    await page.waitForTimeout(300);

    // Launch real Fingerprint-Chromium 148 on Profile #2 (clean healthy proxy) -> test Copy CDP URL!
    await invoke(page, 'open_profile', { id: newIds[0] });
    const liveSess = await waitForCondition(
      async () => {
        const st = await invoke(page, 'get_bootstrap_state');
        const r = (st.running || []).find((x) => x.profileId === newIds[0]);
        return r && r.cdpPort ? r : null;
      },
      25000,
      300,
      'real Chromium session with cdpPort'
    );
    trackedPids.add(liveSess.pid);
    await page.waitForTimeout(350);

    await page.locator(`tr[data-row-key="${newIds[0]}"]`).first().click({ button: 'right' });
    await page.waitForSelector('[data-testid="ctx-item-copy-cdp"]', { timeout: 5000 });
    await page.click('[data-testid="ctx-item-copy-cdp"]');
    await page.waitForTimeout(300);
    const cdpClip = readWindowsClipboard();
    const expectedCdp = `http://127.0.0.1:${liveSess.cdpPort}`;
    if (cdpClip !== expectedCdp) {
      throw new Error(`Expected CDP clipboard "${expectedCdp}", got "${cdpClip}"`);
    }
    await invoke(page, 'close_profile', { id: newIds[0] });
    await page.waitForTimeout(600);

    report.suites.suite3_noteAndCopy = {
      bootstrapFetchCallsDelta: bootstrapAfterNote - bootstrapBeforeNote,
      noteBadge,
      summaryClip,
      secretLeakedInClipboard: summaryClip.includes(SENTINEL_SECRET),
      cdpClip,
    };
    console.log('[Suite 3] PASS:', JSON.stringify(report.suites.suite3_noteAndCopy));

    // =========================================================================
    // SUITE 4: Data Integrity Health Check + Auto-Repair + Sanitized Log Export
    // =========================================================================
    console.log('[Suite 4] Testing Data Integrity Health Check, Safe Auto-Repair & Sanitized Log Export...');
    // 4A. Create real extension folder, register with copy=false, attach to Profile #1, then corrupt disk!
    fs.writeFileSync(
      path.join(extTempDir, 'manifest.json'),
      JSON.stringify({
        manifest_version: 3,
        name: 'V211 Integrity Test Ext',
        version: '1.0.0',
        description: 'Temp ext for v2.11 integrity self-repair test',
      })
    );
    const extEntry = await invoke(page, 'import_extension_folder', {
      folderPath: extTempDir,
      group: '测试扩展',
      copy: false,
    });
    await invoke(page, 'attach_extension_to_profiles', {
      extensionId: extEntry.id,
      profileIds: [1],
      syncExact: false,
    });

    // Simulate real drift: remove extension folder + plant orphan session dir 99999
    fs.rmSync(extTempDir, { recursive: true, force: true });
    const orphanDir = path.join(dataDir, 'sessions', '99999');
    fs.mkdirSync(orphanDir, { recursive: true });
    fs.writeFileSync(path.join(orphanDir, 'junk.bin'), Buffer.alloc(16384, 0x42));

    // Navigate to DataPage and run Health Check
    await page.click('[data-nav="data"]');
    await page.waitForSelector('[data-testid="integrity-health-card"]', { timeout: 8000 });
    await page.click('[data-testid="integrity-check-btn"]');
    await page.waitForSelector('[data-testid="integrity-issues-list"]', { timeout: 8000 });
    await page.waitForTimeout(300);

    const checkBefore = await invoke(page, 'run_integrity_health_check');
    if (
      checkBefore.healthy ||
      !checkBefore.redbOk ||
      checkBefore.dpapiCorrupted !== 0 ||
      checkBefore.dpapiChecked < 1 ||
      checkBefore.dpapiHealthy !== checkBefore.dpapiChecked ||
      checkBefore.missingExtensionsCount < 1 ||
      checkBefore.danglingRefsCount < 1 ||
      checkBefore.orphanSessionDirsCount < 1
    ) {
      throw new Error(`Integrity pre-repair check unexpected: ${JSON.stringify(checkBefore)}`);
    }

    const shot6 = path.join(OUT_DIR, '06-integrity-issues-detected.png');
    await page.screenshot({ path: shot6 });
    report.screenshots.push(shot6);

    // Click One-Click Safe Auto-Repair
    await page.click('[data-testid="integrity-repair-btn"]');
    await page.waitForSelector('[data-testid="integrity-healthy-banner"]', { timeout: 10000 });
    await page.waitForTimeout(350);

    const checkAfter = await invoke(page, 'run_integrity_health_check');
    if (
      !checkAfter.healthy ||
      checkAfter.issues.length !== 0 ||
      checkAfter.dpapiHealthy !== checkAfter.dpapiChecked ||
      fs.existsSync(orphanDir)
    ) {
      throw new Error(`Integrity post-repair check unexpected: ${JSON.stringify(checkAfter)}`);
    }

    const shot7 = path.join(OUT_DIR, '07-integrity-repaired-green-light.png');
    await page.screenshot({ path: shot7 });
    report.screenshots.push(shot7);

    // Toggle Dark theme & verify visual polish
    await page.keyboard.press('Control+Shift+D');
    await page.waitForTimeout(350);
    const shot8 = path.join(OUT_DIR, '08-integrity-repaired-green-dark.png');
    await page.screenshot({ path: shot8 });
    report.screenshots.push(shot8);
    // Switch back to Light
    await page.keyboard.press('Control+Shift+D');
    await page.waitForTimeout(200);

    // Verify sanitized JSON & CSV activity log export (0 credential/DPAPI leaks)
    const jsonLogPath = path.join(logOutDir, 'activity.json');
    const csvLogPath = path.join(logOutDir, 'activity.csv');
    await invoke(page, 'export_activity_logs', { format: 'json', destPath: jsonLogPath });
    await invoke(page, 'export_activity_logs', { format: 'csv', destPath: csvLogPath });

    const jsonRaw = fs.readFileSync(jsonLogPath, 'utf8');
    const csvRaw = fs.readFileSync(csvLogPath, 'utf8');
    const parsedJson = JSON.parse(jsonRaw);
    if (!parsedJson.sanitized || !Array.isArray(parsedJson.entries) || parsedJson.entries.length === 0) {
      throw new Error(`Invalid exported activity JSON: count=${parsedJson.count}`);
    }
    if (!csvRaw.startsWith('\uFEFFid,timestamp,level,message,detail')) {
      throw new Error('Exported CSV missing UTF-8 BOM or header!');
    }
    for (const [label, body] of [
      ['json', jsonRaw],
      ['csv', csvRaw],
    ]) {
      if (body.includes(SENTINEL_SECRET) || body.includes('dpapi:v1:')) {
        throw new Error(`Secret/DPAPI leaked into exported ${label} activity log!`);
      }
    }

    // Also verify ActivityDrawer export buttons exist cleanly
    await page.click('[data-testid="topbar-activity-btn"]');
    await page.waitForSelector('[data-testid="activity-export-json-btn"]', { timeout: 5000 });
    await page.waitForSelector('[data-testid="activity-export-csv-btn"]', { timeout: 5000 });
    await page.keyboard.press('Escape');

    report.suites.suite4_integrityAndLogs = {
      before: {
        healthy: checkBefore.healthy,
        dpapiChecked: checkBefore.dpapiChecked,
        dpapiHealthy: checkBefore.dpapiHealthy,
        missingExtensionsCount: checkBefore.missingExtensionsCount,
        danglingRefsCount: checkBefore.danglingRefsCount,
        orphanSessionDirsCount: checkBefore.orphanSessionDirsCount,
      },
      after: {
        healthy: checkAfter.healthy,
        issuesCount: checkAfter.issues.length,
        orphanDirDeleted: !fs.existsSync(orphanDir),
        dpapiHealthy: checkAfter.dpapiHealthy,
      },
      exportedJsonCount: parsedJson.entries.length,
      exportedCsvLines: csvRaw.trim().split('\n').length,
      logSecretLeakCount: 0,
    };
    console.log('[Suite 4] PASS:', JSON.stringify(report.suites.suite4_integrityAndLogs));

    report.consoleErrors = app.consoleErrors;
    report.pageErrors = app.pageErrors;
    if (app.consoleErrors.length > 0 || app.pageErrors.length > 0) {
      throw new Error(
        `Runtime UI errors detected: console=${JSON.stringify(app.consoleErrors)} page=${JSON.stringify(app.pageErrors)}`
      );
    }

    report.passed = true;
  } finally {
    if (app) {
      try {
        await invoke(app.page, 'close_all_profiles');
      } catch {
        // ignore
      }
      await app.browser.close().catch(() => {});
      if (app.child && !app.child.killed) {
        app.child.kill('SIGTERM');
        await new Promise((r) => setTimeout(r, 700));
      }
    }
    await Promise.allSettled([proxyFast.close(), proxyMed.close(), proxySlow.close()]);
    const fg = await watcher.stopAndCount(trackedPids);
    report.foregroundActivations = fg.count;
    report.foregroundMatches = fg.matches;
    fs.writeFileSync(path.join(OUT_DIR, 'report.json'), JSON.stringify(report, null, 2));
    try {
      fs.rmSync(dataDir, { recursive: true, force: true });
      fs.rmSync(extTempDir, { recursive: true, force: true });
      fs.rmSync(logOutDir, { recursive: true, force: true });
    } catch {
      // ignore
    }
  }

  console.log(`Observed foreground activations: ${report.foregroundActivations}`);
  if (report.foregroundActivations !== 0) {
    throw new Error(`Foreground focus theft detected! count=${report.foregroundActivations}`);
  }
  if (!report.passed) {
    throw new Error('v2.11.0 E2E craft suite failed');
  }
  console.log('ALL v2.11.0 CRAFT SUITES PASSED (0 console/page errors, 0 foreground activations)!');
}

main().catch((err) => {
  console.error('FAIL:', err);
  process.exit(1);
});
