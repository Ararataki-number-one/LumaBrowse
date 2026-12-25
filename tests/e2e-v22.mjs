import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { chromium } from 'playwright';

const ROOT = path.resolve(import.meta.dirname, '..');
const OUT_DIR = path.join(ROOT, 'artifacts', 'v2.2.0-qa');
fs.mkdirSync(OUT_DIR, { recursive: true });

function parseArgs() {
  const args = process.argv.slice(2);
  let exePath = path.join(os.tmpdir(), 'LumaBrowse-v22-qa', 'LumaBrowse.exe');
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
    await new Promise((r) => setTimeout(r, 250));
  }
  throw new Error(`Timed out waiting for ${url}`);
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
      const pidSet = new Set(trackedPids.filter(Boolean).map(String));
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

async function launchManager(exePath, dataDir, trackedPids) {
  const cdpPort = await getFreePort();
  const proc = spawn(exePath, [], {
    cwd: path.dirname(exePath),
    env: {
      ...process.env,
      LUMA_TEST_BACKGROUND: '1',
      LUMA_TEST_CDP_PORT: String(cdpPort),
      LUMA_DATA_DIR: dataDir,
    },
    stdio: 'pipe',
    windowsHide: true,
  });
  trackedPids.push(proc.pid);

  await waitForHttp(`http://127.0.0.1:${cdpPort}/json/version`, 30000);
  for (let i = 0; i < 40; i++) {
    try {
      const res = await httpGetText(`http://127.0.0.1:${cdpPort}/json/list`);
      const list = JSON.parse(res.body);
      if (Array.isArray(list) && list.some((t) => t.type === 'page' && t.url && t.url !== 'about:blank')) {
        break;
      }
    } catch {
      // retry
    }
    await new Promise((r) => setTimeout(r, 250));
  }
  const browser = await chromium.connectOverCDP(`http://127.0.0.1:${cdpPort}`);
  let page = null;
  for (let i = 0; i < 30; i++) {
    for (const ctx of browser.contexts()) {
      for (const p of ctx.pages()) {
        if (p.url() && p.url() !== 'about:blank') {
          page = p;
          break;
        }
      }
      if (page) break;
    }
    if (page) break;
    await new Promise((r) => setTimeout(r, 250));
  }
  if (!page) page = browser.contexts()[0]?.pages()[0];
  if (!page) throw new Error('Could not attach to LumaBrowse WebView2 page');
  await page.waitForSelector('.luma-shell', { timeout: 25000 });
  await page.waitForTimeout(450);
  return { proc, browser, page };
}

async function stopManager(proc, browser) {
  if (browser) await browser.close().catch(() => {});
  if (proc && !proc.killed) {
    proc.kill('SIGTERM');
    await new Promise((r) => setTimeout(r, 900));
  }
}

async function tauriInvoke(page, cmd, args = {}) {
  return page.evaluate(({ c, a }) => window.__TAURI_INTERNALS__.invoke(c, a), { c: cmd, a: args });
}

async function assertNoOverflow(page, label) {
  const m = await page.evaluate(() => ({
    innerWidth: window.innerWidth,
    scrollWidth: document.documentElement.scrollWidth,
    clientWidth: document.documentElement.clientWidth,
    theme: document.documentElement.getAttribute('data-theme'),
  }));
  if (m.scrollWidth > m.clientWidth + 1) {
    throw new Error(`Horizontal overflow on ${label}: scrollWidth=${m.scrollWidth} > clientWidth=${m.clientWidth}`);
  }
  return m;
}

async function main() {
  const { exePath } = parseArgs();
  if (!fs.existsSync(exePath)) {
    throw new Error(`LumaBrowse.exe not found: ${exePath}`);
  }

  const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-v22-e2e-'));
  const report = {
    startedAt: new Date().toISOString(),
    exePath,
    trackedPids: [],
    checks: {},
    darkPages: [],
    screenshots: [],
    consoleErrors: [],
    pageErrors: [],
    foregroundActivations: null,
  };

  const watcher = startForegroundWatcher();
  await watcher.ready;

  let sess1 = null;
  let sess2 = null;

  try {
    // ================= SESSION 1 =================
    console.log('Launching Session 1:', exePath);
    sess1 = await launchManager(exePath, dataDir, report.trackedPids);
    const { page } = sess1;
    page.on('console', (m) => {
      if (m.type() === 'error') report.consoleErrors.push(m.text());
    });
    page.on('pageerror', (e) => report.pageErrors.push(String(e)));

    const boot0 = await tauriInvoke(page, 'get_bootstrap_state');
    const crEng = (boot0.detectedEngines || []).find((e) => e.family === 'chromium');
    if (!crEng?.available || !crEng.isFingerprintPatched) {
      throw new Error(`Expected Fingerprint-Chromium 148 active #1, got: ${JSON.stringify(crEng)}`);
    }
    report.checks.activeKernel = `${crEng.detectedName} ${crEng.version}`;
    console.log('Verified active kernel:', report.checks.activeKernel);

    // Seed project + star it + 2 proxies + 2 extra profiles for rich commercial workspace testing
    await tauriInvoke(page, 'save_project', { name: '日本电商组' });
    await tauriInvoke(page, 'toggle_favorite_project', { name: '日本电商组' });
    await tauriInvoke(page, 'batch_import_routes', {
      rawText: 'http://127.0.0.1:7897\nsocks5://demo:s3cr3t22@127.0.0.1:1080',
      group: '实测线路',
    });
    const fpA = await tauriInvoke(page, 'generate_fingerprint', {
      os: 'windows',
      current: null,
      scope: 'all',
      alignKernelMajor: '148',
    });
    fpA.timezoneMode = 'custom';
    fpA.timezone = 'Asia/Tokyo';
    fpA.languages = ['ja-JP', 'ja', 'en-US'];
    const fpB = await tauriInvoke(page, 'generate_fingerprint', {
      os: 'macos',
      current: null,
      scope: 'all',
      alignKernelMajor: '148',
    });
    fpB.timezoneMode = 'custom';
    fpB.timezone = 'America/New_York';
    fpB.languages = ['en-US', 'en'];
    await tauriInvoke(page, 'save_profile', {
      id: 0,
      config: {
        ...boot0.prefs.quick,
        name: '美西投放 · 02',
        note: 'TikTok 美区主号',
        tags: ['US'],
        runtime: 'chromium',
        proxy: 'http://127.0.0.1:7897',
        bridgeAlways: true,
        home: '',
        pages: [],
        fingerprint: fpB,
      },
      count: 1,
    });
    await tauriInvoke(page, 'save_profile', {
      id: 0,
      config: {
        ...boot0.prefs.quick,
        name: '伦敦独立站 · 03',
        note: 'Shopify 欧洲店',
        tags: ['UK'],
        runtime: 'chromium',
        proxy: '',
        bridgeAlways: true,
        home: '',
        pages: [],
        fingerprint: fpA,
      },
      count: 1,
    });
    await page.waitForTimeout(500);

    // 1. REAL MOUSE COLUMN RESIZE DRAG
    console.log('1/7 Testing real mouse header column resize + persistence...');
    const nameTh = page.locator('th[data-col-key="name"]').first();
    const beforeBox = await nameTh.boundingBox();
    const handle = page.locator('[data-testid="col-resize-name"]').first();
    const handleBox = await handle.boundingBox();
    if (!beforeBox || !handleBox) throw new Error('Missing name header or resize handle');

    const startX = handleBox.x + handleBox.width / 2;
    const startY = handleBox.y + handleBox.height / 2;
    await page.mouse.move(startX, startY);
    await page.mouse.down();
    await page.mouse.move(startX + 86, startY, { steps: 10 });
    await page.mouse.up();
    await page.waitForTimeout(550);

    const afterBox = await nameTh.boundingBox();
    const prefsAfterResize = await tauriInvoke(page, 'get_prefs');
    if (!afterBox || afterBox.width < beforeBox.width + 55) {
      throw new Error(`Column resize did not widen header: before=${beforeBox.width} after=${afterBox?.width}`);
    }
    if (!prefsAfterResize.columnWidths?.name || prefsAfterResize.columnWidths.name < beforeBox.width + 55) {
      throw new Error(`Column width not persisted to prefs: ${JSON.stringify(prefsAfterResize.columnWidths)}`);
    }
    report.checks.columnResize = {
      beforeW: Math.round(beforeBox.width),
      afterW: Math.round(afterBox.width),
      savedWidth: prefsAfterResize.columnWidths.name,
    };
    console.log('Column resize passed:', JSON.stringify(report.checks.columnResize));

    // 2. INLINE EDITING: NAME + NOTE + INLINE COLORED TAG POPOVER
    console.log('2/7 Testing inline name, note, and colored tag popover editing...');
    await page.click('[data-testid="inline-name-btn-1"]');
    await page.waitForSelector('[data-testid="inline-name-input-1"]', { timeout: 5000 });
    await page.fill('[data-testid="inline-name-input-1"]', '东京旗舰主店');
    await page.press('[data-testid="inline-name-input-1"]', 'Enter');
    await page.waitForFunction(() => document.body.innerText.includes('东京旗舰主店'), null, { timeout: 6000 });

    await page.click('[data-testid="inline-note-cell-1"]');
    await page.waitForSelector('[data-testid="inline-note-input-1"]', { timeout: 5000 });
    await page.fill('[data-testid="inline-note-input-1"]', '高转化核心主店铺');
    await page.press('[data-testid="inline-note-input-1"]', 'Enter');
    await page.waitForFunction(() => document.body.innerText.includes('高转化核心主店铺'), null, { timeout: 6000 });

    await page.click('[data-testid="inline-tags-cell-1"]');
    await page.waitForSelector('[data-testid="inline-tags-popover"]', { timeout: 5000 });
    await page.fill('[data-testid="inline-tag-create-input"]', 'VIP22');
    await page.press('[data-testid="inline-tag-create-input"]', 'Enter');
    await page.waitForTimeout(450);
    const shotInlineTags = path.join(OUT_DIR, '03-inline-tags-popover-light.png');
    await page.screenshot({ path: shotInlineTags });
    report.screenshots.push(shotInlineTags);
    // Close popover by clicking outside
    await page.mouse.click(20, 20);
    await page.waitForTimeout(300);

    const domAfterInline = await page.evaluate(() => document.body.innerText);
    if (!domAfterInline.includes('VIP22')) {
      throw new Error('Inline created tag VIP22 not rendered in table!');
    }
    report.checks.inlineEditing = { name: '东京旗舰主店', note: '高转化核心主店铺', tag: 'VIP22' };

    // 3. SAVED FILTER VIEW
    console.log('3/7 Testing saved filter view persistence...');
    await page.fill('input[placeholder*="搜索窗口名称"]', '东京');
    await page.waitForSelector('[data-testid="save-filter-btn"]', { timeout: 5000 });
    await page.click('[data-testid="save-filter-btn"]');
    await page.waitForSelector('[data-testid="save-filter-name-input"]', { timeout: 5000 });
    await page.fill('[data-testid="save-filter-name-input"]', '东京重点店');
    await page.press('[data-testid="save-filter-name-input"]', 'Enter');
    await page.waitForSelector('[data-testid="saved-filter-pill-东京重点店"]', { timeout: 6000 });
    // Clear search so all rows show again
    await page.fill('input[placeholder*="搜索窗口名称"]', '');
    await page.waitForTimeout(300);
    report.checks.savedFilter = '东京重点店';

    // 4. COMMERCIAL RIGHT-CLICK CONTEXT MENU (VIEWPORT BOUNDS CHECK)
    console.log('4/7 Testing right-click context menu positioning & keyboard Esc...');
    const row1 = page.locator('tr[data-row-key="1"]').first();
    await row1.click({ button: 'right' });
    await page.waitForSelector('[data-testid="row-context-menu"]', { timeout: 5000 });
    await page.waitForTimeout(200);
    const ctxBounds = await page.evaluate(() => {
      const el = document.querySelector('[data-testid="row-context-menu"]');
      if (!el) return null;
      const r = el.getBoundingClientRect();
      return {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
        vw: window.innerWidth,
        vh: window.innerHeight,
      };
    });
    if (
      !ctxBounds ||
      ctxBounds.left < 0 ||
      ctxBounds.top < 0 ||
      ctxBounds.right > ctxBounds.vw ||
      ctxBounds.bottom > ctxBounds.vh
    ) {
      throw new Error(`Context menu clipped outside viewport: ${JSON.stringify(ctxBounds)}`);
    }
    const shotCtxLight = path.join(OUT_DIR, '04-context-menu-light.png');
    await page.screenshot({ path: shotCtxLight });
    report.screenshots.push(shotCtxLight);
    await page.keyboard.press('Escape');
    await page.waitForSelector('[data-testid="row-context-menu"]', { state: 'detached', timeout: 4000 });
    report.checks.contextMenu = ctxBounds;

    // 5. MULTI-SELECT FLOATING FROSTED BULK BAR + BATCH EDIT
    console.log('5/7 Testing floating frosted bulk bar & batch project/tag edit...');
    await page.locator('[data-testid="row-checkbox-1"]').click();
    await page.locator('[data-testid="row-checkbox-2"]').click();
    await page.waitForSelector('[data-testid="bulk-action-bar"]', { timeout: 5000 });
    await page.waitForTimeout(250);
    // Assert zero bounding-box overlap between bulk bar and table pagination!
    const bulkOverlapLight = await page.evaluate(() => {
      const bulk = document.querySelector('[data-testid="bulk-action-bar"]')?.getBoundingClientRect();
      const pag = document.querySelector('[data-testid="windows-table"]')?.parentElement?.nextElementSibling?.getBoundingClientRect();
      if (!bulk || !pag) return { ok: true, bulk, pag };
      const overlap =
        bulk.left < pag.right && bulk.right > pag.left && bulk.top < pag.bottom && bulk.bottom > pag.top;
      return { ok: !overlap, gapY: Math.round(pag.top - bulk.bottom), bulkBottom: Math.round(bulk.bottom), pagTop: Math.round(pag.top) };
    });
    if (!bulkOverlapLight.ok) {
      throw new Error(`Bulk bar overlaps pagination in light mode: ${JSON.stringify(bulkOverlapLight)}`);
    }
    report.checks.bulkBarNoOverlapLight = bulkOverlapLight;
    const shotBulkLight = path.join(OUT_DIR, '05-bulk-bar-light.png');
    await page.screenshot({ path: shotBulkLight });
    report.screenshots.push(shotBulkLight);

    await page.click('[data-testid="bulk-edit-btn"]');
    await page.waitForSelector('[data-testid="batch-project-select"]', { timeout: 5000 });
    await page.click('[data-testid="batch-project-select"]');
    await page.waitForTimeout(200);
    await page.locator('[role="option"]', { hasText: '日本电商组' }).first().click();
    await page.locator('[data-testid="batch-tags-select"] input').fill('Batch22');
    await page.locator('[data-testid="batch-tags-select"] input').press('Enter');
    await page.waitForTimeout(150);
    await page.locator('[data-testid="batch-edit-modal"] button', { hasText: '应用修改' }).click();
    await page.waitForTimeout(550);

    const domAfterBatch = await page.evaluate(() => document.body.innerText);
    if (!domAfterBatch.includes('日本电商组') || !domAfterBatch.includes('Batch22')) {
      throw new Error('Batch edit did not apply project 日本电商组 and tag Batch22');
    }
    // Assert zero clipped tag pills in Tags column!
    const tagClipCheck = await page.evaluate(() => {
      const cell = document.querySelector('[data-testid="inline-tags-cell-1"]');
      if (!cell) return { ok: false, reason: 'missing cell' };
      const cr = cell.getBoundingClientRect();
      const pills = [...cell.querySelectorAll('[data-testid="inline-tag-pill"]')];
      const clipped = pills
        .map((p) => ({ text: p.textContent, right: Math.round(p.getBoundingClientRect().right), cellRight: Math.round(cr.right) }))
        .filter((x) => x.right > x.cellRight + 1);
      return { ok: clipped.length === 0, pillCount: pills.length, clipped };
    });
    if (!tagClipCheck.ok) {
      throw new Error(`Tag pill clipped inside Tags column: ${JSON.stringify(tagClipCheck)}`);
    }
    report.checks.tagPillsNoClip = tagClipCheck;
    // Clear selection
    await page.locator('[data-testid="bulk-action-bar"] button', { hasText: '取消' }).click();
    await page.waitForTimeout(250);
    report.checks.bulkEdit = { project: '日本电商组', tag: 'Batch22' };

    // 6. REAL FINGERPRINT-CHROMIUM 148 LAUNCH + LIVE WAVE + `+` HOT-SWAP POPOVER + LIVE TABS DRAWER
    console.log('6/7 Launching REAL Fingerprint-Chromium 148 + live wave + quick swap popover + live CDP tabs...');
    await page.click('[data-testid="open-profile-btn-1"]');
    let sessProfile1 = null;
    for (let i = 0; i < 40; i++) {
      const b = await tauriInvoke(page, 'get_bootstrap_state');
      sessProfile1 = (b.running || []).find((r) => r.profileId === 1);
      if (sessProfile1?.pid && sessProfile1?.cdpPort) break;
      await new Promise((r) => setTimeout(r, 300));
    }
    if (!sessProfile1?.pid || !sessProfile1?.cdpPort) {
      throw new Error('Profile #1 did not start real Fingerprint-Chromium session');
    }
    report.trackedPids.push(sessProfile1.pid);
    await page.waitForSelector('[data-testid="live-tabs-badge-1"]', { timeout: 10000 });
    await page.waitForTimeout(600);

    // Screenshot 01: Running rainbow wave console (Light)
    const shotWaveLight = path.join(OUT_DIR, '01-running-wave-light.png');
    await page.screenshot({ path: shotWaveLight });
    report.screenshots.push(shotWaveLight);

    // Click `+` quick proxy button to open inline Popover & zero-restart hot-swap!
    await page.click('[data-testid="quick-proxy-btn-1"]');
    await page.waitForSelector('[data-testid="quick-proxy-popover-1"]', { timeout: 5000 });
    await page.fill('[data-testid="quick-swap-input"]', 'http://127.0.0.1:7897');
    await page.waitForTimeout(250);
    const shotQuickSwap = path.join(OUT_DIR, '06-quick-swap-popover-light.png');
    await page.screenshot({ path: shotQuickSwap });
    report.screenshots.push(shotQuickSwap);

    await page.click('[data-testid="quick-swap-apply-btn"]');
    await page.waitForTimeout(550);
    const snapAfterSwap = await tauriInvoke(page, 'get_bridge_snapshot', { profileId: 1 });
    if (!snapAfterSwap || snapAfterSwap.mode !== 'http') {
      throw new Error(`Expected live hot-swap to http mode, got: ${JSON.stringify(snapAfterSwap)}`);
    }
    // Also swap back to direct cleanly via `+` Popover
    await page.click('[data-testid="quick-proxy-btn-1"]');
    await page.waitForSelector('[data-testid="quick-swap-direct-btn"]', { timeout: 5000 });
    await page.click('[data-testid="quick-swap-direct-btn"]');
    await page.waitForTimeout(450);
    const snapDirect = await tauriInvoke(page, 'get_bridge_snapshot', { profileId: 1 });
    if (!snapDirect || snapDirect.mode !== 'direct') {
      throw new Error(`Expected live hot-swap to direct mode, got: ${JSON.stringify(snapDirect)}`);
    }
    report.checks.quickHotSwap = { swappedTo: snapAfterSwap.mode, swappedBackTo: snapDirect.mode };
    console.log('Quick hot-swap popover passed:', JSON.stringify(report.checks.quickHotSwap));

    // Open ProfileDetailDrawer straight to Live Tabs tab & remotely create + close a real Chromium tab!
    await page.click('[data-testid="live-tabs-badge-1"]');
    await page.waitForSelector('[data-testid="drawer-tab-input"]', { timeout: 8000 });
    await page.waitForTimeout(400);
    const initialTabsCount = await page.locator('[data-testid="drawer-tab-item"]').count();
    await page.fill('[data-testid="drawer-tab-input"]', 'https://example.com');
    await page.click('[data-testid="drawer-tab-create-btn"]');
    await page.waitForFunction(
      (prev) => document.querySelectorAll('[data-testid="drawer-tab-item"]').length > prev,
      initialTabsCount,
      { timeout: 10000 }
    );
    await page.waitForTimeout(500);
    // Assert running drawer title is strictly single-line (no orphan wrap)!
    const drawerTitleMetrics = await page.evaluate(() => {
      const el = document.querySelector('[data-testid="drawer-profile-title"]');
      if (!el) return null;
      const r = el.getBoundingClientRect();
      return { height: Math.round(r.height), width: Math.round(r.width), scrollW: el.scrollWidth, clientW: el.clientWidth };
    });
    if (!drawerTitleMetrics || drawerTitleMetrics.height > 30) {
      throw new Error(`Drawer title wrapped onto multiple lines: ${JSON.stringify(drawerTitleMetrics)}`);
    }
    report.checks.drawerTitleSingleLine = drawerTitleMetrics;
    const shotDrawerTabsLight = path.join(OUT_DIR, '07-drawer-live-tabs-light.png');
    await page.screenshot({ path: shotDrawerTabsLight });
    report.screenshots.push(shotDrawerTabsLight);

    // Switch to DARK MODE via Ctrl+Shift+D shortcut while drawer & running window are live!
    await page.keyboard.press('Control+Shift+KeyD');
    await page.waitForFunction(() => document.documentElement.getAttribute('data-theme') === 'dark', null, {
      timeout: 6000,
    });
    await page.waitForTimeout(400);
    const shotDrawerTabsDark = path.join(OUT_DIR, '10-drawer-live-tabs-dark.png');
    await page.screenshot({ path: shotDrawerTabsDark });
    report.screenshots.push(shotDrawerTabsDark);

    // Close the newly created example.com tab remotely!
    const createdTabCloseBtn = page
      .locator('[data-testid="drawer-tab-item"]', { hasText: 'example.com' })
      .first()
      .locator('[data-testid^="drawer-tab-close-"]');
    await createdTabCloseBtn.click();
    await page.waitForFunction(
      (expected) => document.querySelectorAll('[data-testid="drawer-tab-item"]').length <= expected,
      initialTabsCount,
      { timeout: 8000 }
    );
    report.checks.remoteLiveTabs = { initialTabsCount, createdAndClosedExampleCom: true };
    console.log('Remote live CDP tab create & close passed!');

    await page.click('[data-testid="sheet-close"]');
    await page.waitForTimeout(350);

    // Screenshot 02: Running rainbow wave console (Dark)
    const shotWaveDark = path.join(OUT_DIR, '02-running-wave-dark.png');
    await page.screenshot({ path: shotWaveDark });
    report.screenshots.push(shotWaveDark);

    // Dark Mode Context Menu screenshot
    await page.locator('tr[data-row-key="1"]').first().click({ button: 'right' });
    await page.waitForSelector('[data-testid="row-context-menu"]', { timeout: 5000 });
    await page.waitForTimeout(200);
    const shotCtxDark = path.join(OUT_DIR, '08-context-menu-dark.png');
    await page.screenshot({ path: shotCtxDark });
    report.screenshots.push(shotCtxDark);
    await page.keyboard.press('Escape');
    await page.waitForTimeout(200);

    // Dark Mode Bulk Bar screenshot
    await page.locator('[data-testid="row-checkbox-1"]').click();
    await page.locator('[data-testid="row-checkbox-2"]').click();
    await page.waitForSelector('[data-testid="bulk-action-bar"]', { timeout: 5000 });
    await page.waitForTimeout(200);
    const bulkOverlapDark = await page.evaluate(() => {
      const bulk = document.querySelector('[data-testid="bulk-action-bar"]')?.getBoundingClientRect();
      const pag = document.querySelector('[data-testid="windows-table"]')?.parentElement?.nextElementSibling?.getBoundingClientRect();
      if (!bulk || !pag) return { ok: true };
      const overlap =
        bulk.left < pag.right && bulk.right > pag.left && bulk.top < pag.bottom && bulk.bottom > pag.top;
      return { ok: !overlap, gapY: Math.round(pag.top - bulk.bottom) };
    });
    if (!bulkOverlapDark.ok) {
      throw new Error(`Bulk bar overlaps pagination in dark mode: ${JSON.stringify(bulkOverlapDark)}`);
    }
    report.checks.bulkBarNoOverlapDark = bulkOverlapDark;
    const shotBulkDark = path.join(OUT_DIR, '09-bulk-bar-dark.png');
    await page.screenshot({ path: shotBulkDark });
    report.screenshots.push(shotBulkDark);
    await page.locator('[data-testid="bulk-action-bar"] button', { hasText: '取消' }).click();
    await page.waitForTimeout(200);

    // Close running profile #1 cleanly
    await tauriInvoke(page, 'close_profile', { id: 1 });
    await page.waitForTimeout(500);

    // 7. ALL 10 PAGES DARK MODE PIXEL AUDIT (0 OVERFLOW, 0 ERRORS)
    console.log('7/7 Running 10-page Dark Mode visual & overflow audit...');
    const darkNavs = [
      { key: 'windows', file: '11-dark-01-windows.png' },
      { key: 'create', file: '12-dark-02-create.png', clickSelector: '[data-testid="sidebar-create-btn"]' },
      { key: 'projects', file: '13-dark-03-projects.png' },
      { key: 'proxies', file: '14-dark-04-proxies.png' },
      { key: 'accounts', file: '15-dark-05-accounts.png' },
      { key: 'extensions', file: '16-dark-06-extensions.png' },
      { key: 'kernels', file: '17-dark-07-kernels.png' },
      { key: 'api', file: '18-dark-08-api.png' },
      { key: 'data', file: '19-dark-09-data.png' },
      { key: 'settings', file: '20-dark-10-settings.png' },
    ];
    for (const item of darkNavs) {
      await page.click(item.clickSelector || `[data-nav="${item.key}"]`);
      if (item.key === 'create') {
        await page.waitForSelector('[data-testid="quick-create-advanced-link"]', { timeout: 5000 });
        await page.click('[data-testid="quick-create-advanced-link"]');
      }
      await page.waitForTimeout(450);
      const metrics = await assertNoOverflow(page, `dark-${item.key}`);
      const shotPath = path.join(OUT_DIR, item.file);
      await page.screenshot({ path: shotPath });
      report.screenshots.push(shotPath);
      report.darkPages.push({ page: item.key, ...metrics });
    }

    // Verify no proxy secret leaked into ProxiesPage DOM!
    const domCheckSecret = await page.evaluate(() => document.body.innerText);
    if (domCheckSecret.includes('s3cr3t22')) {
      throw new Error('SECURITY VIOLATION: Plaintext proxy secret leaked into DOM!');
    }

    // ================= SESSION 2 (RESTART PERSISTENCE CHECK) =================
    console.log('Stopping Session 1 and restarting LumaBrowse.exe to verify columnWidths + savedFilters + dark mode persistence...');
    await stopManager(sess1.proc, sess1.browser);
    sess1 = null;

    sess2 = await launchManager(exePath, dataDir, report.trackedPids);
    const page2 = sess2.page;
    page2.on('console', (m) => {
      if (m.type() === 'error') report.consoleErrors.push(m.text());
    });
    page2.on('pageerror', (e) => report.pageErrors.push(String(e)));

    await page2.waitForSelector('th[data-col-key="name"]', { timeout: 15000 });
    await page2.waitForTimeout(450);
    const restartedBox = await page2.locator('th[data-col-key="name"]').first().boundingBox();
    const restartedTheme = await page2.evaluate(() => document.documentElement.getAttribute('data-theme'));
    const hasSavedFilterPill = await page2.locator('[data-testid="saved-filter-pill-东京重点店"]').isVisible();
    const restartedText = await page2.evaluate(() => document.body.innerText);

    if (!restartedBox || Math.abs(restartedBox.width - report.checks.columnResize.afterW) > 6) {
      throw new Error(
        `Column width did NOT persist after restart! expected ~${report.checks.columnResize.afterW}, got ${restartedBox?.width}`
      );
    }
    if (restartedTheme !== 'dark') {
      throw new Error(`Dark theme did NOT persist after restart! got ${restartedTheme}`);
    }
    if (!hasSavedFilterPill) {
      throw new Error('Saved filter pill 东京重点店 did NOT persist after restart!');
    }
    if (!restartedText.includes('东京旗舰主店') || !restartedText.includes('VIP22') || !restartedText.includes('Batch22')) {
      throw new Error('Inline edits or batch tags did NOT persist after restart!');
    }

    report.checks.restartPersistence = {
      restoredNameColWidth: Math.round(restartedBox.width),
      restoredTheme: restartedTheme,
      restoredSavedFilter: hasSavedFilterPill,
    };
    console.log('Restart persistence passed:', JSON.stringify(report.checks.restartPersistence));
  } finally {
    if (sess1) await stopManager(sess1.proc, sess1.browser);
    if (sess2) await stopManager(sess2.proc, sess2.browser);
    const fg = await watcher.stopAndCount(report.trackedPids);
    report.foregroundActivations = fg;
    console.log(`Observed foreground activations (all tracked PIDs): ${fg.count}`, fg.matches);
    try {
      fs.rmSync(dataDir, { recursive: true, force: true });
    } catch {
      // ignore
    }
    report.finishedAt = new Date().toISOString();
    fs.writeFileSync(path.join(OUT_DIR, 'report.json'), JSON.stringify(report, null, 2), 'utf8');
  }

  if (report.foregroundActivations.count !== 0) {
    throw new Error(`Foreground activation violation: ${JSON.stringify(report.foregroundActivations)}`);
  }
  if (report.consoleErrors.length > 0 || report.pageErrors.length > 0) {
    throw new Error(
      `Runtime errors detected! console=${JSON.stringify(report.consoleErrors)} page=${JSON.stringify(report.pageErrors)}`
    );
  }
  console.log(`ALL_V22_E2E_PASSED screenshots=${report.screenshots.length}`);
}

main().catch((err) => {
  console.error('V22_E2E_FAILED:', err);
  process.exit(1);
});
