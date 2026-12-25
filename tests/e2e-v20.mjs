import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { chromium } from 'playwright';

const ROOT = path.resolve(import.meta.dirname, '..');
const OUT_DIR = path.join(ROOT, 'artifacts', 'v2.0.0-qa');
fs.mkdirSync(OUT_DIR, { recursive: true });

function parseArgs() {
  const args = process.argv.slice(2);
  let exePath = path.join(os.tmpdir(), 'LumaBrowse-v2-wave1b-qa', 'LumaBrowse.exe');
  let skipRealExe = false;
  for (let i = 0; i < args.length; i++) {
    if (args[i] === '--exe' && args[i + 1]) exePath = args[++i];
    if (args[i] === '--skip-exe') skipRealExe = true;
  }
  return { exePath, skipRealExe };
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
    req.setTimeout(2500, () => {
      req.destroy(new Error('timeout'));
    });
  });
}

async function waitForHttp(url, timeoutMs = 25000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const res = await httpGetText(url);
      if (res.status && res.status >= 200 && res.status < 500) return res;
    } catch {
      // retry
    }
    await new Promise((r) => setTimeout(r, 250));
  }
  throw new Error(`Timed out waiting for ${url}`);
}

async function assertNoOverflow(page, label, checkTableHorizontal = false) {
  const metrics = await page.evaluate((inspectTable) => {
    const doc = document.documentElement;
    const body = document.body;
    const topbar = document.querySelector('.luma-topbar');
    const tableScrollEl =
      document.querySelector('[data-testid="windows-table"]')?.parentElement ||
      document.querySelector('.luma-table-wrap');
    return {
      innerWidth: window.innerWidth,
      innerHeight: window.innerHeight,
      scrollWidth: Math.max(doc.scrollWidth, body.scrollWidth),
      clientWidth: doc.clientWidth,
      topbarHeight: topbar ? topbar.getBoundingClientRect().height : 0,
      theme: doc.getAttribute('data-theme'),
      tableScrollWidth: inspectTable && tableScrollEl ? tableScrollEl.scrollWidth : 0,
      tableClientWidth: inspectTable && tableScrollEl ? tableScrollEl.clientWidth : 0,
    };
  }, checkTableHorizontal);
  if (metrics.scrollWidth > metrics.clientWidth + 1) {
    throw new Error(
      `Horizontal overflow on ${label}: scrollWidth=${metrics.scrollWidth} > clientWidth=${metrics.clientWidth}`
    );
  }
  if (checkTableHorizontal && metrics.tableClientWidth > 0 && metrics.tableScrollWidth > metrics.tableClientWidth + 1) {
    throw new Error(
      `Table inner horizontal overflow on ${label}: tableScrollWidth=${metrics.tableScrollWidth} > tableClientWidth=${metrics.tableClientWidth}`
    );
  }
  if (metrics.topbarHeight > 56) {
    throw new Error(`Topbar too tall on ${label}: ${metrics.topbarHeight}px (expected single layer <= 54px)`);
  }
  return metrics;
}

async function clearHoverAndFocus(page) {
  await page.mouse.move(8, 8);
  await page.evaluate(() => {
    if (document.activeElement && typeof document.activeElement.blur === 'function') {
      document.activeElement.blur();
    }
  });
  await page.waitForTimeout(260);
}

function resolveHeadlessExecutable() {
  const candidates = [
    'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe',
    'C:\\Program Files (x86)\\Google\\Chrome\\Application\\chrome.exe',
    'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe',
    'C:\\Program Files\\Microsoft\\Edge\\Application\\msedge.exe',
  ];
  return candidates.find((p) => fs.existsSync(p));
}

async function runPartAPreview(report) {
  const port = await getFreePort();
  const viteBin = path.join(ROOT, 'node_modules', 'vite', 'bin', 'vite.js');
  const previewProc = spawn(
    process.execPath,
    [viteBin, 'preview', '--host', '127.0.0.1', '--port', String(port), '--strictPort'],
    { cwd: ROOT, stdio: 'pipe', windowsHide: true }
  );

  const url = `http://127.0.0.1:${port}/`;
  const consoleErrors = [];
  const pageErrors = [];
  let browser;
  try {
    await waitForHttp(url, 20000);
    const executablePath = resolveHeadlessExecutable();
    browser = await chromium.launch({
      headless: true,
      ...(executablePath ? { executablePath } : { channel: 'chrome' }),
    });
    const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
    const page = await context.newPage();

    page.on('console', (msg) => {
      if (msg.type() === 'error') consoleErrors.push(msg.text());
    });
    page.on('pageerror', (err) => pageErrors.push(String(err)));

    await page.goto(url, { waitUntil: 'networkidle' });
    await page.waitForSelector('.luma-shell', { timeout: 15000 });
    await page.waitForTimeout(350);

    const shot = async (name) => {
      const dest = path.join(OUT_DIR, name);
      await page.screenshot({ path: dest });
      report.screenshots.push(dest);
    };

    // 1440x900 Light — all 10 pages + CommandPalette + ProfileDetailDrawer
    const mWin = await assertNoOverflow(page, 'windows-1440-light', true);
    report.checks.push({ name: 'windows-1440-light', ok: true, metrics: mWin });
    await shot('01-windows-1440-light.png');

    // Command palette
    await page.click('[data-testid="topbar-cmd-k"]');
    await page.waitForSelector('[data-testid="command-palette-dialog"]', { timeout: 5000 });
    await page.waitForTimeout(220);
    await shot('02-cmdk-1440-light.png');
    await page.keyboard.press('Escape');
    await page.waitForSelector('[data-testid="command-palette-dialog"]', { state: 'hidden', timeout: 5000 });
    await page.waitForTimeout(200);

    // ProfileDetailDrawer
    await page.click('[data-testid="inspect-profile-btn-1"]');
    await page.waitForSelector('[data-testid="profile-detail-drawer"]', { timeout: 5000 });
    await page.waitForTimeout(260);
    await shot('03-drawer-1440-light.png');
    await page.click('[data-testid="sheet-close"]');
    await page.waitForSelector('[data-testid="profile-detail-drawer"]', { state: 'hidden', timeout: 5000 });
    await page.waitForTimeout(220);

    // Create / Editor page (via QuickCreateModal -> Advanced 46-item Editor)
    await page.click('[data-testid="sidebar-create-btn"]');
    await page.waitForSelector('[data-testid="quick-create-advanced-link"]', { timeout: 5000 });
    await page.click('[data-testid="quick-create-advanced-link"]');
    await page.waitForSelector('[data-testid="editor-name-input"]', { timeout: 5000 });
    await page.waitForTimeout(250);
    await assertNoOverflow(page, 'create-1440-light');
    await shot('04-create-1440-light.png');

    const navPages = [
      ['projects', '05-projects-1440-light.png'],
      ['proxies', '06-proxies-1440-light.png'],
      ['accounts', '07-accounts-1440-light.png'],
      ['extensions', '08-extensions-1440-light.png'],
      ['kernels', '09-kernels-1440-light.png'],
      ['api', '10-api-mcp-1440-light.png'],
      ['data', '11-data-1440-light.png'],
      ['settings', '12-settings-1440-light.png'],
    ];

    for (const [navKey, file] of navPages) {
      await page.click(`[data-nav="${navKey}"]`);
      await page.waitForTimeout(260);
      const m = await assertNoOverflow(page, `${navKey}-1440-light`);
      report.checks.push({ name: `${navKey}-1440-light`, ok: true, metrics: m });
      await shot(file);
    }

    // Verify Kernels page explicitly states real kernel architecture
    await page.click('[data-nav="kernels"]');
    await page.waitForTimeout(200);
    const kernelText = await page.evaluate(() => document.body.innerText);
    if (!kernelText.includes('Fingerprint-Chromium') || !kernelText.includes('Camoucat')) {
      throw new Error('Kernels page missing Fingerprint-Chromium or Camoucat');
    }

    // Dark theme shots at 1440x900
    await page.click('[data-nav="windows"]');
    await page.waitForTimeout(200);
    await page.keyboard.press('Control+Shift+D');
    await clearHoverAndFocus(page);
    const darkMetrics = await assertNoOverflow(page, 'windows-1440-dark', true);
    if (darkMetrics.theme !== 'dark') throw new Error('Dark theme toggle did not set data-theme=dark');
    await shot('13-windows-1440-dark.png');

    await page.click('[data-testid="sidebar-create-btn"]');
    await page.waitForSelector('[data-testid="quick-create-advanced-link"]', { timeout: 5000 });
    await page.click('[data-testid="quick-create-advanced-link"]');
    await page.waitForTimeout(250);
    await assertNoOverflow(page, 'create-1440-dark');
    await shot('14-create-1440-dark.png');

    await page.click('[data-nav="kernels"]');
    await page.waitForTimeout(250);
    await assertNoOverflow(page, 'kernels-1440-dark');
    await shot('15-kernels-1440-dark.png');

    // Back to Light for 1380x860 (default desktop window), 1280x800, and 960x680
    await page.keyboard.press('Control+Shift+D');
    await page.click('[data-nav="windows"]');
    await clearHoverAndFocus(page);

    await page.setViewportSize({ width: 1380, height: 860 });
    await page.waitForTimeout(260);
    const m1380 = await assertNoOverflow(page, 'windows-1380-light', true);
    report.checks.push({ name: 'windows-1380-light', ok: true, metrics: m1380 });

    await page.setViewportSize({ width: 1280, height: 800 });
    await page.waitForTimeout(260);
    const m1280 = await assertNoOverflow(page, 'windows-1280-light');
    report.checks.push({ name: 'windows-1280-light', ok: true, metrics: m1280 });
    await shot('16-windows-1280-light.png');

    await page.setViewportSize({ width: 960, height: 680 });
    await page.waitForTimeout(300);
    const m960 = await assertNoOverflow(page, 'windows-960-light');
    report.checks.push({ name: 'windows-960-light', ok: true, metrics: m960 });
    await shot('17-windows-960-light.png');

    if (consoleErrors.length > 0 || pageErrors.length > 0) {
      throw new Error(
        `Part A console/page errors: console=${JSON.stringify(consoleErrors)} page=${JSON.stringify(pageErrors)}`
      );
    }
    report.partA = { ok: true, consoleErrors, pageErrors };
  } finally {
    if (browser) await browser.close().catch(() => {});
    previewProc.kill('SIGTERM');
  }
}

function verifyDesignMd() {
  const md = fs.readFileSync(path.join(ROOT, 'DESIGN.md'), 'utf8');
  const css =
    fs.readFileSync(path.join(ROOT, 'src', 'theme', 'tokens-v3.css'), 'utf8') +
    '\n' +
    fs.readFileSync(path.join(ROOT, 'src', 'theme', 'global.css'), 'utf8');
  const paths = [...md.matchAll(/`((?:src\/)[^`]+)`/g)].map((m) => m[1]);
  const vars = [...md.matchAll(/`(--luma-[a-z0-9-]+)`/g)].map((m) => m[1]);
  const missingPaths = paths.filter((p) => !fs.existsSync(path.join(ROOT, p)));
  const missingVars = vars.filter((v) => !css.includes(`${v}:`));
  if (missingPaths.length || missingVars.length) {
    throw new Error(
      `DESIGN.md validation failed: missingPaths=${JSON.stringify(missingPaths)} missingVars=${JSON.stringify(missingVars)}`
    );
  }
  return { checkedPaths: paths.length, checkedVars: vars.length };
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
      const text = chunk.toString('utf8');
      output += text;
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
    async stopAndCount(targetPid) {
      proc.stdin.write('stop\n');
      proc.stdin.end();
      await new Promise((resolve) => proc.once('exit', resolve));
      let activations = 0;
      for (const line of output.split(/\r?\n/)) {
        const parts = line.trim().split(/\s+/);
        if (parts.length >= 2 && (parts[0] === String(targetPid) || parts[1] === String(targetPid))) {
          activations += 1;
        }
      }
      return activations;
    },
  };
}

async function runPartBRealExe(exePath, report) {
  if (!fs.existsSync(exePath)) {
    throw new Error(`Real executable not found: ${exePath}`);
  }
  const cdpPort = await getFreePort();
  const tempDataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-v2-e2e-data-'));

  const watcher = startForegroundWatcher();
  await watcher.ready;

  const child = spawn(exePath, [], {
    cwd: path.dirname(exePath),
    env: {
      ...process.env,
      LUMA_TEST_BACKGROUND: '1',
      LUMA_TEST_CDP_PORT: String(cdpPort),
      LUMA_DATA_DIR: tempDataDir,
    },
    stdio: 'pipe',
    windowsHide: true,
  });

  const consoleErrors = [];
  const pageErrors = [];
  let browser;
  let activations = -1;

  try {
    await waitForHttp(`http://127.0.0.1:${cdpPort}/json/version`, 30000);
    // Wait until WebView2 registers at least one page target in /json/list
    let targets = [];
    for (let i = 0; i < 40; i++) {
      try {
        const listRes = await httpGetText(`http://127.0.0.1:${cdpPort}/json/list`);
        targets = JSON.parse(listRes.body);
        if (Array.isArray(targets) && targets.some((t) => t.type === 'page' && t.url && t.url !== 'about:blank')) {
          break;
        }
      } catch {
        // retry
      }
      await new Promise((r) => setTimeout(r, 250));
    }
    console.log('WebView2 CDP targets:', targets.map((t) => ({ type: t.type, url: t.url, title: t.title })));

    browser = await chromium.connectOverCDP(`http://127.0.0.1:${cdpPort}`);
    let page = null;
    for (let attempt = 0; attempt < 30; attempt++) {
      for (const ctx of browser.contexts()) {
        for (const p of ctx.pages()) {
          const u = p.url();
          if (u && u !== 'about:blank') {
            page = p;
            break;
          }
        }
        if (page) break;
      }
      if (!page && browser.contexts()[0]?.pages()[0]) {
        page = browser.contexts()[0].pages()[0];
      }
      if (page) break;
      await new Promise((r) => setTimeout(r, 250));
    }
    if (!page) {
      throw new Error(
        `Could not attach to LumaBrowse WebView2 main page; targets=${JSON.stringify(targets)}`
      );
    }

    page.on('console', (msg) => {
      if (msg.type() === 'error') consoleErrors.push(msg.text());
    });
    page.on('pageerror', (err) => pageErrors.push(String(err)));

    await page.waitForSelector('.luma-shell', { timeout: 20000 });
    await page.waitForTimeout(450);

    const hasTauri = await page.evaluate(() => '__TAURI_INTERNALS__' in window);
    if (!hasTauri) throw new Error('Attached page is missing __TAURI_INTERNALS__!');

    // 1. Create a real profile via Rust IPC + redb
    await page.click('[data-testid="sidebar-create-btn"]');
    await page.waitForSelector('[data-testid="quick-create-advanced-link"]', { timeout: 6000 });
    await page.click('[data-testid="quick-create-advanced-link"]');
    await page.waitForSelector('[data-testid="editor-name-input"]', { timeout: 10000 });
    await page.fill('[data-testid="editor-name-input"]', 'E2E 东京店铺 01');
    await page.click('[data-testid="editor-save-btn"]');
    await page.waitForSelector('[data-testid="inline-name-btn-1"]', { timeout: 10000 });
    await page.waitForTimeout(300);

    // Check toast position if visible
    const toastTop = await page.evaluate(() => {
      const el = document.querySelector('[role="region"], [data-base-ui-toast]');
      return el ? el.getBoundingClientRect().top : null;
    });
    if (toastTop !== null && toastTop > 160) {
      throw new Error(`Toast rendered too low (${toastTop}px), risking bottom button overlap`);
    }

    // 2. Inline rename profile #1 via Rust IPC
    await page.click('[data-testid="inline-name-btn-1"]');
    await page.waitForSelector('[data-testid="inline-name-input-1"]', { timeout: 5000 });
    await page.fill('[data-testid="inline-name-input-1"]', 'E2E 东京主店');
    await page.press('[data-testid="inline-name-input-1"]', 'Enter');
    await page.waitForFunction(
      () => document.body.innerText.includes('E2E 东京主店'),
      null,
      { timeout: 8000 }
    );

    // 3. Open ProfileDetailDrawer on real exe & verify honest kernel label + aligned LB-001 major version
    const detectedPillText = await page.textContent('[data-testid="topbar-kernel-pill"]');
    const detectedMajorMatch = (detectedPillText || '').match(/\b(1\d{2})\b/);
    await page.click('[data-testid="inspect-profile-btn-1"]');
    await page.waitForSelector('[data-testid="profile-detail-drawer"]', { timeout: 5000 });
    await page.waitForTimeout(350);
    const drawerText = await page.textContent('[data-testid="profile-detail-drawer"]');
    const drawerKernelTitle = await page.textContent('[data-testid="drawer-kernel-title"]');
    if (detectedMajorMatch && !(drawerText || '').includes(`v${detectedMajorMatch[1]}`)) {
      throw new Error(
        `LB-001 browserVersion not aligned with detected real kernel major ${detectedMajorMatch[1]}! Drawer text: ${drawerText}`
      );
    }
    if ((detectedPillText || '').includes('Chrome') && (drawerKernelTitle || '').includes('Fingerprint-Chromium')) {
      throw new Error(
        `ProfileDetailDrawer falsely labeled system Chrome as Fingerprint-Chromium: ${drawerKernelTitle}`
      );
    }
    const shotDrawer = path.join(OUT_DIR, '18-real-exe-drawer-light.png');
    await page.screenshot({ path: shotDrawer });
    report.screenshots.push(shotDrawer);
    await page.click('[data-testid="sheet-close"]');
    await page.waitForSelector('[data-testid="profile-detail-drawer"]', { state: 'hidden', timeout: 5000 });
    await page.waitForTimeout(250);

    // 4. Smart Batch Import Proxies via real Rust DPAPI backend
    await page.click('[data-nav="proxies"]');
    await page.waitForSelector('[data-testid="proxy-batch-import-btn"]', { timeout: 8000 });
    await page.click('[data-testid="proxy-batch-import-btn"]');
    await page.waitForSelector('[data-testid="proxy-batch-textarea"]', { timeout: 5000 });
    await page.fill(
      '[data-testid="proxy-batch-textarea"]',
      'socks5://alice:s3cr3t@127.0.0.1:1080\nhttp://bob:pass99@127.0.0.1:8080'
    );
    await page.waitForTimeout(450);
    await page.locator('[role="dialog"] button', { hasText: '导入有效代理' }).click();
    await page.waitForTimeout(500);

    const proxyDomText = await page.evaluate(() => document.body.innerText);
    if (!proxyDomText.includes('127.0.0.1:1080') || !proxyDomText.includes('127.0.0.1:8080')) {
      throw new Error('Imported proxies not rendered in ProxiesPage');
    }
    if (proxyDomText.includes('s3cr3t') || proxyDomText.includes('pass99')) {
      throw new Error('SECURITY VIOLATION: Plaintext proxy credentials leaked into DOM!');
    }

    // 5. Create DPAPI Account + RFC 6238 TOTP & verify secret hygiene
    await page.click('[data-nav="accounts"]');
    await page.waitForSelector('[data-testid="account-add-btn"]', { timeout: 8000 });
    await page.click('[data-testid="account-add-btn"]');
    await page.waitForSelector('[data-testid="account-platform-input"]', { timeout: 5000 });
    await page.fill('[data-testid="account-platform-input"]', 'Amazon JP');
    await page.fill('[data-testid="account-username-input"]', 'qa-seller@luma.test');
    await page.fill('[data-testid="account-password-input"]', 'UltraSecret123!');
    await page.fill('[data-testid="account-totp-input"]', 'JBSWY3DPEHPK3PXP');
    await page.locator('[role="dialog"] button', { hasText: '安全保存' }).click();
    await page.waitForFunction(
      () => /\d{3}\s\d{3}/.test(document.body.innerText) && document.body.innerText.includes('Amazon JP'),
      null,
      { timeout: 10000 }
    );
    await page.waitForTimeout(300);

    const accDomText = await page.evaluate(() => document.body.innerText);
    if (accDomText.includes('UltraSecret123!') || accDomText.includes('JBSWY3DPEHPK3PXP')) {
      throw new Error('SECURITY VIOLATION: Account password or TOTP secret leaked into DOM!');
    }

    const shotAcc = path.join(OUT_DIR, '19-real-exe-accounts-light.png');
    await page.screenshot({ path: shotAcc });
    report.screenshots.push(shotAcc);

    // 6. Toggle Dark Mode on real exe & capture WindowsPage (with hover cleared + 0 table horizontal overflow!)
    await page.click('[data-nav="windows"]');
    await page.waitForTimeout(250);
    await page.keyboard.press('Control+Shift+D');
    await clearHoverAndFocus(page);
    await assertNoOverflow(page, 'real-exe-windows-dark', true);
    const shotRealDark = path.join(OUT_DIR, '20-real-exe-windows-dark.png');
    await page.screenshot({ path: shotRealDark });
    report.screenshots.push(shotRealDark);

    // 7. Inspect sanitized disk snapshot for zero plaintext leaks
    const snapPath = path.join(tempDataDir, 'public_snapshot.json');
    if (!fs.existsSync(snapPath)) {
      throw new Error(`Expected sanitized snapshot missing at ${snapPath}`);
    }
    const snapRaw = fs.readFileSync(snapPath, 'utf8');
    for (const secret of ['UltraSecret123!', 'JBSWY3DPEHPK3PXP', 's3cr3t', 'pass99']) {
      if (snapRaw.includes(secret)) {
        throw new Error(`SECURITY VIOLATION: Secret "${secret}" leaked in public_snapshot.json!`);
      }
    }

    if (consoleErrors.length > 0 || pageErrors.length > 0) {
      throw new Error(
        `Part B real exe console/page errors: console=${JSON.stringify(consoleErrors)} page=${JSON.stringify(pageErrors)}`
      );
    }

    report.partB = {
      ok: true,
      hasTauri,
      dpapiSnapshotClean: true,
      consoleErrors,
      pageErrors,
    };
  } finally {
    if (browser) await browser.close().catch(() => {});
    child.kill('SIGTERM');
    await new Promise((r) => setTimeout(r, 800));
    activations = await watcher.stopAndCount(child.pid).catch(() => -1);
    console.log(`Observed foreground activations (Part B real exe): ${activations}`);
    try {
      fs.rmSync(tempDataDir, { recursive: true, force: true });
    } catch {
      // ignore locked file cleanup
    }
  }
  if (report.partB) {
    report.partB.foregroundActivations = activations;
  }
  if (activations !== 0) {
    throw new Error(`Foreground activation violation in Part B: ${activations}`);
  }
}

async function main() {
  const { exePath, skipRealExe } = parseArgs();
  const designCheck = verifyDesignMd();
  console.log('DESIGN.md verified:', designCheck);
  const report = {
    startedAt: new Date().toISOString(),
    designCheck,
    screenshots: [],
    checks: [],
    partA: null,
    partB: null,
  };

  console.log('=== E2E Part A: Vite Preview 10-Page Multi-Viewport Dual-Theme Audit ===');
  await runPartAPreview(report);
  console.log('Part A PASSED');

  if (!skipRealExe) {
    console.log(`=== E2E Part B: Real LumaBrowse.exe CDP Silent E2E (${exePath}) ===`);
    await runPartBRealExe(exePath, report);
    console.log('Part B PASSED');
  }

  report.finishedAt = new Date().toISOString();
  const reportPath = path.join(OUT_DIR, 'report.json');
  fs.writeFileSync(reportPath, JSON.stringify(report, null, 2), 'utf8');
  console.log(`ALL_E2E_PASSED screenshots=${report.screenshots.length} report=${reportPath}`);
}

main().catch((err) => {
  console.error('E2E_FAILED:', err);
  process.exit(1);
});
