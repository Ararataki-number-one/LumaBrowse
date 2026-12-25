import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { chromium } from 'playwright';

const ROOT = path.resolve(import.meta.dirname, '..');
const OUT_DIR = path.join(ROOT, 'artifacts', 'v3.0.0-wave1-qa');
fs.mkdirSync(OUT_DIR, { recursive: true });

function parseArgs() {
  const args = process.argv.slice(2);
  let exePath = path.join(os.tmpdir(), 'LumaBrowse-v30-wave1-qa', 'LumaBrowse.exe');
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

async function startFixtureServer() {
  const server = http.createServer((req, res) => {
    const url = req.url || '/';
    let title = 'LumaBrowse v3 Live Workspace';
    if (url.startsWith('/jp')) title = 'Amazon JP 东京旗舰店后台';
    else if (url.startsWith('/us')) title = 'TikTok Ads 美西投放中心';
    res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' });
    res.end(`<!doctype html><html><head><meta charset="utf-8"><title>${title}</title></head><body><h1>${title}</h1><p>${'LumaBrowse v3.0 '.repeat(120)}</p></body></html>`);
  });
  await new Promise((resolve, reject) => {
    server.listen(0, '127.0.0.1', resolve);
    server.once('error', reject);
  });
  return {
    baseUrl: `http://127.0.0.1:${server.address().port}`,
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
    await new Promise((r) => setTimeout(r, 180));
  }
  throw new Error(`Timed out waiting for ${url}`);
}

async function waitForCondition(fn, timeoutMs = 25000, intervalMs = 120, label = 'condition') {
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

async function setAppearance(page, theme, reduceTransparency = false) {
  await page.click('[data-testid="topbar-appearance-btn"]');
  await page.waitForSelector('[data-testid="appearance-popover"]', { timeout: 5000 });
  await page.click(`[data-testid="theme-opt-${theme}"]`);
  await page.waitForTimeout(150);
  const curReduce = await page.evaluate(
    () => document.documentElement.getAttribute('data-reduce-transparency') === 'true'
  );
  if (curReduce !== reduceTransparency) {
    await page.click('[data-testid="toggle-reduce-transparency"]');
    await page.waitForTimeout(150);
  }
  await page.keyboard.press('Escape');
  await page.evaluate(() => {
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
  });
  await page.mouse.move(10, 10);
  await page.waitForTimeout(260);
  const attrs = await page.evaluate(() => ({
    theme: document.documentElement.getAttribute('data-theme'),
    reduce: document.documentElement.getAttribute('data-reduce-transparency'),
  }));
  if (attrs.theme !== theme || attrs.reduce !== String(reduceTransparency)) {
    throw new Error(`Appearance mismatch: want ${theme}/${reduceTransparency}, got ${JSON.stringify(attrs)}`);
  }
}

async function main() {
  const { exePath } = parseArgs();
  if (!fs.existsSync(exePath)) throw new Error(`Executable not found: ${exePath}`);

  const watcher = startForegroundWatcher();
  await watcher.ready;

  const trackedPids = new Set();
  const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-v30-wave1-'));
  const fixture = await startFixtureServer();
  const deadPort = await getFreePort();

  const report = {
    version: '3.0.0-wave1',
    exePath,
    timestamp: new Date().toISOString(),
    checks: {},
    screenshots: [],
    consoleErrors: [],
    pageErrors: [],
    foregroundActivations: 0,
    passed: false,
  };

  let browser = null;
  let child = null;
  let page = null;

  const snap = async (filename) => {
    const out = path.join(OUT_DIR, filename);
    await page.screenshot({ path: out });
    report.screenshots.push(out);
    console.log(`[Screenshot] ${filename}`);
  };

  try {
    const cdpPort = await getFreePort();
    child = spawn(exePath, [], {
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
    browser = await chromium.connectOverCDP(`http://127.0.0.1:${cdpPort}`);
    page = browser.contexts()[0].pages()[0];
    await page.setViewportSize({ width: 1380, height: 860 });

    page.on('console', (msg) => {
      if (msg.type() === 'error') report.consoleErrors.push(msg.text());
    });
    page.on('pageerror', (err) => report.pageErrors.push(String(err)));

    await waitForCondition(
      () =>
        page.evaluate(() =>
          Boolean(
            window.__TAURI_INTERNALS__ &&
              document.querySelector('[data-testid="luma-shell"]') &&
              document.querySelector('tr[data-row-profile-id]')
          )
        ),
      20000,
      120,
      'v3 Wave 1 shell & WindowsPage ready'
    );
    await page.waitForTimeout(450);

    // Verify 0 .ant-* DOM nodes inside WindowsPage & AppShell!
    const antNodesInWave1 = await page.evaluate(() => {
      const shell = document.querySelector('[data-testid="luma-shell"]');
      return shell ? shell.querySelectorAll('[class*="ant-"]').length : -1;
    });
    report.checks.zeroAntDomInWave1 = { antNodesInWave1 };
    if (antNodesInWave1 !== 0) {
      throw new Error(`Found ${antNodesInWave1} legacy .ant-* DOM nodes inside Wave 1 AppShell/WindowsPage!`);
    }

    // Seed realistic flagship workspace data (6 profiles, proxies, tags, color dots, 1 colliding pair)
    const boot0 = await invoke(page, 'get_bootstrap_state');
    const fpWin = await invoke(page, 'generate_fingerprint', {
      os: 'windows',
      current: null,
      scope: 'all',
      alignKernelMajor: '148',
    });
    const fpMac = await invoke(page, 'generate_fingerprint', {
      os: 'macos',
      current: null,
      scope: 'all',
      alignKernelMajor: '148',
    });

    const routeJp = await invoke(page, 'save_route', {
      input: {
        name: '东京住宅静态 01',
        address: 'socks5://jpuser:JpSecret!30@10.40.1.11:1080',
        group: '日本住宅',
        note: '独享静态',
      },
    });
    const routeErr = await invoke(page, 'save_route', {
      input: {
        name: '欧洲待检线路',
        address: `http://127.0.0.1:${deadPort}`,
        group: '欧洲池',
        note: '',
      },
    });
    await invoke(page, 'probe_proxies', { routeIds: [routeErr.id] });

    const p1Base = boot0.profiles.find((p) => p.id === 1).config;
    await invoke(page, 'save_profile', {
      id: 1,
      count: 1,
      config: {
        ...p1Base,
        name: '日本旗舰主店 · 01',
        group: '跨境主力',
        tags: ['Amazon', 'VIP'],
        note: '主力收款号\n每日 09:00 核对库存与广告花费',
        proxy: '',
        home: `${fixture.baseUrl}/jp`,
        pages: [],
      },
    });
    await invoke(page, 'inline_update_profile', { payload: { id: 1, favorite: true, color: 1 } });

    const [p2Id] = await invoke(page, 'save_profile', {
      id: 0,
      count: 1,
      config: {
        ...boot0.prefs.quick,
        name: '美西投放主力 · 02',
        group: '广告投放',
        tags: ['TikTok', 'US'],
        note: '美西 Q4 放量素材投放',
        proxy: '',
        home: `${fixture.baseUrl}/us`,
        pages: [],
        fingerprint: fpMac,
      },
    });
    await invoke(page, 'inline_update_profile', { payload: { id: p2Id, favorite: true, color: 2 } });

    // Colliding pair (#3 and #4) for Screenshot 09 FingerprintCompareModal
    const sharedFp = {
      ...fpWin,
      seed: 88776655,
      macAddress: 'AA:BB:CC:30:00:01',
      deviceName: 'DESKTOP-V3AUDIT',
    };
    const [p3Id] = await invoke(page, 'save_profile', {
      id: 0,
      count: 1,
      config: {
        ...boot0.prefs.quick,
        name: '核查撞库窗 A · 03',
        group: '风控核查',
        tags: ['JP', 'Audit'],
        note: '待差异化对照窗口',
        proxy: 'socks5://jpuser:JpSecret!30@10.40.1.11:1080',
        fingerprint: sharedFp,
      },
    });
    const [p4Id] = await invoke(page, 'save_profile', {
      id: 0,
      count: 1,
      config: {
        ...boot0.prefs.quick,
        name: '核查撞库窗 B · 04',
        group: '风控核查',
        tags: ['JP', 'Audit'],
        note: '复用母版待重新随机化',
        proxy: 'socks5://jpuser:JpSecret!30@10.40.1.11:1080',
        fingerprint: sharedFp,
      },
    });
    const [p5Id] = await invoke(page, 'save_profile', {
      id: 0,
      count: 1,
      config: {
        ...boot0.prefs.quick,
        name: '欧洲节点排查 · 05',
        group: '欧洲池',
        tags: ['EU'],
        note: '代理超时排查',
        proxy: `http://127.0.0.1:${deadPort}`,
        fingerprint: fpWin,
      },
    });
    await invoke(page, 'inline_update_profile', { payload: { id: p3Id, color: 3 } });
    await invoke(page, 'inline_update_profile', { payload: { id: p4Id, color: 4 } });
    await invoke(page, 'inline_update_profile', { payload: { id: p5Id, color: 5 } });

    // Launch real Fingerprint-Chromium 148 on Profile #1 and #2!
    await invoke(page, 'open_profile', { id: 1 });
    await invoke(page, 'open_profile', { id: p2Id });
    const runningReady = await waitForCondition(
      async () => {
        const b = await invoke(page, 'get_bootstrap_state');
        const r1 = b.running.find((r) => r.profileId === 1);
        const r2 = b.running.find((r) => r.profileId === p2Id);
        if (r1?.cdpPort && r1?.launchMs > 0 && r2?.cdpPort && r2?.launchMs > 0) return { r1, r2 };
        return null;
      },
      25000,
      200,
      '2 real Chromium instances ready'
    );
    trackedPids.add(runningReady.r1.pid);
    trackedPids.add(runningReady.r2.pid);

    await waitForCondition(
      () => page.locator('[data-testid="live-traffic-1"]').isVisible(),
      10000,
      150,
      'live-traffic-1 visible'
    );
    // Dismiss initial probe progress pill from seeding so 01-05 show clean resting workspace
    const initialPillHide = page.locator('[data-testid="batch-pill-hide-btn"]');
    if (await initialPillHide.isVisible().catch(() => false)) {
      await initialPillHide.click();
    }
    await page.waitForTimeout(450);

    // 01. Pure Light (Mica Alt translucent)
    await setAppearance(page, 'light', false);
    await snap('01-windows-light.png');

    // 02. Obsidian Dark (Mica Alt translucent)
    await setAppearance(page, 'dark', false);
    await snap('02-windows-dark.png');

    // 03. Warm Sand + Cold-Color Leak Audit (UI chrome/surfaces, excluding BrandLogo/OS SVG icons)
    await setAppearance(page, 'warm', false);
    const warmAudit = await page.evaluate(() => {
      const checkBg = (sel) => {
        const el = document.querySelector(sel);
        return el ? window.getComputedStyle(el).backgroundColor : '';
      };
      const shellBg = checkBg('[data-testid="luma-shell"]');
      const mainBg = checkBg('main');
      const headerBg = checkBg('[data-testid="windows-table"] thead');
      const coldLeakNodes = [];
      for (const el of document.querySelectorAll('header, aside, main, table, th, td, button, span')) {
        if (el.closest('svg')) continue;
        const st = window.getComputedStyle(el);
        for (const val of [st.backgroundColor, st.color, st.borderColor]) {
          if (/rgb\(\s*22,\s*132,\s*255|rgb\(\s*245,\s*249,\s*255|rgb\(\s*238,\s*245,\s*255/.test(val)) {
            coldLeakNodes.push({ tag: el.tagName, val });
          }
        }
      }
      return { shellBg, mainBg, headerBg, coldLeakCount: coldLeakNodes.length };
    });
    report.checks.warmSandAudit = warmAudit;
    if (warmAudit.coldLeakCount !== 0) {
      throw new Error(`Warm Sand cold-blue leak detected: ${JSON.stringify(warmAudit)}`);
    }
    await snap('03-windows-warm.png');

    // 04. Reduce Transparency Solid Surface (Light)
    await setAppearance(page, 'light', true);
    const persistedReduce = await invoke(page, 'get_prefs');
    if (!persistedReduce.reduceTransparency) {
      throw new Error('reduceTransparency did not persist to Rust Preferences!');
    }
    await snap('04-windows-solid-light.png');

    // 05. Reduce Transparency Solid Surface (Obsidian Dark)
    await setAppearance(page, 'dark', true);
    await snap('05-windows-solid-dark.png');

    // Restore standard translucent Light for Drawer
    await setAppearance(page, 'light', false);

    // 06. ProfileDetailDrawer Base UI Sheet (Light)
    await page.click('[data-testid="inspect-profile-btn-1"]');
    await page.waitForSelector('[data-testid="drawer-launch-ms"]', { timeout: 6000 });
    await page.waitForTimeout(260);
    await snap('06-drawer-detail-light.png');

    // 07. ProfileDetailDrawer Base UI Sheet (Warm Sand)
    await page.keyboard.press('Escape');
    await page.waitForTimeout(220);
    await setAppearance(page, 'warm', false);
    await page.click('[data-testid="inspect-profile-btn-1"]');
    await page.waitForSelector('[data-testid="drawer-launch-ms"]', { timeout: 6000 });
    await page.waitForTimeout(260);
    await snap('07-drawer-detail-warm.png');
    await page.keyboard.press('Escape');
    await page.waitForTimeout(220);

    // 08. Raycast CommandPalette (Obsidian Dark) with Live Cross-Window Tabs
    await setAppearance(page, 'dark', false);
    await page.click('[data-testid="topbar-cmd-k"]');
    await page.waitForSelector('[data-testid="cmd-live-tabs-header"]', { timeout: 6000 });
    await waitForCondition(
      () => page.evaluate(() => document.querySelectorAll('[data-testid^="cmd-live-tab-"]').length >= 2),
      8000,
      150,
      'Ctrl+K live tabs loaded'
    );
    await page.waitForTimeout(260);
    await snap('08-cmd-k-raycast-dark.png');
    await page.keyboard.press('Escape');
    await page.waitForTimeout(200);

    // 09. FingerprintCompareModal (Warm Sand) showing Collisions
    await setAppearance(page, 'warm', false);
    await page.click(`[data-testid="row-checkbox-${p3Id}"]`);
    await page.click(`[data-testid="row-checkbox-${p4Id}"]`);
    await page.waitForSelector('[data-testid="bulk-compare-fp-btn"]', { timeout: 5000 });
    await page.click('[data-testid="bulk-compare-fp-btn"]');
    await page.waitForSelector('[data-testid="fp-compare-modal"]', { timeout: 6000 });
    await page.waitForTimeout(260);
    await snap('09-fp-compare-modal-warm.png');
    await page.keyboard.press('Escape');
    await page.waitForTimeout(200);

    // 10. Floating Dock Bulk Bar + Dynamically Lifted BatchProgressPill (Light, Zero Overlap!)
    await setAppearance(page, 'light', false);
    await page.waitForSelector('[data-testid="bulk-action-bar"]', { timeout: 5000 });
    await invoke(page, 'probe_proxies', { routeIds: [routeErr.id] });
    await page.waitForSelector('[data-testid="batch-progress-pill"]', { timeout: 8000 });
    await page.hover('[data-testid="batch-progress-pill"]');
    await page.waitForTimeout(240);
    const clearance = await page.evaluate(() => {
      const pill = document.querySelector('[data-testid="batch-progress-pill"]');
      const bulk = document.querySelector('[data-testid="bulk-action-bar"]');
      const pr = pill?.getBoundingClientRect();
      const br = bulk?.getBoundingClientRect();
      return {
        lifted: pill?.getAttribute('data-batch-lifted'),
        gapPx: pr && br ? Math.round(br.top - pr.bottom) : -999,
        noOverlap: Boolean(pr && br && pr.bottom <= br.top),
      };
    });
    report.checks.floatingDockPillClearance = clearance;
    await snap('10-floating-dock-pill-light.png');
    if (!clearance.noOverlap || clearance.lifted !== '1') {
      throw new Error(`Floating Dock / BatchProgressPill overlap: ${JSON.stringify(clearance)}`);
    }
    await page.locator('[data-testid="bulk-action-bar"] button', { hasText: '取消' }).click();
    const pillHide2 = page.locator('[data-testid="batch-pill-hide-btn"]');
    if (await pillHide2.isVisible().catch(() => false)) {
      await pillHide2.click();
    }
    await page.waitForTimeout(200);

    // Close running browsers before 1,000-row virtual scroll test
    await invoke(page, 'close_all_profiles');
    await page.waitForTimeout(400);

    // 11. 1,000-Profile Virtual Scroll (Obsidian Dark) — 2 batches (max 500 per save_profile call)
    await invoke(page, 'save_profile', {
      id: 0,
      count: 500,
      config: {
        ...boot0.prefs.quick,
        name: '千窗旗舰隔离环境 A',
        group: '千窗压测',
        tags: ['Scale', 'v3'],
        note: 'v3 Base UI 虚拟滚动验证',
        proxy: '',
        fingerprint: fpWin,
      },
    });
    await invoke(page, 'save_profile', {
      id: 0,
      count: 495,
      config: {
        ...boot0.prefs.quick,
        name: '千窗旗舰隔离环境 B',
        group: '千窗压测',
        tags: ['Scale', 'v3'],
        note: 'v3 Base UI 虚拟滚动验证',
        proxy: '',
        fingerprint: fpWin,
      },
    });
    await waitForCondition(
      () => page.evaluate(() => (document.querySelector('[data-testid="tab-all"]')?.textContent || '').includes('1000')),
      12000,
      120,
      '1000 profiles synced'
    );
    await setAppearance(page, 'dark', false);
    await page.click('[data-testid="virtual-scroll-toggle"]');
    await page.waitForSelector('[data-testid="virtual-table-body"]', { timeout: 6000 });
    await page.mouse.move(10, 10);
    await page.waitForTimeout(260);

    const vscrollMetrics = await page.evaluate(() => ({
      total: Number(document.querySelector('[data-testid="virtual-table-body"]')?.getAttribute('data-virtual-total') || 0),
      mountedRows: document.querySelectorAll('.luma-vtable-row').length,
    }));
    report.checks.scale1000Virtual = vscrollMetrics;
    if (vscrollMetrics.total !== 1000 || vscrollMetrics.mountedRows > 25) {
      throw new Error(`1000-row virtual table check failed: ${JSON.stringify(vscrollMetrics)}`);
    }
    await snap('11-scale1000-vscroll-dark.png');

    // Switch back to paginated mode & Light for 860x620 compact viewport check
    await page.click('[data-testid="virtual-scroll-toggle"]');
    await page.waitForSelector('[data-testid="windows-table"]', { timeout: 6000 });
    await setAppearance(page, 'light', false);

    // 12. Compact 860x620 Viewport Zero Horizontal Overflow Check (Light)
    await page.setViewportSize({ width: 860, height: 620 });
    await page.waitForTimeout(320);
    const compactCheck = await page.evaluate(() => ({
      innerWidth: window.innerWidth,
      innerHeight: window.innerHeight,
      docOverflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
      bodyOverflow: document.body.scrollWidth - document.body.clientWidth,
    }));
    report.checks.compact860x620 = compactCheck;
    await snap('12-compact-860x620-light.png');
    if (compactCheck.docOverflow > 1 || compactCheck.bodyOverflow > 1) {
      throw new Error(`860x620 page-level horizontal overflow detected: ${JSON.stringify(compactCheck)}`);
    }

    if (report.consoleErrors.length > 0 || report.pageErrors.length > 0) {
      throw new Error(
        `Runtime errors: console=${JSON.stringify(report.consoleErrors)} page=${JSON.stringify(report.pageErrors)}`
      );
    }
    report.passed = true;
  } finally {
    if (page) {
      try {
        await invoke(page, 'close_all_profiles');
      } catch {
        // ignore
      }
    }
    if (browser) await browser.close().catch(() => {});
    if (child && !child.killed) {
      child.kill('SIGTERM');
      await new Promise((r) => setTimeout(r, 700));
    }
    await fixture.close().catch(() => {});
    const fg = await watcher.stopAndCount(trackedPids);
    report.foregroundActivations = fg.count;
    report.foregroundMatches = fg.matches;
    fs.writeFileSync(path.join(OUT_DIR, 'report.json'), JSON.stringify(report, null, 2));
    try {
      fs.rmSync(dataDir, { recursive: true, force: true });
    } catch {
      // ignore
    }
  }

  console.log(`Observed foreground activations: ${report.foregroundActivations}`);
  if (report.foregroundActivations !== 0) {
    throw new Error(`Foreground focus theft detected! count=${report.foregroundActivations}`);
  }
  if (!report.passed) {
    throw new Error('v3.0.0 Wave 1 UI E2E failed');
  }
  console.log('ALL 12 v3.0.0 WAVE 1 SCREENSHOTS & QA ASSERTIONS PASSED (0 errors, 0 foreground activations)!');
}

main().catch((err) => {
  console.error('FAIL:', err);
  process.exit(1);
});
