import assert from 'node:assert/strict';
import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { chromium } from 'playwright';

const ROOT = path.resolve(import.meta.dirname, '..');
const OUT_DIR = path.join(process.env.LUMA_QA_ROOT || path.join(ROOT,'artifacts'), 'v3.4.0-qa');
fs.mkdirSync(OUT_DIR, { recursive: true });

function parseArgs() {
  const args = process.argv.slice(2);
  let exePath = path.join(os.tmpdir(), 'LumaBrowse-v340-qa', 'LumaBrowse.exe');
  let peerExePath = path.join(
    ROOT,
    'src-tauri',
    'target',
    'release',
    'examples',
    'mock_phone_peer.exe'
  );
  for (let i = 0; i < args.length; i++) {
    if (args[i] === '--exe' && args[i + 1]) exePath = args[++i];
    if (args[i] === '--peer-exe' && args[i + 1]) peerExePath = args[++i];
  }
  return { exePath, peerExePath };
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

function sha256Buf(buf) {
  return crypto.createHash('sha256').update(buf).digest('hex');
}

const password = crypto.randomUUID(),
  passphrase = crypto.randomUUID();
async function webdav() {
  const objects = new Map();
  const server = http.createServer(async (req, res) => {
    if (
      req.headers.authorization !==
      'Basic ' + Buffer.from('desktop:' + password).toString('base64')
    ) {
      res.writeHead(401).end();
      return;
    }
    const chunks = [];
    for await (const chunk of req) chunks.push(chunk);
    if (req.method === 'PUT') {
      objects.set(req.url, Buffer.concat(chunks));
      res.writeHead(201).end();
    } else if (req.method === 'GET' && objects.has(req.url)) res.end(objects.get(req.url));
    else if (req.method === 'MKCOL') res.writeHead(201).end();
    else if (req.method === 'PROPFIND') res.writeHead(207).end();
    else res.writeHead(404).end();
  });
  await new Promise((resolve, reject) =>
    server.once('error', reject).listen(0, '127.0.0.1', resolve)
  );
  return {
    objects,
    url: 'http://127.0.0.1:' + server.address().port,
    close: () => new Promise((resolve) => server.close(resolve)),
  };
}

async function waitForHttp(url, timeoutMs = 30000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const res = await fetch(url);
      if (res.ok) return await res.json();
    } catch {
      // retry
    }
    await new Promise((r) => setTimeout(r, 180));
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

function startForegroundWatcher() {
  const watchScript = path.join(ROOT, 'tests', 'Watch-Foreground.ps1');
  const proc = spawn(
    'powershell.exe',
    ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', watchScript],
    { stdio: ['pipe', 'pipe', 'pipe'], windowsHide: true }
  );
  let output = '', stderr = '', failure;
  // Register before "ready". A hook can exit at any time, even while the test
  // is running. Only "close" guarantees the last stdout events have arrived.
  const closed = new Promise(resolve => proc.once('close', (code, signal) => resolve({ code, signal })));
  proc.stderr.setEncoding('utf8').on('data', chunk => { stderr += chunk; });
  function deadline(promise, stage, ms) {
    let timer;
    const timeout = new Promise((_, reject) => {
      timer = setTimeout(() => {
        proc.kill();
        reject(new Error('Foreground watcher timeout at ' + stage));
      }, ms);
    });
    return Promise.race([promise, timeout]).finally(() => clearTimeout(timer));
  }
  const ready = deadline(new Promise((resolve, reject) => {
    for (const stream of [proc, proc.stdout, proc.stderr, proc.stdin]) {
      stream.on('error', err => {
        failure ??= err;
        reject(err);
        if (!proc.killed && proc.pid) proc.kill();
      });
    }
    proc.stdout.setEncoding('utf8').on('data', chunk => {
      output += chunk;
      if (/^ready\r?\n/.test(output)) resolve();
    });
    closed.then(() => reject(failure ?? new Error('Foreground watcher failed to start: ' + stderr)));
  }), 'startup', 10000);
  return {
    ready,
    async stopAndCount(trackedPids) {
      await ready;
      if (proc.exitCode !== null || proc.signalCode !== null) {
        throw failure ?? new Error('Foreground watcher exited before stop: ' + stderr);
      }
      proc.stdin.end('stop\n');
      const { code, signal } = await deadline(closed, 'shutdown', 5000);
      if (failure) throw failure;
      assert.equal(code, 0, 'Foreground watcher failed (' + (signal ?? code) + '): ' + stderr);
      const lines = output.trimEnd().split(/\r?\n/);
      assert.equal(lines.shift(), 'ready');
      assert.equal(lines.pop(), 'stopped', 'Incomplete foreground event stream');
      const pidSet = new Set([...trackedPids].filter(Boolean).map(String));
      const matches = [];
      for (const line of lines) {
        assert.match(line, /^\d+ \d+$/, 'Malformed foreground event');
        const [pid, owner] = line.split(' ');
        if (pidSet.has(pid) || pidSet.has(owner)) matches.push(line);
      }
      return { count: matches.length, matches };
    },
  };
}

async function invoke(page, cmd, args = {}) {
  return page.evaluate(({ c, a }) => window.__TAURI_INTERNALS__.invoke(c, a), { c: cmd, a: args });
}

const USER_HOME_NORM = os.homedir().replace(/\\/g, '/').toLowerCase();
const USER_NAME_LOW = os.userInfo().username.toLowerCase();

async function assertCleanLayout(page, label, report) {
  const audit = await page.evaluate(
    ({ homeNorm, userLow }) => {
      const antNodes = document.querySelectorAll('[class*="ant-"]').length;
      const htmlOverflow =
        document.documentElement.scrollWidth > document.documentElement.clientWidth + 1;
      const bodyTextNorm = (document.body?.innerText || '').replace(/\\/g, '/').toLowerCase();
      const leaksPersonalPath =
        (homeNorm.length > 3 && bodyTextNorm.includes(homeNorm)) ||
        (userLow.length > 1 && bodyTextNorm.includes(`/users/${userLow}`));
      return {
        antNodes,
        htmlOverflow,
        scrollWidth: document.documentElement.scrollWidth,
        clientWidth: document.documentElement.clientWidth,
        leaksPersonalPath,
      };
    },
    { homeNorm: USER_HOME_NORM, userLow: USER_NAME_LOW }
  );
  report.layoutAudits[label] = audit;
  if (audit.antNodes !== 0) {
    throw new Error(`Found ${audit.antNodes} .ant-* nodes on ${label}`);
  }
  if (audit.htmlOverflow) {
    throw new Error(
      `Horizontal overflow on ${label}: scrollWidth=${audit.scrollWidth} > clientWidth=${audit.clientWidth}`
    );
  }
  if (audit.leaksPersonalPath) {
    throw new Error(`Personal user home path leaked into visible DOM on ${label}!`);
  }
}

async function dismissToasts(page) {
  await page
    .evaluate(() => {
      document
        .querySelectorAll('[data-testid="toast-close"], button[aria-label="关闭通知"]')
        .forEach((el) => el.click());
    })
    .catch(() => {});
  await page.waitForTimeout(180);
}

async function setAppearance(page, theme, reduceTransparency = false) {
  await page.click('[data-testid="topbar-appearance-btn"]');
  await page.waitForSelector('[data-testid="appearance-popover"]', { timeout: 5000 });
  await page.click(`[data-testid="theme-opt-${theme}"]`);
  await page.waitForTimeout(140);
  const switchEl = page.locator('[data-testid="toggle-reduce-transparency"]');
  const checkedAttr =
    (await switchEl.getAttribute('aria-checked')) || (await switchEl.getAttribute('data-checked'));
  const isCurrentlyReduced = checkedAttr === 'true' || checkedAttr === '';
  if (isCurrentlyReduced !== reduceTransparency) {
    await switchEl.click();
    await page.waitForTimeout(140);
  }
  await page.keyboard.press('Escape');
  await page.waitForTimeout(220);
  await page.evaluate(() => {
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
  });
  await page.mouse.move(10, 10);
  await page.waitForTimeout(160);
}

async function main() {
  const { exePath, peerExePath } = parseArgs();
  if (!fs.existsSync(exePath)) throw new Error(`Executable not found: ${exePath}`);
  if (!fs.existsSync(peerExePath)) {
    throw new Error(`Loopback peer helper not found: ${peerExePath}`);
  }

  const watcher = startForegroundWatcher();
  await watcher.ready;

  const trackedPids = new Set();
  const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-v340-qa-'));
  const fixtureServer = await webdav();
  const cdpPort = await getFreePort();

  const report = {
    version: '3.4.0',
    executable: path.basename(exePath),
    timestamp: new Date().toISOString(),
    checks: {},
    layoutAudits: {},
    screenshots: [],
    consoleErrors: [],
    pageErrors: [],
    foregroundActivations: 0,
    passed: false,
  };

  let child = null;
  let peerProc = null;
  let browser = null;
  let page = null;

  const snap = async (filename) => {
    await dismissToasts(page);
    await page.evaluate(() => {
      if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
    });
    await page.mouse.move(8, 8);
    await page.waitForTimeout(220);
    const out = path.join(OUT_DIR, filename);
    await page.screenshot({ path: out });
    assert.equal(fs.readFileSync(out).readUInt32BE(16), 1440);
    assert.equal(fs.readFileSync(out).readUInt32BE(20), 900);
    report.screenshots.push(filename);
    console.log(`[Screenshot] ${filename}`);
  };

  try {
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

    page.on('console', (m) => {
      if (m.type() === 'error') report.consoleErrors.push(m.text());
    });
    page.on('pageerror', (e) => report.pageErrors.push(String(e)));

    await waitForCondition(
      () =>
        page.evaluate(() =>
          Boolean(
            window.__TAURI_INTERNALS__ && document.querySelector('[data-testid="luma-shell"]')
          )
        ),
      20000,
      150,
      'luma-shell ready'
    );
    await page.waitForTimeout(450);

    // Verify v3.4.0 version & seed clean generic synced profile
    const boot0 = await invoke(page, 'get_bootstrap_state');
    if (boot0.version !== JSON.parse(fs.readFileSync(path.join(ROOT, 'package.json'), 'utf8')).version) {
      throw new Error(`Expected package version, got ${boot0.version}`);
    }

    report.version = boot0.version;
    const fpJp = await invoke(page, 'generate_fingerprint', {
      os: 'windows',
      current: null,
      scope: 'all',
      alignKernelMajor: '148',
    });
    fpJp.timezone = 'Asia/Tokyo';
    const [p1Id] = await invoke(page, 'save_profile', {
      id: 0,
      count: 1,
      config: {
        ...boot0.prefs.quick,
        name: '日本主力店铺 · 01',
        group: '跨境运营',
        note: 'Phase 3 工作台大互通主力环境',
        tags: ['JP', '互通'],
        proxy: '',
        bridgeAlways: true,
        fingerprint: fpJp,
      },
    });
    const p1View = await invoke(page, 'sync_set_profile_enabled', {
      profileId: p1Id,
      enabled: true,
    });
    const p1SyncUuid = p1View.syncUuid;
    if (!p1SyncUuid) throw new Error('Profile p1 missing syncUuid');

    // Open Workbench first so default 5-widget board initializes & persists cleanly,
    // verify default board does NOT force-inject phone-link for unpaired users,
    // then open Widget Library Drawer to capture 03-workbench-library-phone-link.png and add phone-link!
    await page.click('[data-testid="space-workbench-btn"]');
    await page.waitForSelector('[data-testid="workbench-canvas-page"]', { timeout: 10000 });
    await page.waitForTimeout(350);

    const defaultPhoneLinkCount = await page.locator('[data-testid="widget-phone-link"]').count();
    if (defaultPhoneLinkCount !== 0) {
      throw new Error('Default unpaired workbench board should NOT pre-add phone-link widget');
    }

    // Open Widget Library Drawer -> verify phone-link catalog entry -> capture 03-workbench-library-phone-link.png
    await page.click('[data-testid="wb-add-widget-btn"]');
    await page.waitForSelector('[data-testid="widget-catalog-phone-link"]', { timeout: 8000 });
    await page.waitForTimeout(240);
    await assertCleanLayout(page, 'workbench-library-drawer-1440', report);

    // Add optional phone-link widget to the Bento canvas via UI button!
    await page.click('[data-testid="add-widget-btn-phone-link"]');
    await page.keyboard.press('Escape');
    await page.waitForSelector('[data-testid="widget-phone-link"]', { timeout: 8000 });
    await page.waitForTimeout(380); // let debounced layout persist to backend

    // Navigate to PhoneSyncPage and start real QR pairing session
    await page.click('[data-testid="space-browser-btn"]');
    await page.click('[data-nav="phone-sync"]');
    await page.waitForSelector('[data-testid="phone-sync-hero"]', { timeout: 10000 });

    await waitForCondition(
      async () => {
        const st = await invoke(page, 'sync_get_status');
        return st?.running && st?.nodeId ? st : null;
      },
      15000,
      200,
      'desktop Iroh SyncNode running'
    );

    await page.click('[data-testid="sync-start-pair-btn"]');
    await page.waitForSelector('[data-testid="sync-qr-panel"]', { timeout: 10000 });
    const pairingStatus = await invoke(page, 'sync_get_status');
    const pairingUri = pairingStatus?.activePairing?.uri || '';
    if (!pairingUri.startsWith('lumapocket://pair/v2?')) {
      throw new Error(`Invalid pairing URI: ${pairingUri}`);
    }

    const test = (id) => page.getByTestId(id);
    const click = (name) =>
      test('cloud-sync-card').getByRole('button', { name, exact: true }).click();
    const scroll = async (id) => {
      await test(id).evaluate((el) => el.scrollIntoView({ block: 'start' }));
      await page.waitForTimeout(250);
    };
    async function audit(label, widget = false) {
      for (const width of [1380, 1440]) {
        await page.setViewportSize({ width, height: 900 });
        await page.waitForTimeout(240);
        await assertCleanLayout(page, label + '-' + width, report);
        const measurements = await page.evaluate((widget) => {
          const nodes = widget
            ? ['widget-phone-link']
            : ['sync-companion-strip', 'sync-companions', 'cloud-sync-card'];
          const clipped = [];
          for (const key of nodes) {
            const el = document.querySelector('[data-testid="' + key + '"]');
            if (!el) throw Error('Missing ' + key);
            for (const n of [el, ...el.querySelectorAll('div,section,article,button,span,label')]) {
              if (n.clientWidth > 0 && n.scrollWidth > n.clientWidth + 1)
                clipped.push(key + ' ' + n.tagName + ' ' + n.scrollWidth + '/' + n.clientWidth);
            }
            if (widget && el.scrollHeight > el.clientHeight + 1)
              clipped.push('widget height ' + el.scrollHeight + '/' + el.clientHeight);
          }
          const primary = [...document.querySelectorAll('button.bg-cta')].filter((n) => {
            const r = n.getBoundingClientRect();
            return r.width > 0 && r.bottom > 0 && r.top < innerHeight;
          }).length;
          return { clipped, primary };
        }, widget);
        Object.assign(report.layoutAudits[label + '-' + width], measurements);
        assert.deepEqual(measurements.clipped, []);
        assert.ok(measurements.primary <= 1);
      }
    }

    let ready = false;
    peerProc = spawn(
      peerExePath,
      ['--uri', pairingUri, '--name', 'PocketChat · Android', '--sync-uuid', p1SyncUuid],
      {
        windowsHide: true,
        stdio: ['ignore', 'pipe', 'pipe'],
        env: { ...process.env, LUMA_TEST_BACKGROUND: '1' },
      }
    );
    trackedPids.add(peerProc.pid);
    peerProc.stdout.on('data', (chunk) => {
      if (chunk.toString().includes('PHASE3_READY')) ready = true;
    });
    peerProc.stderr.on('data', () => {});
    await test('pair-confirm-approve-btn').click({ timeout: 20000 });
    await waitForCondition(() => ready || peerProc.exitCode !== null, 45000, 200, 'Iroh peer');
    assert.ok(ready, 'Phase 3 peer did not finish its RPC checks');
    const state = await invoke(page, 'get_bootstrap_state');
    for (const s of state.running || []) if (s.pid) trackedPids.add(s.pid);
    const status = await invoke(page, 'sync_get_companion_status');
    assert.equal(status.apollo.httpsPort, 47984);
    for (const action of ['status', 'open_profile', 'hot_swap_proxy', 'arrange_windows']) {
      assert.ok(
        status.recentRemoteControls.some((e) => e.action === action),
        action
      );
    }
    await test('remote-activity').filter({ hasText: '网格排布窗口' }).waitFor({ timeout: 8000 });
    report.checks.iroh = { apollo: true, maskedProxy: true, hotSwap: true, grid: true };
    await invoke(page, 'close_all_profiles');
    await test('apollo-card').waitFor();
    await test('scrcpy-card').waitFor();
    assert.equal(
      await test('sync-companion-strip').getByText('已就绪', { exact: true }).count(),
      8
    );
    report.checks.ready = 8;
    await test('phone-sync-scroll').evaluate((e) => {
      e.scrollTop = e.scrollHeight;
    });
    await audit('companions');
    await snap('01-phone-sync-phase3-companions-light.png');

    await scroll('cloud-sync-card');
    await click('S3 / R2');
    await test('cloud-bucket').waitFor();
    await click('WebDAV');
    await test('cloud-enabled').click();
    await test('cloud-endpoint').fill(fixtureServer.url);
    await test('cloud-username').fill('desktop');
    await test('cloud-password').fill(password);
    await test('cloud-passphrase').fill(passphrase);
    await click('保存配置');
    await test('cloud-sync-card').getByText('配置已保存').waitFor({ timeout: 6000 });
    const raw = fs.readFileSync(path.join(dataDir, 'cloud_sync_config.json'), 'utf8');
    const stored = JSON.parse(raw);
    assert.ok(
      stored.password_enc.startsWith('dpapi:v1:') && stored.passphrase_enc.startsWith('dpapi:v1:')
    );
    const view = JSON.stringify(await invoke(page, 'cloud_sync_get_config'));
    assert.ok(!view.includes('dpapi:'));
    const dom = await page.evaluate(
      () =>
        document.body.outerHTML +
        Array.from(document.querySelectorAll('input'), (n) => n.value).join(' ')
    );
    for (const token of [password, passphrase])
      assert.ok(![view, raw, dom].some((s) => s.includes(token)), 'secret exposure');
    await click('测试连接');
    await test('cloud-sync-card').getByText('连接成功').waitFor({ timeout: 12000 });
    await click('立即加密上传');
    await test('cloud-last').waitFor({ timeout: 45000 });
    const manifestText = fixtureServer.objects.get('/lumapocket-sync/manifest.json').toString();
    const manifest = JSON.parse(manifestText);
    assert.equal(manifest.schema, 'lumapocket.cloud.v2');
    assert.match(manifest.generation, /^[0-9]{10,16}-[0-9a-f]{8}$/);
    assert.equal(manifest.snapshotPath, 'snapshots/' + manifest.generation + '.lpenv');
    const file = fixtureServer.objects.get('/lumapocket-sync/' + manifest.snapshotPath);
    assert.equal(manifest.sha256, sha256Buf(file));
    assert.equal(fixtureServer.objects.get('/lumapocket-sync/' + manifest.manifestPath).toString(), manifestText);
    assert.equal(manifest.format, 'age-v1');
    assert.equal(manifest.snapshotSha256, sha256Buf(file));
    assert.equal(manifest.sizeBytes, file.length);
    assert.ok(file.subarray(0, 30).toString().startsWith('age-encryption.org/v1'));
    for (const token of ['日本主力', 'http', password, passphrase])
      assert.ok(!manifestText.includes(token));
    await click('预览并从云端恢复');
    await test('cloud-diff').waitFor({ timeout: 45000 });
    assert.ok((await test('cloud-diff').innerText()).includes('日本主力'));
    const check = test('cloud-diff').locator('input').first();
    await check.uncheck();
    await check.check();
    await test('phone-sync-scroll').evaluate((e) => {
      e.scrollTop = e.scrollHeight;
    });
    await audit('diff');
    await snap('02-phone-sync-cloud-sync-diff-light.png');
    await click('确认恢复');
    await test('cloud-sync-card').getByText('恢复完成').waitFor({ timeout: 45000 });
    report.checks.cloud = {
      dpapi: true,
      connection: true,
      sha256: true,
      age: true,
      preview: true,
      restore: true,
      size: file.length,
    };
    for (const [theme, index] of [
      ['dark', '03'],
      ['warm', '04'],
    ]) {
      await setAppearance(page, theme);
      await test('phone-sync-scroll').evaluate((e) => {
        e.scrollTop = e.scrollHeight;
      });
      await assertCleanLayout(page, theme, report);
      await snap(index + '-phone-sync-phase3-' + theme + '.png');
    }
    await setAppearance(page, 'light', true);
    await audit('solid');
    await setAppearance(page, 'light');
    const board = async () => {
      await test('space-workbench-btn').click();
      await test('widget-phone-link').waitFor();
      await test('phone-cloud').scrollIntoViewIfNeeded();
      await page.waitForTimeout(450);
    };
    await board();
    await audit('bento', true);
    await snap('05-workbench-phone-link-phase3-light.png');
    await setAppearance(page, 'dark');
    await snap('06-workbench-phone-link-phase3-dark.png');
    for (const [shortcut, target] of [
      ['phone-scrcpy', 'scrcpy-card'],
      ['phone-cloud', 'cloud-sync-card'],
    ]) {
      if (shortcut === 'phone-cloud') await board();
      await test(shortcut).click();
      await waitForCondition(
        async () =>
          test(target).evaluate((el) => {
            const r = el.getBoundingClientRect();
            return r.y >= 0 && r.bottom <= innerHeight + 1;
          }),
        7000,
        120,
        target
      );
    }
    report.checks.shortcuts = true;
    assert.equal(report.screenshots.length, 6);

    if (report.consoleErrors.length > 0 || report.pageErrors.length > 0) {
      throw new Error(
        `Runtime errors detected: console=${JSON.stringify(report.consoleErrors)} page=${JSON.stringify(report.pageErrors)}`
      );
    }

    report.passed = true;
  } finally {
    if (peerProc && peerProc.exitCode === null) peerProc.kill();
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
    await fixtureServer.close().catch(() => {});
    const fg = await watcher.stopAndCount(trackedPids);
    report.passed &&= fg.count === 0;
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
    throw new Error(`Foreground activation violation: ${report.foregroundActivations}`);
  }
  if (!report.passed) {
    throw new Error('LumaBrowse v3.4.0 Phase 3 E2E suite failed');
  }
  console.log(
    'ALL LumaBrowse v3.4.0 PHASE 3 COMPANIONS AND CLOUD E2E + 6-SCREENSHOT CHECKS PASSED (0 errors, 0 foreground activations)!'
  );
}

export { getFreePort, waitForHttp, waitForCondition, startForegroundWatcher, invoke, assertCleanLayout, dismissToasts, setAppearance };
if(path.resolve(process.argv[1])===import.meta.filename) main().catch((err) => {
  console.error('FAIL:', err);
  process.exit(1);
});
