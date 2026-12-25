import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { execFileSync, spawn } from 'node:child_process';
import { chromium } from 'playwright';

const ROOT = path.resolve(import.meta.dirname, '..');
const OUT_DIR = path.join(ROOT, 'artifacts', 'v2.14.0-qa');
fs.mkdirSync(OUT_DIR, { recursive: true });

function parseArgs() {
  const args = process.argv.slice(2);
  let exePath = path.join(os.tmpdir(), 'LumaBrowse-v214-qa', 'LumaBrowse.exe');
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

function rawHttpRequest(port, reqText) {
  return new Promise((resolve, reject) => {
    const sock = net.createConnection({ host: '127.0.0.1', port }, () => {
      sock.write(reqText);
    });
    let raw = '';
    sock.setTimeout(5000);
    sock.on('data', (d) => (raw += d.toString('utf8')));
    sock.on('end', () => {
      const idx = raw.indexOf('\r\n\r\n');
      const head = idx >= 0 ? raw.slice(0, idx) : raw;
      const body = idx >= 0 ? raw.slice(idx + 4) : '';
      const status = Number((head.split('\r\n')[0] || '').split(' ')[1] || 0);
      resolve({ status, head, body });
    });
    sock.on('error', reject);
    sock.on('timeout', () => sock.destroy(new Error('rawHttp timeout')));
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

async function waitForCondition(fn, timeoutMs = 25000, intervalMs = 150, label = 'condition') {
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

function startFixtureServer() {
  const seenEchoCookies = [];
  return new Promise((resolve, reject) => {
    const srv = http.createServer((req, res) => {
      const u = new URL(req.url || '/', 'http://127.0.0.1');
      if (u.pathname === '/set-shop') {
        res.writeHead(200, {
          'Content-Type': 'text/html; charset=utf-8',
          'Set-Cookie': 'luma_shop_token=SHOP_SECRET_VAL_214; Path=/; HttpOnly',
        });
        res.end('<title>Shop Cookie Seed</title><h1>Shop Cookie Seeded</h1>');
        return;
      }
      if (u.pathname === '/set-other') {
        res.writeHead(200, {
          'Content-Type': 'text/html; charset=utf-8',
          'Set-Cookie': 'luma_other_token=OTHER_SECRET_VAL_214; Path=/',
        });
        res.end('<title>Other Cookie Seed</title><h1>Other Cookie Seeded</h1>');
        return;
      }
      if (u.pathname === '/echo-cookie') {
        const host = req.headers.host || '';
        const cookieHdr = req.headers.cookie || '';
        seenEchoCookies.push({ host, cookieHdr, tag: u.searchParams.get('tag') || '' });
        res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' });
        res.end(`<title>Echo ${host}</title><pre>${cookieHdr}</pre>`);
        return;
      }
      if (u.pathname === '/live-tab-214') {
        res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' });
        res.end('<title>LumaBrowse v2.14 Live Tab</title><h1>Live Tab Ready</h1>');
        return;
      }
      res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' });
      res.end('<title>Fixture Home</title><h1>OK</h1>');
    });
    srv.listen(0, '127.0.0.1', () => {
      resolve({
        port: srv.address().port,
        seenEchoCookies,
        close: () => new Promise((r) => srv.close(() => r())),
      });
    });
    srv.on('error', reject);
  });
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
    120,
    'luma-shell ready'
  );
  await page.waitForTimeout(450);
  return { child, browser, page, consoleErrors, pageErrors };
}

async function main() {
  const { exePath } = parseArgs();
  if (!fs.existsSync(exePath)) throw new Error(`Executable not found: ${exePath}`);
  const lumactlPath = path.join(path.dirname(exePath), 'lumactl.exe');
  if (!fs.existsSync(lumactlPath)) throw new Error(`lumactl.exe not found: ${lumactlPath}`);

  const watcher = startForegroundWatcher();
  await watcher.ready;
  const fixture = await startFixtureServer();

  const trackedPids = new Set();
  const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-v214-assets-'));

  const report = {
    version: '2.14.0',
    exePath,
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
    console.log(`[v2.14.0] Launching ${exePath} with fixture http://127.0.0.1:${fixture.port}`);
    app = await launchApp(exePath, dataDir, trackedPids);
    const { page } = app;

    // Seed profiles: #1 (existing), #2 (Target B), #3/#4 (Saved Views Japanese VIP), #5 (US normal)
    const boot0 = await invoke(page, 'get_bootstrap_state');
    await invoke(page, 'save_profile', {
      id: 0,
      count: 1,
      config: {
        ...boot0.prefs.quick,
        name: 'Cookie接收窗 B',
        group: '美西普通组',
        tags: ['US'],
        proxy: '',
      },
    });
    await invoke(page, 'save_profile', {
      id: 0,
      count: 1,
      config: {
        ...boot0.prefs.quick,
        name: 'Alpha日本旗舰店',
        group: '日本高优组',
        tags: ['VIP', 'JP'],
        proxy: '',
      },
    });
    await invoke(page, 'save_profile', {
      id: 0,
      count: 1,
      config: {
        ...boot0.prefs.quick,
        name: 'Zulu日本高优店',
        group: '日本高优组',
        tags: ['VIP', 'JP'],
        proxy: '',
      },
    });
    await invoke(page, 'inline_update_profile', { payload: { id: 3, favorite: true } });
    await invoke(page, 'inline_update_profile', { payload: { id: 4, favorite: true } });
    await invoke(page, 'batch_import_routes', {
      rawText: 'socks5://u214:CompactRouteSecret!214@10.40.0.1:1080',
      group: '日本专线',
    });
    await page.waitForTimeout(450);

    // =========================================================================
    // SUITE 1: Real Cross-Profile Cookie Transfer with Domain Filtering & Zero Plaintext
    // =========================================================================
    console.log('[Suite 1] Real Chromium 148 Cross-Profile Cookie Transfer + Domain Filter...');
    const sessA = await invoke(page, 'open_profile', { id: 1 });
    if (sessA?.pid) trackedPids.add(sessA.pid);
    const sessB = await invoke(page, 'open_profile', { id: 2 });
    if (sessB?.pid) trackedPids.add(sessB.pid);

    await waitForCondition(
      async () => {
        const b = await invoke(page, 'get_bootstrap_state');
        const rA = b.running.find((r) => r.profileId === 1);
        const rB = b.running.find((r) => r.profileId === 2);
        return rA?.cdpPort && rB?.cdpPort ? { rA, rB } : null;
      },
      25000,
      200,
      'both Chromium 148 windows CDP ready'
    );

    // Seed two distinct-domain cookies inside real Window A: 127.0.0.1 vs localhost
    await invoke(page, 'create_profile_tab', {
      profileId: 1,
      url: `http://127.0.0.1:${fixture.port}/set-shop`,
    });
    await invoke(page, 'create_profile_tab', {
      profileId: 1,
      url: `http://localhost:${fixture.port}/set-other`,
    });
    await invoke(page, 'create_profile_tab', {
      profileId: 1,
      url: `http://127.0.0.1:${fixture.port}/live-tab-214`,
    });

    const sourceCookies = await waitForCondition(
      async () => {
        const v = await invoke(page, 'list_profile_cookies', { profileId: 1 });
        const names = (v.items || []).map((c) => c.name);
        return names.includes('luma_shop_token') && names.includes('luma_other_token') ? v : null;
      },
      15000,
      250,
      'Window A seeded both cookies'
    );

    // Open Window A's Detail Drawer -> Cookie tab -> Cross-Profile Cookie Transfer modal
    await page.click('[data-testid="inspect-profile-btn-1"]');
    await page.waitForSelector('[data-testid="drawer-profile-title"]', { timeout: 6000 });
    await page.locator('[data-testid="profile-detail-drawer"] [role="tab"]', { hasText: '账号与 Cookie' }).click();
    await page.waitForSelector('[data-testid="drawer-cookie-transfer-btn"]', { timeout: 6000 });
    await page.waitForTimeout(300);

    await page.click('[data-testid="drawer-cookie-transfer-btn"]');
    await page.waitForSelector('[data-testid="cookie-transfer-modal"]', { timeout: 6000 });

    // Select Target Window B (#2) and filter strictly to domain `127.0.0.1`
    await page.locator('[data-testid="cookie-transfer-targets-select"] button', { hasText: 'Cookie接收窗 B' }).click();
    await page.fill('[data-testid="cookie-transfer-domain-input"]', '127.0.0.1');
    await page.waitForTimeout(200);

    const shot1 = path.join(OUT_DIR, '01-cookie-transfer-modal-light.png');
    await page.screenshot({ path: shot1 });
    report.screenshots.push(shot1);

    // Execute real cross-profile transfer!
    await page.click('[data-testid="cookie-transfer-submit-btn"]');
    await page.waitForSelector('[data-testid="cookie-transfer-result"]', { timeout: 8000 });
    await page.waitForTimeout(250);
    const resultText = await page.locator('[data-testid="cookie-transfer-result"]').innerText();

    const shot2 = path.join(OUT_DIR, '02-cookie-transfer-done-light.png');
    await page.screenshot({ path: shot2 });
    report.screenshots.push(shot2);

    // Close modal & drawer
    await page.keyboard.press('Escape');
    await page.waitForTimeout(150);
    await page.locator('[data-testid="sheet-close"]').click();
    await page.waitForTimeout(200);

    // Verify inside real Window B: navigate to both 127.0.0.1 and localhost echo endpoints!
    await invoke(page, 'create_profile_tab', {
      profileId: 2,
      url: `http://127.0.0.1:${fixture.port}/echo-cookie?tag=target-127`,
    });
    await invoke(page, 'create_profile_tab', {
      profileId: 2,
      url: `http://localhost:${fixture.port}/echo-cookie?tag=target-localhost`,
    });

    await waitForCondition(
      () =>
        fixture.seenEchoCookies.some((e) => e.tag === 'target-127') &&
        fixture.seenEchoCookies.some((e) => e.tag === 'target-localhost'),
      15000,
      200,
      'Window B hit both echo endpoints'
    );

    const hit127 = fixture.seenEchoCookies.find((e) => e.tag === 'target-127');
    const hitLocalhost = fixture.seenEchoCookies.find((e) => e.tag === 'target-localhost');
    const targetCookies = await invoke(page, 'list_profile_cookies', { profileId: 2 });
    const targetNames = (targetCookies.items || []).map((c) => c.name);

    // Zero-plaintext audit across DOM & activity logs
    const domText = await page.evaluate(() => document.body?.innerText || '');
    const activities = await invoke(page, 'list_activities');
    const actJson = JSON.stringify(activities);
    const zeroPlaintextLeak =
      !domText.includes('SHOP_SECRET_VAL_214') &&
      !domText.includes('OTHER_SECRET_VAL_214') &&
      !actJson.includes('SHOP_SECRET_VAL_214') &&
      !actJson.includes('OTHER_SECRET_VAL_214');

    if (
      !hit127.cookieHdr.includes('luma_shop_token=SHOP_SECRET_VAL_214') ||
      hitLocalhost.cookieHdr.includes('luma_other_token') ||
      !targetNames.includes('luma_shop_token') ||
      targetNames.includes('luma_other_token') ||
      !zeroPlaintextLeak
    ) {
      throw new Error(
        `Cross-profile cookie transfer assertion failed: hit127=${JSON.stringify(hit127)} hitLocalhost=${JSON.stringify(hitLocalhost)} targetNames=${JSON.stringify(targetNames)} zeroLeak=${zeroPlaintextLeak}`
      );
    }

    report.suites.suite1_cookieTransfer = {
      sourceCookieCount: sourceCookies.count,
      targetMatchedNames: targetNames,
      realBrowserSentShopCookie: true,
      excludedOtherDomainCookie: true,
      resultText: resultText.replace(/\s+/g, ' ').trim(),
      zeroPlaintextLeak,
    };
    console.log('[Suite 1] PASS:', JSON.stringify(report.suites.suite1_cookieTransfer));

    // =========================================================================
    // SUITE 4 (run while Window A is still live!): Control API + lumactl tabs & integrity
    // =========================================================================
    console.log('[Suite 4] Testing Control API /api/tabs & /api/system/integrity + lumactl CLI...');
    const apiPort = await getFreePort();
    await invoke(page, 'set_control_api_enabled', { enabled: true, port: apiPort });
    await page.waitForTimeout(300);
    const apiMeta = JSON.parse(fs.readFileSync(path.join(dataDir, 'control_api.json'), 'utf8'));
    const tok = apiMeta.token;

    // 4a. Verify strict 401 without Bearer token / with invalid token on both path aliases
    const unauthTabs1 = await rawHttpRequest(
      apiMeta.port,
      `GET /api/tabs HTTP/1.1\r\nHost: 127.0.0.1:${apiMeta.port}\r\nConnection: close\r\n\r\n`
    );
    const unauthTabs2 = await rawHttpRequest(
      apiMeta.port,
      `GET /api/v1/tabs HTTP/1.1\r\nHost: 127.0.0.1:${apiMeta.port}\r\nAuthorization: Bearer invalid\r\nConnection: close\r\n\r\n`
    );
    const unauthInt1 = await rawHttpRequest(
      apiMeta.port,
      `GET /api/system/integrity HTTP/1.1\r\nHost: 127.0.0.1:${apiMeta.port}\r\nConnection: close\r\n\r\n`
    );
    const unauthInt2 = await rawHttpRequest(
      apiMeta.port,
      `GET /api/v1/system/integrity HTTP/1.1\r\nHost: 127.0.0.1:${apiMeta.port}\r\nAuthorization: Bearer wrong\r\nConnection: close\r\n\r\n`
    );
    if (
      unauthTabs1.status !== 401 ||
      unauthTabs2.status !== 401 ||
      unauthInt1.status !== 401 ||
      unauthInt2.status !== 401
    ) {
      throw new Error(
        `401 auth gate failed: ${JSON.stringify([unauthTabs1.status, unauthTabs2.status, unauthInt1.status, unauthInt2.status])}`
      );
    }

    // 4b. Authenticated GET /api/tabs and GET /api/system/integrity
    const authTabsRes = await rawHttpRequest(
      apiMeta.port,
      `GET /api/tabs HTTP/1.1\r\nHost: 127.0.0.1:${apiMeta.port}\r\nAuthorization: Bearer ${tok}\r\nConnection: close\r\n\r\n`
    );
    const authIntRes = await rawHttpRequest(
      apiMeta.port,
      `GET /api/system/integrity HTTP/1.1\r\nHost: 127.0.0.1:${apiMeta.port}\r\nAuthorization: Bearer ${tok}\r\nConnection: close\r\n\r\n`
    );
    const tabsJson = JSON.parse(authTabsRes.body);
    const intJson = JSON.parse(authIntRes.body);
    const hasLiveTab214 = (tabsJson.tabs || []).some((t) =>
      String(t.url || '').includes('/live-tab-214')
    );
    const apiZeroSecret =
      !authIntRes.body.includes(tok) &&
      !authIntRes.body.includes('CompactRouteSecret!214') &&
      !authIntRes.body.includes('dpapi:v1:');

    if (
      authTabsRes.status !== 200 ||
      !hasLiveTab214 ||
      authIntRes.status !== 200 ||
      !intJson.healthy ||
      !intJson.redbOk ||
      intJson.dpapiCorrupted !== 0 ||
      !apiZeroSecret
    ) {
      throw new Error(
        `Authenticated API checks failed: tabs=${authTabsRes.status}/${hasLiveTab214} int=${authIntRes.status}/${intJson.healthy} zeroSecret=${apiZeroSecret}`
      );
    }

    // 4c. Real lumactl.exe tabs & lumactl.exe integrity CLI execution (exit 0)
    const cliTabsRaw = execFileSync(lumactlPath, ['--data-dir', dataDir, 'tabs'], {
      encoding: 'utf8',
      windowsHide: true,
    });
    const cliIntRaw = execFileSync(lumactlPath, ['--data-dir', dataDir, 'integrity'], {
      encoding: 'utf8',
      windowsHide: true,
    });
    const cliTabs = JSON.parse(cliTabsRaw);
    const cliInt = JSON.parse(cliIntRaw);
    if (
      !(cliTabs.tabs || []).some((t) => String(t.url || '').includes('/live-tab-214')) ||
      !cliInt.healthy ||
      !cliInt.redbOk ||
      cliIntRaw.includes('CompactRouteSecret!214')
    ) {
      throw new Error(`lumactl CLI output invalid: tabs=${cliTabsRaw} int=${cliIntRaw}`);
    }

    report.suites.suite4_controlApiLumactl = {
      unauthorizedStatuses: [unauthTabs1.status, unauthTabs2.status, unauthInt1.status, unauthInt2.status],
      apiTabsCount: tabsJson.count,
      liveTab214Found: hasLiveTab214,
      apiIntegrityHealthy: intJson.healthy,
      apiZeroSecretLeak: apiZeroSecret,
      lumactlTabsCount: cliTabs.count,
      lumactlIntegrityHealthy: cliInt.healthy,
    };
    console.log('[Suite 4] PASS:', JSON.stringify(report.suites.suite4_controlApiLumactl));

    // Close both real Chromium windows cleanly before Suites 2 & 3
    await invoke(page, 'close_all_profiles');
    await invoke(page, 'set_control_api_enabled', { enabled: false, port: null });
    await page.waitForTimeout(450);

    // =========================================================================
    // SUITE 2: Persistent Named Saved Views (Filter + QuickFilter + Sort + Reload + Delete)
    // =========================================================================
    console.log('[Suite 2] Testing Persistent Named Saved Views (filter + quick-filter + sort + reload)...');
    // Apply quickFilter `已标星` + project `日本高优组` + sort `窗口名称 DESC`
    await page.click('[data-testid="filter-popover-btn"]');
    await page.waitForSelector('[data-testid="qf-chip-favorite"]', { timeout: 5000 });
    await page.click('[data-testid="qf-chip-favorite"]');
    await page.keyboard.press('Escape');
    await page.waitForTimeout(120);
    await page.click('[data-testid="sort-col-name"]'); // ASC
    await page.waitForTimeout(80);
    await page.click('[data-testid="sort-col-name"]'); // DESC -> Zulu日本高优店 comes before Alpha日本旗舰店!
    await page.waitForTimeout(150);

    // Save named view `日本高优运维`
    await page.click('[data-testid="save-filter-btn"]');
    await page.fill('[data-testid="save-filter-name-input"]', '日本高优运维');
    await page.keyboard.press('Enter');
    await page.waitForSelector('[data-testid="saved-filter-pill-日本高优运维"]', { timeout: 6000 });
    await page.waitForTimeout(220);

    const shot3 = path.join(OUT_DIR, '03-saved-views-light.png');
    await page.screenshot({ path: shot3 });
    report.screenshots.push(shot3);

    await page.keyboard.press('Control+Shift+D');
    await page.mouse.move(10, 10);
    await page.waitForTimeout(300);
    const shot4 = path.join(OUT_DIR, '04-saved-views-dark.png');
    await page.screenshot({ path: shot4 });
    report.screenshots.push(shot4);
    await page.keyboard.press('Control+Shift+D');
    await page.waitForTimeout(200);

    const savedViewsRaw = await page.evaluate(() => localStorage.getItem('luma_saved_views_v1'));
    if (
      !savedViewsRaw ||
      !savedViewsRaw.includes('日本高优运维') ||
      !savedViewsRaw.includes('"quickFilter":"favorite"') ||
      !savedViewsRaw.includes('"sortField":"name"') ||
      !savedViewsRaw.includes('"sortDir":"desc"')
    ) {
      throw new Error(`Saved Views localStorage payload incomplete: ${savedViewsRaw}`);
    }

    // Reset all filters & sort to default, then reload page to prove restart persistence
    await page.click('[data-testid="reset-all-filters-btn"]');
    await page.click('[data-testid="sort-reset-default-btn"]');
    await page.waitForTimeout(200);

    await page.reload({ waitUntil: 'domcontentloaded' });
    await page.waitForSelector('[data-testid="saved-filter-pill-日本高优运维"]', { timeout: 15000 });
    await page.waitForTimeout(300);

    // Click saved view pill -> must restore quickFilter=favorite AND sort=name DESC (`Zulu` first!)
    await page.click('[data-testid="saved-filter-pill-日本高优运维"]');
    await page.waitForTimeout(200);
    await page.click('[data-testid="filter-popover-btn"]');
    await page.waitForSelector('[data-testid="qf-chip-favorite"]', { timeout: 4000 });
    const qfFavActive = await page.getAttribute('[data-testid="qf-chip-favorite"]', 'data-active');
    await page.keyboard.press('Escape');
    await page.waitForTimeout(120);
    const sortPillText = await page.locator('[data-testid="sort-reset-default-btn"]').innerText();
    const firstRowName = await page.evaluate(
      () => document.querySelector('[data-testid="windows-table"] tbody tr[data-row-profile-id]')?.textContent || ''
    );
    const visibleRowCount = await page.evaluate(
      () => document.querySelectorAll('[data-testid="windows-table"] tbody tr[data-row-profile-id]').length
    );

    if (
      qfFavActive !== '1' ||
      !sortPillText.includes('窗口名称 ↓') ||
      !firstRowName.includes('Zulu日本高优店') ||
      visibleRowCount !== 2
    ) {
      throw new Error(
        `Saved view restore mismatch: qfFav=${qfFavActive} sortPill=${sortPillText} firstRow=${firstRowName} rows=${visibleRowCount}`
      );
    }

    // Delete saved view cleanly
    await page.click('[data-testid="saved-filter-delete-日本高优运维"]');
    await waitForCondition(
      () => page.evaluate(() => !document.querySelector('[data-testid="saved-filter-pill-日本高优运维"]')),
      5000,
      100,
      'saved view deleted from DOM'
    );
    const afterDelLocal = await page.evaluate(() => localStorage.getItem('luma_saved_views_v1') || '');
    if (afterDelLocal.includes('日本高优运维')) {
      throw new Error(`Deleted view still present in localStorage: ${afterDelLocal}`);
    }

    report.suites.suite2_savedViews = {
      persistedAfterReload: true,
      restoredQuickFilterFavorite: qfFavActive === '1',
      restoredSortDesc: sortPillText.trim(),
      firstRowRestored: 'Zulu日本高优店',
      visibleRowCount,
      deletedCleanly: true,
    };
    console.log('[Suite 2] PASS:', JSON.stringify(report.suites.suite2_savedViews));

    // =========================================================================
    // SUITE 3: Online redb Database Compaction (300 Profiles -> Purge 295 -> Real Disk Shrink!)
    // =========================================================================
    console.log('[Suite 3] Seeding 300 profiles, purging 295, and running online redb compaction...');
    const bootPre = await invoke(page, 'get_bootstrap_state');
    const addedIds = await invoke(page, 'save_profile', {
      id: 0,
      count: 300,
      config: {
        ...bootPre.prefs.quick,
        name: '紧缩压测环境',
        group: '临时清理组',
        note: 'redb-compaction-payload-'.repeat(16),
        proxy: '',
      },
    });
    // Trigger an additional write transaction to grow redb pages cleanly
    await invoke(page, 'inline_update_profile', {
      payload: { id: addedIds[0], note: 'updated-before-purge' },
    });
    // Trash & permanently purge all 300 temporary profiles
    await invoke(page, 'delete_profiles', { ids: addedIds, permanent: false });
    await invoke(page, 'purge_trashed_profiles', { ids: addedIds });
    // One lightweight save so redb commits freed B-tree pages into the free list
    await invoke(page, 'inline_update_profile', { payload: { id: 1, note: '紧凑压测后校验' } });
    await page.waitForTimeout(300);

    await page.click('[data-nav="data"]');
    await page.waitForSelector('[data-testid="compact-database-btn"]', { timeout: 8000 });
    await page.click('[data-testid="compact-database-btn"]');
    await page.waitForSelector('[data-testid="compact-database-result"]', { timeout: 10000 });
    await page.waitForTimeout(350);

    const beforeBytes = Number(
      await page.getAttribute('[data-testid="compact-database-result"]', 'data-before-bytes')
    );
    const afterBytes = Number(
      await page.getAttribute('[data-testid="compact-database-result"]', 'data-after-bytes')
    );
    const postCompactHealth = await invoke(page, 'run_integrity_health_check');

    const shot5 = path.join(OUT_DIR, '05-datapage-compact-dpapi-green-light.png');
    await page.screenshot({ path: shot5 });
    report.screenshots.push(shot5);

    if (
      !(beforeBytes > 0 && afterBytes < beforeBytes) ||
      !postCompactHealth.healthy ||
      !postCompactHealth.redbOk ||
      postCompactHealth.dpapiCorrupted !== 0
    ) {
      throw new Error(
        `redb compaction gate failed: before=${beforeBytes} after=${afterBytes} health=${JSON.stringify(postCompactHealth)}`
      );
    }

    report.suites.suite3_redbCompaction = {
      beforeBytes,
      afterBytes,
      freedBytes: beforeBytes - afterBytes,
      shrinkRatioPct: Number((((beforeBytes - afterBytes) / beforeBytes) * 100).toFixed(1)),
      postCompactHealthy: postCompactHealth.healthy,
      postCompactDpapiChecked: postCompactHealth.dpapiChecked,
      postCompactDpapiHealthy: postCompactHealth.dpapiHealthy,
    };
    console.log('[Suite 3] PASS:', JSON.stringify(report.suites.suite3_redbCompaction));

    report.consoleErrors = app.consoleErrors;
    report.pageErrors = app.pageErrors;
    if (app.consoleErrors.length > 0 || app.pageErrors.length > 0) {
      throw new Error(
        `Runtime errors detected: console=${JSON.stringify(app.consoleErrors)} page=${JSON.stringify(app.pageErrors)}`
      );
    }
    report.passed = true;
  } finally {
    await fixture.close().catch(() => {});
    if (app) {
      await app.browser.close().catch(() => {});
      if (app.child && !app.child.killed) {
        app.child.kill('SIGTERM');
        await new Promise((r) => setTimeout(r, 700));
      }
    }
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
    throw new Error('v2.14.0 assets-ops E2E failed');
  }
  console.log('ALL v2.14.0 ASSETS & OPS SUITES PASSED (0 errors, 0 foreground activations)!');
}

main().catch((err) => {
  console.error('FAIL:', err);
  process.exit(1);
});
