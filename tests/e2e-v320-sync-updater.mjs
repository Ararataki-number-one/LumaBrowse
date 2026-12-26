/**
 * LumaBrowse v3.2.0 (LumaPocket Sync v2.0 Phase 1 + Portable Auto-Updater) Real-App E2E & Multi-Theme Visual QA Suite
 *
 * Strictly executes in background mode (LUMA_TEST_BACKGROUND=1 + Watch-Foreground.ps1)
 * enforcing Observed foreground activations: 0, zero .ant-* nodes, zero horizontal overflow
 * at 1380px & 1440px, zero personal home path leaks, and 0 console/page errors.
 *
 * Captures 9 clean 1440x900 screenshots into artifacts/v3.2.0-qa/ + artifacts/v3.2.0-qa/report.json.
 */

import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { chromium } from 'playwright';

const ROOT = path.resolve(import.meta.dirname, '..');
const OUT_DIR = path.join(process.env.LUMA_QA_ROOT || path.join(ROOT,'artifacts'), 'v3.2.0-qa');
fs.mkdirSync(OUT_DIR, { recursive: true });

function parseArgs() {
  const args = process.argv.slice(2);
  let exePath = path.join(os.tmpdir(), 'LumaBrowse-v320-qa', 'LumaBrowse.exe');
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

// Pure Node.js IEEE 802.3 CRC32 + STORE ZIP builder (zero external deps, 100% Rust `zip` compatible)
const CRC_TABLE = (() => {
  const t = new Uint32Array(256);
  for (let i = 0; i < 256; i++) {
    let c = i;
    for (let k = 0; k < 8; k++) {
      c = (c & 1) !== 0 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    }
    t[i] = c >>> 0;
  }
  return t;
})();

function crc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i++) {
    c = CRC_TABLE[(c ^ buf[i]) & 0xff] ^ (c >>> 8);
  }
  return (c ^ 0xffffffff) >>> 0;
}

function buildStoreZip(entries) {
  const localParts = [];
  const cdParts = [];
  let offset = 0;

  for (const { name, data } of entries) {
    const nameBuf = Buffer.from(name, 'utf8');
    const dataBuf = Buffer.isBuffer(data) ? data : Buffer.from(data, 'utf8');
    const crc = crc32(dataBuf);

    const lfh = Buffer.alloc(30);
    lfh.writeUInt32LE(0x04034b50, 0);
    lfh.writeUInt16LE(20, 4);
    lfh.writeUInt16LE(0x0800, 6);
    lfh.writeUInt16LE(0, 8); // STORE
    lfh.writeUInt16LE(0, 10);
    lfh.writeUInt16LE(0, 12);
    lfh.writeUInt32LE(crc, 14);
    lfh.writeUInt32LE(dataBuf.length, 18);
    lfh.writeUInt32LE(dataBuf.length, 22);
    lfh.writeUInt16LE(nameBuf.length, 26);
    lfh.writeUInt16LE(0, 28);

    const cdh = Buffer.alloc(46);
    cdh.writeUInt32LE(0x02014b50, 0);
    cdh.writeUInt16LE(20, 4);
    cdh.writeUInt16LE(20, 6);
    cdh.writeUInt16LE(0x0800, 8);
    cdh.writeUInt16LE(0, 10);
    cdh.writeUInt16LE(0, 12);
    cdh.writeUInt16LE(0, 14);
    cdh.writeUInt32LE(crc, 16);
    cdh.writeUInt32LE(dataBuf.length, 20);
    cdh.writeUInt32LE(dataBuf.length, 24);
    cdh.writeUInt16LE(nameBuf.length, 28);
    cdh.writeUInt16LE(0, 30);
    cdh.writeUInt16LE(0, 32);
    cdh.writeUInt16LE(0, 34);
    cdh.writeUInt16LE(0, 36);
    cdh.writeUInt32LE(0, 38);
    cdh.writeUInt32LE(offset, 42);

    localParts.push(lfh, nameBuf, dataBuf);
    cdParts.push(cdh, nameBuf);
    offset += lfh.length + nameBuf.length + dataBuf.length;
  }

  const cdBuf = Buffer.concat(cdParts);
  const eocd = Buffer.alloc(22);
  eocd.writeUInt32LE(0x06054b50, 0);
  eocd.writeUInt16LE(0, 4);
  eocd.writeUInt16LE(0, 6);
  eocd.writeUInt16LE(entries.length, 8);
  eocd.writeUInt16LE(entries.length, 10);
  eocd.writeUInt32LE(cdBuf.length, 12);
  eocd.writeUInt32LE(offset, 16);
  eocd.writeUInt16LE(0, 20);

  return Buffer.concat([...localParts, cdBuf, eocd]);
}

function sha256Hex(buf) {
  return crypto.createHash('sha256').update(buf).digest('hex');
}

function startMockUpdateServer() {
  const version = '3.9.0-preview';
  const folder = `LumaBrowse-v${version}-Windows-x64`;
  const exeBuf = Buffer.alloc(192 * 1024, 0x5a);
  exeBuf.write('MZ-LUMABROWSE-V390-PREVIEW-QA', 0, 'utf8');
  const ctlBuf = Buffer.alloc(48 * 1024, 0x4c);
  ctlBuf.write('MZ-LUMACTL-V390-PREVIEW-QA', 0, 'utf8');
  const wvBuf = Buffer.alloc(32 * 1024, 0x57);
  wvBuf.write('MZ-WEBVIEW2LOADER-V390-PREVIEW-QA', 0, 'utf8');
  const licBuf = Buffer.from('MIT License - LumaBrowse Portable\n', 'utf8');

  const sumsText = [
    `${sha256Hex(exeBuf)}  LumaBrowse.exe`,
    `${sha256Hex(ctlBuf)}  lumactl.exe`,
    `${sha256Hex(wvBuf)}  WebView2Loader.dll`,
    `${sha256Hex(licBuf)}  LICENSE.txt`,
  ].join('\n') + '\n';

  const zipBuf = buildStoreZip([
    { name: `${folder}/LumaBrowse.exe`, data: exeBuf },
    { name: `${folder}/lumactl.exe`, data: ctlBuf },
    { name: `${folder}/WebView2Loader.dll`, data: wvBuf },
    { name: `${folder}/LICENSE.txt`, data: licBuf },
    { name: `${folder}/SHA256SUMS.txt`, data: sumsText },
  ]);
  const zipSha = sha256Hex(zipBuf);

  let serverPort = 0;
  const server = http.createServer((req, res) => {
    const urlPath = req.url || '/';
    if (urlPath === '/latest.json') {
      const manifest = {
        version,
        tag: `v${version}`,
        publishedAt: '2026-12-26T08:00:00Z',
        notes:
          '• 手机互联 Phase 2 预览：支持远程代下与 iroh-blobs 隔空快传\n• 便携版更新器支持断点校验与异常自动回滚\n• 优化高分屏 Mica Alt 云母材质渲染帧率',
        downloadUrl: `http://127.0.0.1:${serverPort}/downloads/${folder}.zip`,
        sha256: zipSha,
        sizeBytes: zipBuf.length,
      };
      const body = Buffer.from(JSON.stringify(manifest), 'utf8');
      res.writeHead(200, {
        'Content-Type': 'application/json; charset=utf-8',
        'Content-Length': String(body.length),
      });
      res.end(body);
      return;
    }
    if (urlPath === `/downloads/${folder}.zip`) {
      res.writeHead(200, {
        'Content-Type': 'application/zip',
        'Content-Length': String(zipBuf.length),
      });
      res.end(zipBuf);
      return;
    }
    res.writeHead(404);
    res.end('not found');
  });

  return new Promise((resolve, reject) => {
    server.listen(0, '127.0.0.1', () => {
      serverPort = server.address().port;
      resolve({
        version,
        manifestUrl: `http://127.0.0.1:${serverPort}/latest.json`,
        zipSha,
        zipSize: zipBuf.length,
        close: () => new Promise((r) => server.close(() => r())),
      });
    });
    server.once('error', reject);
  });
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
    (await switchEl.getAttribute('aria-checked')) ||
    (await switchEl.getAttribute('data-checked'));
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
  const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-v320-qa-'));
  const lpenvFilePath = path.join(dataDir, 'luma-qa-bundle.lpenv');
  const mockUpdateServer = await startMockUpdateServer();
  const cdpPort = await getFreePort();

  const report = {
    version: '3.2.0',
    exePath,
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
    report.screenshots.push(out);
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
        LUMA_TEST_UPDATE_MANIFEST_URL: mockUpdateServer.manifestUrl,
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
          Boolean(window.__TAURI_INTERNALS__ && document.querySelector('[data-testid="luma-shell"]'))
        ),
      20000,
      150,
      'luma-shell ready'
    );
    await page.waitForTimeout(500);

    // Seed clean generic profiles, proxy route, 2FA account & cookies (zero personal data)
    const boot0 = await invoke(page, 'get_bootstrap_state');
    if (!/^3\.[2-9]\.\d+/.test(boot0.version || '')) {
      throw new Error(`Expected app version >= 3.2.0, got ${boot0.version}`);
    }
    const baselineColumns = await page.locator('[data-testid="windows-table"] thead th').count();

    const fpJp = await invoke(page, 'generate_fingerprint', {
      os: 'windows',
      current: null,
      scope: 'all',
      alignKernelMajor: '148',
    });
    const fpUs = await invoke(page, 'generate_fingerprint', {
      os: 'macos',
      current: null,
      scope: 'all',
      alignKernelMajor: '148',
    });
    fpJp.timezone = 'Asia/Tokyo';
    fpUs.timezone = 'America/Los_Angeles';

    const routeJp = await invoke(page, 'save_route', {
      input: {
        name: '东京独享住宅 01',
        address: 'socks5://demo-jp-edge.example.com:1080',
        group: '跨境主力',
        note: '低延迟静态线路',
      },
    });
    const [p1Id] = await invoke(page, 'save_profile', {
      id: 0,
      count: 1,
      config: {
        ...boot0.prefs.quick,
        name: '日本主力店铺 · 01',
        group: '跨境运营',
        note: '手机互通主力环境',
        tags: ['JP', '核心'],
        proxy: 'socks5://demo-jp-edge.example.com:1080',
        fingerprint: fpJp,
      },
    });
    const [p2Id] = await invoke(page, 'save_profile', {
      id: 0,
      count: 1,
      config: {
        ...boot0.prefs.quick,
        name: '美西广告投放 · 02',
        group: '内容投放',
        note: '桌面独立环境',
        tags: ['US'],
        fingerprint: fpUs,
      },
    });
    await invoke(page, 'save_account', {
      input: {
        profileId: p1Id,
        platform: 'Example Seller JP',
        url: 'https://seller.example.jp/',
        username: 'ops-jp@example.com',
        password: 'DemoPassword!2026',
        totpSecret: 'JBSWY3DPEHPK3PXP',
        note: '跨端同步测试账号',
      },
    });
    await invoke(page, 'import_profile_cookies', {
      profileId: p1Id,
      rawText: JSON.stringify([
        {
          name: 'session_token',
          value: 'tok_v320_sync_qa',
          domain: '.example.jp',
          path: '/',
          secure: true,
          httpOnly: true,
          sameSite: 'lax',
        },
      ]),
      defaultDomain: '.example.jp',
    });
    // Remove default sample profile if unused or keep clean list (keep routeJp referenced)
    void routeJp;

    // ------------------------------------------------------------------------
    // CHECK 1: PhoneSyncPage — Live Iroh NodeId, SVG QR Pairing, Toggle syncToPhone,
    //          4-Theme Multi-Surface Visual Capture (Light / Dark / Warm / Solid)
    // ------------------------------------------------------------------------
    await page.click('[data-nav="phone-sync"]');
    await page.waitForSelector('[data-testid="phone-sync-hero"]', { timeout: 10000 });

    const liveSyncStatus = await waitForCondition(
      async () => {
        const st = await invoke(page, 'sync_get_status');
        return st?.running && st?.nodeId ? st : null;
      },
      15000,
      200,
      'Iroh sync node running with NodeId'
    );
    report.checks.irohNodeOnline = {
      running: liveSyncStatus.running,
      nodeIdPrefix: liveSyncStatus.nodeId.slice(0, 12),
    };

    // Generate QR pairing session via UI button
    await page.click('[data-testid="sync-start-pair-btn"]');
    await page.waitForSelector('[data-testid="sync-qr-panel"]', { timeout: 10000 });
    await page.waitForSelector('[data-testid="sync-qr-svg-img"]', { timeout: 10000 });

    const pairingStatus = await invoke(page, 'sync_get_status');
    const pairingUri = pairingStatus?.activePairing?.uri || '';
    if (!pairingUri.startsWith('lumapocket://pair/v2?')) {
      throw new Error(`Invalid pairing URI: ${pairingUri}`);
    }
    const qrReady = await page.evaluate(() => {
      const img = document.querySelector('[data-testid="sync-qr-svg-img"]');
      return Boolean(img && img.complete && img.naturalWidth >= 150);
    });
    if (!qrReady) throw new Error('QR SVG <img> did not finish rendering');
    report.checks.qrPairingGenerated = {
      uriSchemeValid: true,
      qrRendered: true,
    };

    // Toggle syncToPhone ON for Profile p1Id via UI switch
    await page.click(`[data-testid="sync-profile-switch-${p1Id}"]`);
    await waitForCondition(
      async () => {
        const boot = await invoke(page, 'get_bootstrap_state');
        return boot.profiles.find((p) => p.id === p1Id)?.syncToPhone === true;
      },
      8000,
      150,
      'profile syncToPhone toggled true'
    );

    // Scroll PhoneSyncPage cleanly back to top so Hero + Full QR + Trusted + Synced Profiles are framed above the fold!
    await page.evaluate(() => {
      const scroller = document.querySelector('[data-testid="phone-sync-scroll"]');
      if (scroller) scroller.scrollTop = 0;
    });
    await page.waitForTimeout(160);

    // Check 1380px & 1440px zero horizontal overflow on PhoneSyncPage
    await page.setViewportSize({ width: 1380, height: 860 });
    await page.waitForTimeout(180);
    await assertCleanLayout(page, 'phone-sync-1380', report);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.waitForTimeout(220);
    await assertCleanLayout(page, 'phone-sync-light-1440', report);

    // 01: Pure Light PhoneSyncPage with active SVG QR code + synced profile toggle
    await snap('01-phone-sync-light.png');

    // 02: Obsidian Dark PhoneSyncPage (white QR quiet-zone & high contrast)
    await setAppearance(page, 'dark', false);
    await assertCleanLayout(page, 'phone-sync-dark', report);
    await snap('02-phone-sync-dark.png');

    // 03: Warm Sand PhoneSyncPage
    await setAppearance(page, 'warm', false);
    await assertCleanLayout(page, 'phone-sync-warm', report);
    await snap('03-phone-sync-warm.png');

    // 04: Solid Surface (Reduce Transparency enabled)
    await setAppearance(page, 'light', true);
    await assertCleanLayout(page, 'phone-sync-solid', report);
    await snap('04-phone-sync-solid.png');

    // Restore Pure Light + standard transparency for remaining captures
    await setAppearance(page, 'light', false);

    // ------------------------------------------------------------------------
    // REAL Loopback Phone Peer: Pair over Iroh /lumapocket/pair/1 + Approve PairConfirmModal
    // + Real /lumapocket/rpc/1 env.handoff_acquire -> triggers real Anti-Collision Banner!
    // ------------------------------------------------------------------------
    const bootSynced = await invoke(page, 'get_bootstrap_state');
    const p1SyncUuid = bootSynced.profiles.find((p) => p.id === p1Id)?.syncUuid;
    if (!p1SyncUuid) throw new Error('Profile p1 missing syncUuid');

    let peerStderr = '';
    peerProc = spawn(
      peerExePath,
      ['--uri', pairingUri, '--name', 'PocketChat · OPPO Find X8', '--handoff-uuid', p1SyncUuid],
      { stdio: ['ignore', 'pipe', 'pipe'], windowsHide: true }
    );
    trackedPids.add(peerProc.pid);
    peerProc.stderr.on('data', (c) => {
      peerStderr += c.toString('utf8');
    });

    // Wait for REAL PairConfirmModal to pop up on desktop!
    await page.waitForSelector('[data-testid="pair-confirm-modal"]', { timeout: 15000 });
    await page.click('[data-testid="pair-confirm-approve-btn"]');

    // Wait for peer process to finish pairing + env.handoff_acquire RPC
    const peerExitCode = await new Promise((resolve, reject) => {
      const timer = setTimeout(
        () => reject(new Error(`mock_phone_peer timed out; stderr=${peerStderr}`)),
        20000
      );
      peerProc.once('exit', (code) => {
        clearTimeout(timer);
        resolve(code);
      });
    });
    if (peerExitCode !== 0) {
      throw new Error(`mock_phone_peer exited with ${peerExitCode}: ${peerStderr}`);
    }

    // Verify trusted peer & handoffPending are persisted in real app!
    await waitForCondition(
      async () => {
        const boot = await invoke(page, 'get_bootstrap_state');
        const st = await invoke(page, 'sync_get_status');
        return (
          st.trustedPeers.length >= 1 &&
          boot.profiles.find((p) => p.id === p1Id)?.phoneHandoffPending === true
        );
      },
      10000,
      150,
      'trusted peer & phoneHandoffPending persisted'
    );
    report.checks.realIrohPairingAndHandoff = {
      pairedPeer: 'PocketChat · OPPO Find X8',
      handoffBannerTriggered: true,
    };

    // ------------------------------------------------------------------------
    // CHECK 2: WindowsPage — Phone sync badge + Anti-collision pull banner + ZERO extra columns
    // ------------------------------------------------------------------------
    await page.click('[data-nav="windows"]');
    await page.waitForSelector('[data-testid="windows-table"]', { timeout: 10000 });
    await page.waitForSelector(`[data-testid="phone-sync-badge-${p1Id}"]`, { timeout: 8000 });
    await page.waitForSelector('[data-testid="phone-handoff-banner"]', { timeout: 8000 });

    const afterColumns = await page.locator('[data-testid="windows-table"] thead th').count();
    if (afterColumns !== baselineColumns) {
      throw new Error(`WindowsPage added columns! before=${baselineColumns} after=${afterColumns}`);
    }
    report.checks.windowsPageZeroExtraColumns = {
      columns: afterColumns,
      phoneSyncBadgeVisible: true,
      antiCollisionBannerVisible: true,
    };

    await assertCleanLayout(page, 'windows-phone-badge-handoff', report);
    await snap('05-windows-phone-badge-handoff.png');

    // Dismiss handoff banner cleanly via UI button and verify it disappears
    await page.click('[data-testid="handoff-dismiss-btn"]');
    await waitForCondition(
      async () => (await page.locator('[data-testid="phone-handoff-banner"]').count()) === 0,
      8000,
      150,
      'handoff banner dismissed'
    );

    // ------------------------------------------------------------------------
    // CHECK 3: DataPage -> 备份与迁移 -> Real .lpenv (age v1) Export -> Diff Preview -> Import
    // ------------------------------------------------------------------------
    await page.click('[data-nav="data"]');
    await page.waitForSelector('[data-testid="data-tab-backup"]', { timeout: 10000 });
    await page.click('[data-testid="data-tab-backup"]');
    await page.waitForSelector('[data-testid="lpenv-card"]', { timeout: 8000 });

    // Export .lpenv via UI controls (passphrase + manual export path popover)
    const lpenvPass = 'LumaPocket-QA-2026!Strong';
    await page.fill('[data-testid="lpenv-export-passphrase"]', lpenvPass);
    await page.click('[data-testid="lpenv-export-path-popover-btn"]');
    await page.waitForSelector('[data-testid="lpenv-export-manual-path"]', { timeout: 5000 });
    await page.fill('[data-testid="lpenv-export-manual-path"]', lpenvFilePath);
    await page.click('[data-testid="lpenv-export-manual-submit"]');
    await page.waitForSelector('[data-testid="lpenv-export-report"]', { timeout: 10000 });

    const lpenvBytes = fs.readFileSync(lpenvFilePath);
    if (!lpenvBytes.subarray(0, 22).toString('utf8').startsWith('age-encryption.org/v1\n')) {
      throw new Error('Exported .lpenv does NOT start with standard age-encryption.org/v1 header!');
    }

    // Switch to Import mode -> decrypt & preview interactive Diff table!
    await page.click('[data-testid="lpenv-mode-import"]');
    await page.waitForSelector('[data-testid="lpenv-import-panel"]', { timeout: 5000 });
    await page.click('[data-testid="lpenv-import-path-popover-btn"]');
    await page.waitForSelector('[data-testid="lpenv-import-path-input"]', { timeout: 5000 });
    await page.fill('[data-testid="lpenv-import-path-input"]', lpenvFilePath);
    await page.click('[data-testid="lpenv-import-path-confirm"]');
    await page.fill('[data-testid="lpenv-import-passphrase"]', lpenvPass);
    await page.click('[data-testid="lpenv-preview-btn"]');
    await page.waitForSelector('[data-testid="lpenv-diff-preview"]', { timeout: 10000 });

    await assertCleanLayout(page, 'data-lpenv-diff-preview', report);
    await snap('06-data-lpenv-diff-preview.png');

    // Commit real .lpenv import via UI button!
    await page.click('[data-testid="lpenv-commit-import-btn"]');
    await page.waitForSelector('[data-testid="lpenv-import-report"]', { timeout: 10000 });
    report.checks.lpenvAgeRoundtrip = {
      ageHeaderVerified: true,
      bytes: lpenvBytes.length,
      previewAndImportPassed: true,
    };

    // ------------------------------------------------------------------------
    // CHECK 4: SettingsPage -> Real Loopback Mock Update Server Check -> Blue Dot
    //          -> Streaming Download + Dual SHA-256 Verification -> Install Ready!
    // ------------------------------------------------------------------------
    await page.click('[data-nav="settings"]');
    await page.waitForSelector('[data-testid="settings-updater-card"]', { timeout: 10000 });

    await page.click('[data-testid="updater-check-now-btn"]');
    await page.waitForSelector('[data-testid="updater-available-panel"]', { timeout: 10000 });
    await page.waitForSelector('[data-testid="settings-update-dot"]', { timeout: 6000 });

    const badgeText = await page.locator('[data-testid="updater-new-version-badge"]').innerText();
    if (!badgeText.includes(mockUpdateServer.version)) {
      throw new Error(`Expected v${mockUpdateServer.version} badge, got: ${badgeText}`);
    }

    // Trigger real streaming download + whole-ZIP SHA-256 + internal SHA256SUMS.txt verification!
    await page.click('[data-testid="updater-download-btn"]');
    await page.waitForSelector('[data-testid="updater-ready-panel"]', { timeout: 15000 });
    await page.waitForSelector('[data-testid="updater-install-btn"]', { timeout: 5000 });

    const finalUpdateStatus = await invoke(page, 'updater_get_status');
    if (
      finalUpdateStatus.downloadState !== 'ready' ||
      !finalUpdateStatus.stagedPath ||
      !finalUpdateStatus.hasUnskippedUpdate
    ) {
      throw new Error(`Unexpected final updater status: ${JSON.stringify(finalUpdateStatus)}`);
    }
    report.checks.portableAutoUpdater = {
      detectedVersion: finalUpdateStatus.availableUpdate?.version,
      sidebarBlueDotVisible: true,
      dualSha256VerifiedReady: true,
      installDirWritable: finalUpdateStatus.installDirWritable,
    };

    await assertCleanLayout(page, 'settings-updater-ready', report);
    await snap('07-settings-updater-ready.png');

    // ------------------------------------------------------------------------
    // CHECK 5: Workbench Bento Canvas Regression Check (v3.1.0 zero regression)
    // ------------------------------------------------------------------------
    await page.click('[data-testid="space-workbench-btn"]');
    await page.waitForSelector('[data-testid="workbench-canvas-page"]', { timeout: 10000 });
    await page.waitForTimeout(350);
    await assertCleanLayout(page, 'workbench-regression-check', report);
    await snap('08-workbench-regression-check.png');
    report.checks.workbenchRegressionCheck = true;

    // ------------------------------------------------------------------------
    // CHECK 6: Real Isolated Browser Startup Dashboard Homepage (工作台)
    // Launch a real isolated Chromium profile in background mode (LUMA_TEST_BACKGROUND=1),
    // connect via its CDP port, verify 工作台 tab loaded 窗口信息 + IP 信息 + 指纹信息 +
    // live fingerprint checks (自动化特征: 未检测到, accordion toggle, zero console errors,
    // zero password leaks) and capture 09-browser-startup-dashboard.png (1440x900)!
    // ------------------------------------------------------------------------
    const fpDash = await invoke(page, 'generate_fingerprint', {
      os: 'windows',
      current: null,
      scope: 'all',
      alignKernelMajor: '148',
    });
    fpDash.timezone = 'Asia/Tokyo';
    const [dashProfileId] = await invoke(page, 'save_profile', {
      id: 0,
      count: 1,
      config: {
        ...boot0.prefs.quick,
        name: '工作台体检演示 · 03',
        group: '跨境主力',
        note: '自动展示本地隔离工作台与指纹实时检测',
        tags: ['JP', '工作台'],
        proxy: '',
        fingerprint: fpDash,
      },
    });

    const openSess = await invoke(page, 'open_profile', { id: dashProfileId });
    if (!openSess || !openSess.cdpPort || !openSess.bridgePort) {
      throw new Error(`Expected open_profile to return cdpPort & bridgePort, got: ${JSON.stringify(openSess)}`);
    }
    if (openSess.pid) trackedPids.add(openSess.pid);

    await waitForHttp(`http://127.0.0.1:${openSess.cdpPort}/json/version`, 25000);
    const isoBrowser = await chromium.connectOverCDP(`http://127.0.0.1:${openSess.cdpPort}`);
    try {
      const dashPage = await waitForCondition(
        async () => {
          for (const ctx of isoBrowser.contexts()) {
            for (const pg of ctx.pages()) {
              if (pg.url().includes('/dashboard.html')) return pg;
            }
          }
          return null;
        },
        15000,
        200,
        'isolated browser dashboard.html tab'
      );

      const dashConsoleErrors = [];
      const dashPageErrors = [];
      dashPage.on('console', (m) => {
        if (m.type() === 'error') dashConsoleErrors.push(m.text());
      });
      dashPage.on('pageerror', (e) => dashPageErrors.push(String(e)));

      await dashPage.setViewportSize({ width: 1440, height: 900 });
      await dashPage.waitForSelector('[data-testid="startup-dashboard"]', { timeout: 15000 });

      // Wait for initial /dashboard/api/info + live fingerprint + probe completion
      await waitForCondition(
        async () => {
          const nameTxt = await dashPage.locator('[data-testid="dash-profile-name"]').innerText();
          const btnDisabled = await dashPage.locator('[data-testid="dash-probe-btn"]').isDisabled();
          const webrtcTxt = await dashPage.locator('[data-testid="dash-chk-webrtc"]').innerText();
          return (
            nameTxt.includes('工作台体检演示') &&
            !btnDisabled &&
            !webrtcTxt.includes('检测中')
          );
        },
        15000,
        250,
        'dashboard info + probe + WebRTC check settled'
      );

      // Expand User-Agent and Hardware accordions briefly to verify live telemetry, then verify content
      await dashPage.click('[data-testid="acc-ua"]');
      await dashPage.waitForTimeout(140);
      const uaExpandedText = await dashPage.locator('[data-testid="acc-ua-body"]').innerText();
      if (!uaExpandedText.includes('Mozilla/5.0')) {
        throw new Error(`Expected real live User-Agent in accordion, got: ${uaExpandedText}`);
      }
      // Collapse UA back, expand 更多 IP 信息 like the reference screenshot, and scroll cleanly to top before fullPage capture!
      await dashPage.click('[data-testid="acc-ua"]');
      await dashPage.click('[data-testid="acc-ip-more"]');
      await dashPage.evaluate(() => window.scrollTo(0, 0));
      await dashPage.waitForTimeout(240);

      const dashAudit = await dashPage.evaluate(() => {
        const title = document.title;
        const text = document.body?.innerText || '';
        const autoTxt = document.querySelector('[data-testid="dash-chk-auto"]')?.textContent?.trim() || '';
        const envScore = document.querySelector('[data-testid="dash-env-score"]')?.textContent?.trim() || '';
        const ipTxt = document.querySelector('[data-testid="dash-ip-value"]')?.textContent?.trim() || '';
        const hasOverflow =
          document.documentElement.scrollWidth > document.documentElement.clientWidth + 1;
        return {
          title,
          hasWindowCard: text.includes('窗口信息'),
          hasIpCard: text.includes('IP 信息'),
          hasFpCard: text.includes('指纹信息'),
          autoTxt,
          envScore,
          ipTxt,
          hasOverflow,
          leaksPassword: text.includes('DemoPassword!2026'),
        };
      });

      if (dashAudit.title !== '工作台') {
        throw new Error(`Expected dashboard title 工作台, got: ${dashAudit.title}`);
      }
      if (!dashAudit.hasWindowCard || !dashAudit.hasIpCard || !dashAudit.hasFpCard) {
        throw new Error(`Dashboard missing core sections: ${JSON.stringify(dashAudit)}`);
      }
      if (dashAudit.autoTxt !== '未检测到') {
        throw new Error(`Expected 自动化特征: 未检测到, got: ${dashAudit.autoTxt}`);
      }
      if (dashAudit.hasOverflow) {
        throw new Error('Dashboard has horizontal overflow at 1440x900!');
      }
      if (dashAudit.leaksPassword) {
        throw new Error('Dashboard leaked password into DOM!');
      }
      if (dashConsoleErrors.length > 0 || dashPageErrors.length > 0) {
        throw new Error(
          `Dashboard runtime errors: console=${JSON.stringify(dashConsoleErrors)} page=${JSON.stringify(dashPageErrors)}`
        );
      }

      const dashOut = path.join(OUT_DIR, '09-browser-startup-dashboard.png');
      await dashPage.screenshot({ path: dashOut, fullPage: true });
      report.screenshots.push(dashOut);
      console.log('[Screenshot] 09-browser-startup-dashboard.png');
      report.checks.browserStartupDashboard = {
        ...dashAudit,
        bridgePort: openSess.bridgePort,
        cdpPort: openSess.cdpPort,
        consoleErrors: 0,
      };
    } finally {
      await isoBrowser.close().catch(() => {});
      await invoke(page, 'close_profile', { id: dashProfileId }).catch(() => {});
    }

    // Also verify 1380px on SettingsPage & DataPage had zero overflow
    await page.click('[data-testid="space-browser-btn"]');
    await page.click('[data-nav="settings"]');
    await page.setViewportSize({ width: 1380, height: 860 });
    await page.waitForTimeout(160);
    await assertCleanLayout(page, 'settings-1380', report);
    await page.setViewportSize({ width: 1440, height: 900 });

    if (report.consoleErrors.length > 0 || report.pageErrors.length > 0) {
      throw new Error(
        `Runtime errors detected: console=${JSON.stringify(report.consoleErrors)} page=${JSON.stringify(report.pageErrors)}`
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
    if (peerProc && !peerProc.killed) {
      peerProc.kill('SIGTERM');
    }
    if (child && !child.killed) {
      child.kill('SIGTERM');
      await new Promise((r) => setTimeout(r, 700));
    }
    await mockUpdateServer.close().catch(() => {});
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
    throw new Error(`Foreground activation violation: ${report.foregroundActivations}`);
  }
  if (!report.passed) {
    throw new Error('LumaBrowse v3.2.0 E2E suite failed');
  }
  console.log(
    'ALL LumaBrowse v3.2.0 SYNC + UPDATER + STARTUP DASHBOARD E2E + 9-SCREENSHOT CHECKS PASSED (0 errors, 0 foreground activations)!'
  );
}

main().catch((err) => {
  console.error('FAIL:', err);
  process.exit(1);
});
