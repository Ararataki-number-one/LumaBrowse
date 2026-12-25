import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { chromium } from 'playwright';

const ROOT = path.resolve(import.meta.dirname, '..');
const OUT_DIR = path.join(ROOT, 'artifacts', 'v3.0.0-wave2-qa');
fs.mkdirSync(OUT_DIR, { recursive: true });

function parseArgs() {
  const args = process.argv.slice(2);
  let exePath = path.join(os.tmpdir(), 'LumaBrowse-v30-wave2-qa', 'LumaBrowse.exe');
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
    let title = 'LumaBrowse v3 Wave 2 Workspace';
    if (url.startsWith('/jp')) title = 'Amazon JP 东京旗舰店后台';
    else if (url.startsWith('/us')) title = 'TikTok Ads 美西投放中心';
    res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' });
    res.end(
      `<!doctype html><html><head><meta charset="utf-8"><title>${title}</title></head><body><h1>${title}</h1><p>${'LumaBrowse v3.0 Wave 2 '.repeat(80)}</p></body></html>`
    );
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
  await page.waitForTimeout(180);
  await page.evaluate(() => {
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
  });
  await page.waitForTimeout(140);
  await page.evaluate(() => {
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
  });
  await page.mouse.move(10, 10);
  await page.waitForTimeout(160);
  const attrs = await page.evaluate(() => ({
    theme: document.documentElement.getAttribute('data-theme'),
    reduce: document.documentElement.getAttribute('data-reduce-transparency'),
  }));
  if (attrs.theme !== theme || attrs.reduce !== String(reduceTransparency)) {
    throw new Error(
      `Appearance mismatch: want ${theme}/${reduceTransparency}, got ${JSON.stringify(attrs)}`
    );
  }
}

async function assertZeroAntNodes(page, routeLabel, report) {
  const antCount = await page.evaluate(
    () => document.querySelectorAll('[class*="ant-"]').length
  );
  report.checks.zeroAntByPage[routeLabel] = antCount;
  if (antCount !== 0) {
    throw new Error(`Found ${antCount} legacy .ant-* DOM nodes on page "${routeLabel}"!`);
  }
}

async function navTo(page, navKey) {
  const btn = page.locator(`[data-nav="${navKey}"]`);
  if (!(await btn.isVisible().catch(() => false))) {
    const sysToggle = page.locator('[data-testid="sidebar-sys-toggle"]');
    if (await sysToggle.isVisible().catch(() => false)) {
      await sysToggle.click();
      await page.waitForTimeout(150);
    }
  }
  await btn.click();
  await page.mouse.move(10, 10);
  await page.waitForTimeout(340);
}

async function main() {
  const { exePath } = parseArgs();
  if (!fs.existsSync(exePath)) throw new Error(`Executable not found: ${exePath}`);

  const watcher = startForegroundWatcher();
  await watcher.ready;

  const trackedPids = new Set();
  const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-v30-wave2-'));
  const fixture = await startFixtureServer();
  const deadPort = await getFreePort();

  const report = {
    version: '3.0.0-wave2',
    exePath,
    timestamp: new Date().toISOString(),
    checks: {
      zeroAntByPage: {},
    },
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
    await page.setViewportSize({ width: 1440, height: 900 });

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
      'v3 Wave 2 shell & WindowsPage ready'
    );
    await page.waitForTimeout(450);

    // Seed rich realistic flagship workspace data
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

    await invoke(page, 'save_project', { name: '跨境主力' });
    await invoke(page, 'save_project', { name: '广告投放' });
    await invoke(page, 'save_project', { name: '风控核查' });
    await invoke(page, 'save_project', { name: '欧洲池' });

    const routeJp = await invoke(page, 'save_route', {
      input: {
        name: '东京住宅静态 01',
        address: 'socks5://jpuser:JpSecret!30@10.40.1.11:1080',
        group: '日本住宅',
        note: '独享静态',
      },
    });
    const routeUs = await invoke(page, 'save_route', {
      input: {
        name: '美西洛杉矶静态 02',
        address: 'http://ususer:UsSecret!30@10.40.2.22:8080',
        group: '北美住宅',
        note: '低延迟广告线',
      },
    });
    const routeErr = await invoke(page, 'save_route', {
      input: {
        name: '伦敦节点（异常待检）',
        address: `http://127.0.0.1:${deadPort}`,
        group: '欧洲池',
        note: '探活失败样例',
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

    const sharedFp = {
      ...fpWin,
      timezone: 'Asia/Tokyo',
      timezoneMode: 'custom',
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
        fingerprint: { ...fpWin, timezone: 'Europe/London' },
      },
    });
    await invoke(page, 'inline_update_profile', { payload: { id: p3Id, color: 3 } });
    await invoke(page, 'inline_update_profile', { payload: { id: p4Id, color: 4 } });
    await invoke(page, 'inline_update_profile', { payload: { id: p5Id, color: 5 } });

    // Seed platform accounts with RFC 6238 TOTP (bound to Profile #1 & #2)
    await invoke(page, 'save_account', {
      input: {
        profileId: 1,
        platform: 'Amazon JP Seller',
        url: 'https://sellercentral.amazon.co.jp/',
        username: 'jp-flagship@lumashop.example',
        password: 'ShopSecret#2026!',
        totpSecret: 'JBSWY3DPEHPK3PXP',
        note: '主力日本店铺 2FA',
      },
    });
    await invoke(page, 'save_account', {
      input: {
        profileId: p2Id,
        platform: 'TikTok Ads Manager',
        url: 'https://ads.tiktok.com/',
        username: 'us-media@lumashop.example',
        password: 'AdsSecret#2026!',
        totpSecret: 'GEZDGNBVGY3TQOJQ',
        note: '美区主投账户',
      },
    });

    // Launch real Chromium on Profile #1 and #2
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

    const initialPillHide = page.locator('[data-testid="batch-pill-hide-btn"]');
    if (await initialPillHide.isVisible().catch(() => false)) {
      await initialPillHide.click();
    }
    await page.waitForTimeout(420);

    // Check P0-1 & P1-2: Full window names visible, red "异常" badge on p5, "1 页" pill on p1, 0 duplicate theme buttons
    const windowsDomChecks = await page.evaluate(
      ({ p5 }) => {
        const errBadge = document.querySelector(`[data-testid="proxy-err-badge-${p5}"]`);
        const p5PlusBtn = document.querySelector(`[data-testid="quick-proxy-btn-${p5}"]`);
        const p5Td = p5PlusBtn?.closest('td');
        const plusNotClipped =
          p5PlusBtn && p5Td
            ? p5PlusBtn.getBoundingClientRect().right <= p5Td.getBoundingClientRect().right + 1
            : false;
        const livePagePill = document.querySelector('[data-testid="live-tabs-badge-1"]');
        const legacyMoonBtn = document.querySelector('[data-testid="topbar-theme-toggle"]');
        const p1Name = Array.from(document.querySelectorAll('tr[data-row-profile-id="1"] span'))
          .find((el) => (el.textContent || '').includes('日本旗舰主店'));
        const nameNotTruncated = p1Name ? p1Name.scrollWidth <= p1Name.clientWidth + 2 : false;
        return {
          hasErrBadge: Boolean(errBadge && (errBadge.textContent || '').includes('异常')),
          plusNotClipped,
          livePageText: livePagePill?.textContent?.trim() || '',
          legacyMoonRemoved: legacyMoonBtn === null,
          nameNotTruncated,
        };
      },
      { p5: p5Id }
    );
    report.checks.windowsPolish = windowsDomChecks;
    if (
      !windowsDomChecks.hasErrBadge ||
      !windowsDomChecks.plusNotClipped ||
      !windowsDomChecks.livePageText.includes('页') ||
      !windowsDomChecks.legacyMoonRemoved ||
      !windowsDomChecks.nameNotTruncated
    ) {
      throw new Error(`Windows polish assertions failed: ${JSON.stringify(windowsDomChecks)}`);
    }

    await assertZeroAntNodes(page, 'windows', report);

    // 01. Windows Pure Light
    await setAppearance(page, 'light', false);
    await snap('01-windows-light.png');

    // 02. Windows Obsidian Dark
    await setAppearance(page, 'dark', false);
    await snap('02-windows-dark.png');

    // 03. Windows Warm Sand + zero cold-blue leak audit
    await setAppearance(page, 'warm', false);
    const warmAudit = await page.evaluate(() => {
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
      return { coldLeakCount: coldLeakNodes.length };
    });
    report.checks.warmSandAudit = warmAudit;
    if (warmAudit.coldLeakCount !== 0) {
      throw new Error(`Warm Sand cold leak detected: ${JSON.stringify(warmAudit)}`);
    }
    await snap('03-windows-warm.png');

    // 04. Compact Mode + Pin Running (Light)
    await setAppearance(page, 'light', false);
    await page.click('[data-testid="table-view-mode-toggle"]');
    await page.click('[data-testid="pin-running-toggle"]');
    await page.mouse.move(10, 10);
    await page.waitForTimeout(260);
    const compactPinState = await page.evaluate(() => ({
      viewMode: localStorage.getItem('luma_windows_view_mode_v1'),
      pinRunning: localStorage.getItem('luma_windows_pin_running_v1'),
      firstRowId: Number(
        document.querySelector('tr[data-row-profile-id]')?.getAttribute('data-row-profile-id') || 0
      ),
    }));
    report.checks.compactAndPinRunning = compactPinState;
    if (compactPinState.viewMode !== 'compact' || compactPinState.pinRunning !== '1') {
      throw new Error(`Compact/PinRunning persistence failed: ${JSON.stringify(compactPinState)}`);
    }
    await snap('04-windows-compact-mode.png');
    // Restore detailed mode
    await page.click('[data-testid="table-view-mode-toggle"]');
    await page.click('[data-testid="pin-running-toggle"]');
    await page.waitForTimeout(180);

    // 05. QuickCreateModal (Light) — test 3-second modal + actual creation!
    await page.click('[data-testid="sidebar-create-btn"]');
    await page.waitForSelector('[data-testid="quick-create-modal"]', { timeout: 5000 });
    await page.fill('[data-testid="quick-create-name-input"]', '日本新品测品 · 06');
    await page.click('[data-testid="quick-preset-tiktok"]');
    await page.waitForTimeout(220);
    await snap('05-quick-create-modal-light.png');
    await page.click('[data-testid="quick-create-only-btn"]');
    await page.waitForSelector('[data-testid="quick-create-modal"]', {
      state: 'hidden',
      timeout: 6000,
    });
    await waitForCondition(
      () => page.evaluate(() => document.body.textContent.includes('日本新品测品 · 06')),
      8000,
      120,
      'QuickCreate created profile'
    );
    report.checks.quickCreateModal = { created: true };

    // 06b & 06. ProfileDetailDrawer docked strictly below 44px titlebar:
    //   06b = Fingerprint & Kernel tab (verifies zero mid-word UA clipping)
    //   06  = Accounts & Cookie tab (prominent 2FA Account Card)
    await setAppearance(page, 'warm', false);
    // Let creation toast finish clearing before taking clean drawer screenshot
    await page.waitForTimeout(2400);
    await page.click('[data-testid="inspect-profile-btn-1"]');
    await page.waitForSelector('[data-testid="profile-detail-drawer"]', { timeout: 6000 });
    const drawerGeometry = await page.evaluate(() => {
      const el = document.querySelector('[data-testid="profile-detail-drawer"]');
      const rect = el ? el.getBoundingClientRect() : null;
      return {
        top: rect ? Math.round(rect.top) : -1,
        height: rect ? Math.round(rect.height) : -1,
        dockedBelowTitlebar: Boolean(rect && rect.top >= 43.5),
      };
    });
    report.checks.sheetDockedBelowTitlebar = drawerGeometry;
    if (!drawerGeometry.dockedBelowTitlebar) {
      throw new Error(`Sheet overlapped 44px titlebar: ${JSON.stringify(drawerGeometry)}`);
    }
    await page.mouse.move(10, 10);
    await page.waitForTimeout(220);
    await snap('06b-drawer-fingerprint-warm.png');

    // Switch to "账号与 Cookie" tab to inspect prominent 2FA card!
    await page.locator('[data-testid="profile-detail-drawer"] button', { hasText: '账号与 Cookie' }).click();
    await waitForCondition(
      () =>
        page.evaluate(() => {
          const el = document.querySelector('[data-testid^="drawer-totp-code-"]');
          return Boolean(el && /\d{3}\s\d{3}/.test(el.textContent || ''));
        }),
      8000,
      150,
      'Drawer 2FA TOTP 6-digit code visible'
    );
    await page.mouse.move(10, 10);
    await page.waitForTimeout(260);
    await snap('06-drawer-detail-2fa-warm.png');
    await page.keyboard.press('Escape');
    await page.waitForTimeout(220);

    // 07. CommandPalette (Obsidian Dark): zero blue input outline + section group headers + live cross-window tabs
    await setAppearance(page, 'dark', false);
    await page.click('[data-testid="topbar-cmd-k"]');
    await page.waitForSelector('[data-testid="cmd-live-tabs-header"]', { timeout: 6000 });
    await waitForCondition(
      () =>
        page.evaluate(() => document.querySelectorAll('[data-testid^="cmd-live-tab-"]').length >= 2),
      8000,
      150,
      'Cmd+K live tabs loaded'
    );
    await page.waitForTimeout(240);
    const cmdKChecks = await page.evaluate(() => {
      const input = document.querySelector('[data-testid="cmd-palette-input"]');
      const st = input ? window.getComputedStyle(input) : null;
      const groupHeaders = document.querySelectorAll('[data-testid^="cmd-group-"]').length;
      return {
        outlineStyle: st?.outlineStyle || '',
        outlineWidth: st?.outlineWidth || '',
        boxShadow: st?.boxShadow || '',
        groupHeaders,
      };
    });
    report.checks.commandPalette = cmdKChecks;
    if (cmdKChecks.outlineStyle !== 'none' || cmdKChecks.groupHeaders < 2) {
      throw new Error(`Cmd+K polish check failed: ${JSON.stringify(cmdKChecks)}`);
    }
    await snap('07-cmd-k-dark.png');
    await page.keyboard.press('Escape');
    await page.waitForTimeout(200);

    // 08. FingerprintCompareModal (Warm Sand) + Floating Dock Auto-Hidden behind Dialog!
    await setAppearance(page, 'warm', false);
    await page.click(`[data-testid="row-checkbox-${p3Id}"]`);
    await page.click(`[data-testid="row-checkbox-${p4Id}"]`);
    await page.waitForSelector('[data-testid="bulk-compare-fp-btn"]', { timeout: 5000 });
    await page.click('[data-testid="bulk-compare-fp-btn"]');
    await page.waitForSelector('[data-testid="fp-compare-modal"]', { timeout: 6000 });
    await page.waitForTimeout(260);
    const compareAutoHide = await page.evaluate(() => ({
      bulkDockVisible: document.querySelector('[data-testid="bulk-action-bar"]') !== null,
      titleText:
        document.querySelector('[data-testid="fp-compare-modal"]')?.textContent?.slice(0, 120) || '',
    }));
    report.checks.compareModalDockAutoHide = compareAutoHide;
    if (compareAutoHide.bulkDockVisible) {
      throw new Error('Floating Dock bulk-action-bar stayed visible behind FingerprintCompareModal!');
    }
    await snap('08-fp-compare-warm.png');
    await page.keyboard.press('Escape');
    await page.waitForTimeout(200);
    // Clear selection
    await page.locator('[data-testid="bulk-action-bar"] button', { hasText: '取消' }).click();
    await page.waitForTimeout(180);

    // 09. ProjectsPage (Light) — verify error-proxy badge!
    await setAppearance(page, 'light', false);
    await navTo(page, 'projects');
    await assertZeroAntNodes(page, 'projects', report);
    const projErrCheck = await page.evaluate(() => ({
      totalErr: document.querySelector('[data-testid="projects-total-proxy-err"]')?.textContent?.trim(),
      euErrBadge: document
        .querySelector('[data-testid="project-proxy-err-badge-欧洲池"]')
        ?.textContent?.trim(),
    }));
    report.checks.projectsProxyErrorAlert = projErrCheck;
    if (!projErrCheck.euErrBadge || !projErrCheck.euErrBadge.includes('代理异常')) {
      throw new Error(`ProjectsPage error-proxy alert badge missing: ${JSON.stringify(projErrCheck)}`);
    }
    await snap('09-projects-light.png');

    // 10. ProxiesPage (Light)
    await navTo(page, 'proxies');
    await page.waitForSelector('[data-testid="proxies-table"]', { timeout: 5000 });
    await assertZeroAntNodes(page, 'proxies', report);
    await snap('10-proxies-light.png');

    // 11. AccountsPage (Obsidian Dark) — verify 6-digit TOTP codes
    await setAppearance(page, 'dark', false);
    await navTo(page, 'accounts');
    await page.waitForSelector('[data-testid="accounts-table"]', { timeout: 5000 });
    await waitForCondition(
      () =>
        page.evaluate(() => {
          const codes = Array.from(document.querySelectorAll('[data-testid^="totp-code-"]'));
          return codes.length >= 2 && codes.every((c) => /\d{3}\s\d{3}/.test(c.textContent || ''));
        }),
      8000,
      150,
      'AccountsPage live TOTP codes'
    );
    await assertZeroAntNodes(page, 'accounts', report);
    await snap('11-accounts-dark.png');

    // 12. ExtensionsPage (Light)
    await setAppearance(page, 'light', false);
    await navTo(page, 'extensions');
    await assertZeroAntNodes(page, 'extensions', report);
    await snap('12-extensions-light.png');

    // 13. KernelsPage (Obsidian Dark) — wait for catalog cards to render instead of skeleton
    await setAppearance(page, 'dark', false);
    await navTo(page, 'kernels');
    await page.waitForSelector('[data-testid="kernel-health-panel"]', { timeout: 5000 });
    await page.waitForSelector('[data-testid^="install-catalog-btn-"]', { timeout: 10000 }).catch(() => {});
    await page.waitForTimeout(220);
    await assertZeroAntNodes(page, 'kernels', report);
    await snap('13-kernels-dark.png');

    // 14. DataPage Edge 3-Tab (Light) — verify default Tab 1 + switching Tabs 2 & 3!
    await setAppearance(page, 'light', false);
    await navTo(page, 'data');
    await page.waitForSelector('[data-testid="integrity-health-card"]', { timeout: 8000 });
    await waitForCondition(
      () => page.locator('[data-testid="integrity-healthy-banner"]').isVisible(),
      8000,
      150,
      'DataPage integrity healthy banner'
    );
    await assertZeroAntNodes(page, 'data', report);
    await snap('14-data-health-tab-light.png');
    await page.click('[data-testid="data-tab-backup"]');
    await page.waitForSelector('[data-testid="backup-path-popover-btn"]', { timeout: 4000 });
    await page.click('[data-testid="data-tab-migrate"]');
    await page.waitForSelector('[data-testid="v12-path-popover-btn"]', { timeout: 4000 });
    await page.click('[data-testid="data-tab-health"]');
    report.checks.dataPageThreeTabs = { switchedAllThree: true };

    // 15. ApiMcpPage (Light)
    await navTo(page, 'api');
    await page.waitForSelector('[data-testid="control-api-switch"]', { timeout: 5000 });
    await assertZeroAntNodes(page, 'api', report);
    await snap('15-api-mcp-light.png');

    // 16. SettingsPage Edge Grouped Cards (Warm Sand) + Startup Default Page persistence!
    await setAppearance(page, 'warm', false);
    await navTo(page, 'settings');
    await page.waitForSelector('[data-testid="settings-appearance-card"]', { timeout: 5000 });
    await assertZeroAntNodes(page, 'settings', report);
    await snap('16-settings-edge-warm.png');

    // Test custom startup default page persistence across real page reload!
    await page.click('[data-testid="default-start-page-select"]');
    await page.locator('[role="option"]', { hasText: '代理 IP' }).click();
    await page.waitForTimeout(200);
    const savedStartPage = await page.evaluate(() =>
      localStorage.getItem('luma_default_start_page_v1')
    );
    await page.reload();
    await waitForCondition(
      () => page.locator('[data-testid="proxies-table"]').isVisible(),
      12000,
      150,
      'Reload landed on custom startup default page (proxies)'
    );
    report.checks.customStartupDefaultPage = { savedStartPage, landedOnProxies: true };
    // Restore default startup page to windows
    await page.evaluate(() => localStorage.setItem('luma_default_start_page_v1', 'windows'));

    // 17. ProfileEditorPage (Light) reached via QuickCreateModal's advanced link!
    await setAppearance(page, 'light', false);
    await navTo(page, 'windows');
    await page.click('[data-testid="sidebar-create-btn"]');
    await page.waitForSelector('[data-testid="quick-create-advanced-link"]', { timeout: 5000 });
    await page.click('[data-testid="quick-create-advanced-link"]');
    await page.waitForSelector('[data-testid="editor-name-input"]', { timeout: 6000 });
    await page.mouse.move(10, 10);
    await page.waitForTimeout(300);
    await assertZeroAntNodes(page, 'create', report);
    await snap('17-profile-editor-light.png');

    // 18. Compact 860x620 Viewport (Light) — zero overflow + ONLY 1 expand sidebar button!
    await navTo(page, 'windows');
    await page.waitForSelector('[data-testid="windows-table"]', { timeout: 6000 });
    await page.setViewportSize({ width: 860, height: 620 });
    await page.waitForTimeout(350);
    const compactCheck = await page.evaluate(() => {
      const p1Name = Array.from(document.querySelectorAll('tr[data-row-profile-id="1"] span')).find(
        (el) => (el.textContent || '').includes('日本旗舰主店')
      );
      const p2Name = Array.from(document.querySelectorAll('tr[data-row-profile-id="2"] span')).find(
        (el) => (el.textContent || '').includes('美西投放主力')
      );
      return {
        innerWidth: window.innerWidth,
        innerHeight: window.innerHeight,
        docOverflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
        bodyOverflow: document.body.scrollWidth - document.body.clientWidth,
        expandButtonsCount: document.querySelectorAll('[aria-label="展开侧栏"]').length,
        p1NameNotTruncated: Boolean(p1Name && p1Name.scrollWidth <= p1Name.clientWidth + 2),
        p2NameNotTruncated: Boolean(p2Name && p2Name.scrollWidth <= p2Name.clientWidth + 2),
      };
    });
    report.checks.compact860x620 = compactCheck;
    await snap('18-compact-860x620-light.png');
    if (
      compactCheck.docOverflow > 1 ||
      compactCheck.bodyOverflow > 1 ||
      compactCheck.expandButtonsCount !== 1 ||
      !compactCheck.p1NameNotTruncated ||
      !compactCheck.p2NameNotTruncated
    ) {
      throw new Error(`860x620 check failed: ${JSON.stringify(compactCheck)}`);
    }

    // Close running browsers cleanly
    await invoke(page, 'close_all_profiles');
    await page.waitForTimeout(350);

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
    throw new Error('v3.0.0 Wave 2 UI E2E failed');
  }
  console.log(
    'ALL 19 v3.0.0 WAVE 2B SCREENSHOTS & 10-PAGE ZERO-ANTD ASSERTIONS PASSED (0 errors, 0 foreground activations)!'
  );
}

main().catch((err) => {
  console.error('FAIL:', err);
  process.exit(1);
});
