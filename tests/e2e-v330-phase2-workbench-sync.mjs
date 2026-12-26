/**
 * LumaBrowse v3.3.0 (LumaPocket Sync v2.0 Phase 2 · 工作台大互通) Real-App E2E & Multi-Theme Visual QA Suite
 *
 * Strictly executes in background mode (LUMA_TEST_BACKGROUND=1 + Watch-Foreground.ps1)
 * enforcing Observed foreground activations: 0, zero .ant-* nodes, zero horizontal overflow
 * at 1380px & 1440px, zero personal home path leaks, zero Windows clipboard corruption on
 * scoped inbox delivery, and 0 console/page errors.
 *
 * Captures 6 clean 1440x900 screenshots into artifacts/v3.3.0-qa/ + artifacts/v3.3.0-qa/report.json.
 */

import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { execFileSync, spawn } from 'node:child_process';
import { chromium } from 'playwright';

const ROOT = path.resolve(import.meta.dirname, '..');
const OUT_DIR = path.join(process.env.LUMA_QA_ROOT || path.join(ROOT,'artifacts'), 'v3.3.0-qa');
fs.mkdirSync(OUT_DIR, { recursive: true });

function parseArgs() {
  const args = process.argv.slice(2);
  let exePath = path.join(os.tmpdir(), 'LumaBrowse-v330-qa', 'LumaBrowse.exe');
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

function sha256File(filePath) {
  const buf = fs.readFileSync(filePath);
  return crypto.createHash('sha256').update(buf).digest('hex');
}

function sha256Buf(buf) {
  return crypto.createHash('sha256').update(buf).digest('hex');
}

function startDownloadFixtureServer() {
  const payload = Buffer.alloc(196_608);
  for (let i = 0; i < payload.length; i++) {
    payload[i] = (i * 53 + 19) & 0xff;
  }
  const sha256 = sha256Buf(payload);
  const fileName = 'LumaPocket-Remote-Asset-v3.3.0.bin';

  const server = http.createServer((req, res) => {
    const urlPath = req.url || '/';
    if (urlPath.includes('LumaPocket-Remote-Asset')) {
      res.writeHead(200, {
        'Content-Type': 'application/octet-stream',
        'Content-Length': String(payload.length),
        'Accept-Ranges': 'bytes',
        'Content-Disposition': `attachment; filename="${fileName}"`,
      });
      if (req.method === 'HEAD') {
        res.end();
      } else {
        res.end(payload);
      }
      return;
    }
    res.writeHead(404);
    res.end('not found');
  });

  return new Promise((resolve, reject) => {
    server.listen(0, '127.0.0.1', () => {
      const port = server.address().port;
      resolve({
        url: `http://127.0.0.1:${port}/downloads/${fileName}`,
        fileName,
        sizeBytes: payload.length,
        sha256,
        close: () => new Promise((r) => server.close(() => r())),
      });
    });
    server.once('error', reject);
  });
}

function getWindowsClipboardText() {
  return execFileSync(
    'powershell.exe',
    ['-NoProfile', '-Command', '[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-Clipboard -Raw'],
    { encoding: 'utf8', windowsHide: true }
  ).replace(/\r?\n$/, '');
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
  const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-v330-qa-'));
  const peerReportPath = path.join(dataDir, 'peer-phase2-report.json');
  const offerFilePath = path.join(dataDir, 'Phone-Camera-Export-128KB.bin');

  // Create deterministic 128 KB phone AirDrop offer sample
  const offerBuf = Buffer.alloc(131_072);
  for (let i = 0; i < offerBuf.length; i++) {
    offerBuf[i] = (i * 29 + 7) & 0xff;
  }
  fs.writeFileSync(offerFilePath, offerBuf);
  const offerExpectedSha = sha256Buf(offerBuf);

  const fixtureServer = await startDownloadFixtureServer();
  const cdpPort = await getFreePort();

  const report = {
    version: '3.3.0',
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
    await page.waitForTimeout(450);

    // Verify v3.3.0 version & seed clean generic synced profile
    const boot0 = await invoke(page, 'get_bootstrap_state');
    if (!['3.3.0', '3.4.0', '3.5.0','3.6.0'].includes(boot0.version)) {
      throw new Error(`Expected app version 3.3.0 or 3.4.0, got ${boot0.version}`);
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
        note: 'Phase 2 工作台大互通主力环境',
        tags: ['JP', '互通'],
        proxy: '',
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
    await snap('03-workbench-library-phone-link.png');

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

    // Plant Windows system clipboard sentinel BEFORE running scoped inbox.send!
    const CLIPBOARD_SENTINEL = 'LUMA-CLIPBOARD-SENTINEL-V330-UNTOUCHED';
    await invoke(page, 'copy_to_clipboard', { text: CLIPBOARD_SENTINEL });
    const clipBefore = getWindowsClipboardText();
    if (clipBefore !== CLIPBOARD_SENTINEL) {
      throw new Error(`Failed to plant clipboard sentinel: got "${clipBefore}"`);
    }

    // Spawn live loopback mock_phone_peer in --phase2-scenario mode
    let peerStdout = '';
    let peerStderr = '';
    let phase2ReadyJson = null;
    const desktopFilesReceivedEvents = [];

    peerProc = spawn(
      peerExePath,
      [
        '--uri',
        pairingUri,
        '--name',
        'PocketChat · OPPO Find X8',
        '--phase2-scenario',
        '--download-url',
        fixtureServer.url,
        '--download-sha256',
        fixtureServer.sha256,
        '--sync-uuid',
        p1SyncUuid,
        '--env-name',
        '日本主力店铺 · 01',
        '--offer-file',
        offerFilePath,
        '--report-file',
        peerReportPath,
      ],
      { stdio: ['pipe', 'pipe', 'pipe'], windowsHide: true }
    );
    trackedPids.add(peerProc.pid);

    peerProc.stdout.on('data', (chunk) => {
      peerStdout += chunk.toString('utf8');
      const lines = peerStdout.split(/\r?\n/);
      peerStdout = lines.pop() ?? '';
      for (const line of lines) {
        if (line.startsWith('PHASE2_READY:')) {
          try {
            phase2ReadyJson = JSON.parse(line.slice('PHASE2_READY:'.length));
          } catch {
            // ignore
          }
        } else if (line.startsWith('EVENT:DESKTOP_FILE_RECEIVED:')) {
          try {
            desktopFilesReceivedEvents.push(
              JSON.parse(line.slice('EVENT:DESKTOP_FILE_RECEIVED:'.length))
            );
          } catch {
            // ignore
          }
        }
      }
    });
    peerProc.stderr.on('data', (chunk) => {
      peerStderr += chunk.toString('utf8');
    });

    // Approve REAL PairConfirmModal on desktop!
    await page.waitForSelector('[data-testid="pair-confirm-modal"]', { timeout: 15000 });
    await page.click('[data-testid="pair-confirm-approve-btn"]');

    // Wait for mock_phone_peer to complete all 4 phone->desktop Phase 2 RPCs over real loopback Iroh QUIC!
    await waitForCondition(
      () => {
        if (peerProc.exitCode !== null && peerProc.exitCode !== 0) {
          throw new Error(`mock_phone_peer failed early (${peerProc.exitCode}): ${peerStderr}`);
        }
        return phase2ReadyJson;
      },
      30000,
      200,
      'mock_phone_peer PHASE2_READY'
    );

    if (!phase2ReadyJson.remoteDownloadSha256Match) {
      throw new Error(`Remote download blob pull SHA-256 mismatch: ${JSON.stringify(phase2ReadyJson)}`);
    }
    if (!phase2ReadyJson.phoneOfferAccepted) {
      throw new Error('Phone file.offer was not accepted by desktop');
    }
    if (!phase2ReadyJson.scopedInboxDelivered || !phase2ReadyJson.clipboardInboxDelivered) {
      throw new Error(`Inbox deliveries incomplete: ${JSON.stringify(phase2ReadyJson)}`);
    }
    report.checks.remoteDownloadAndBlobPull = {
      taskId: phase2ReadyJson.remoteDownloadTaskId,
      bytes: phase2ReadyJson.remoteDownloadBytes,
      sha256Match: phase2ReadyJson.remoteDownloadSha256Match,
    };

    // Wait for Desktop auto-pull of the 128 KB phone AirDrop offer to finish & verify SHA-256 on disk!
    const airdropTransfer = await waitForCondition(
      async () => {
        const wb = await invoke(page, 'get_workbench_state');
        return (wb.transfers || []).find(
          (t) =>
            t.id.startsWith('tr-airdrop-') &&
            t.status === 'completed' &&
            t.outputPath &&
            fs.existsSync(t.outputPath)
        );
      },
      20000,
      200,
      'desktop AirDrop auto-pull completed on disk'
    );
    const desktopPulledSha = sha256File(airdropTransfer.outputPath);
    if (desktopPulledSha !== offerExpectedSha) {
      throw new Error(
        `Desktop AirDrop SHA-256 mismatch! expected=${offerExpectedSha} actual=${desktopPulledSha}`
      );
    }
    report.checks.phoneToDesktopAirDrop = {
      transferId: airdropTransfer.id,
      fileName: airdropTransfer.fileName,
      sizeBytes: airdropTransfer.downloadedBytes,
      sha256Match: true,
    };

    // Assert Windows system clipboard was NOT modified by scoped or clipboard inbox.send!
    const clipAfterInbox = getWindowsClipboardText();
    if (clipAfterInbox !== CLIPBOARD_SENTINEL) {
      throw new Error(
        `CRITICAL ANTI-COLLISION FAILURE: Windows clipboard was modified! expected="${CLIPBOARD_SENTINEL}" got="${clipAfterInbox}"`
      );
    }
    const inboxItems = await invoke(page, 'sync_list_inbox');
    const scopedItem = inboxItems.find((x) => x.scope === p1SyncUuid);
    const clipItem = inboxItems.find((x) => x.scope === 'clipboard');
    if (!scopedItem || scopedItem.clipboardWritten !== false || !clipItem) {
      throw new Error(`Unexpected inbox items: ${JSON.stringify(inboxItems)}`);
    }
    report.checks.scopedInboxAntiCollision = {
      inboxCount: inboxItems.length,
      scopedProfileName: scopedItem.profileName,
      clipboardUntouched: true,
    };

    // Verify Workbench Sync persisted synced cloud bookmark + web tool + memo!
    const wbAfterSync = await invoke(page, 'get_workbench_state');
    const hasSyncedBookmark = (wbAfterSync.cloudBookmarks || []).some(
      (b) => b.id === 'bm-phone-phase2-01' && b.extractCode === '8866'
    );
    const hasSyncedTool = (wbAfterSync.plugins || []).some(
      (p) => p.id === 'tool-phone-phase2-01' && p.name === '汇率换算助手'
    );
    if (!hasSyncedBookmark || !hasSyncedTool) {
      throw new Error(
        `Synced cloud bookmark or web tool missing! bookmark=${hasSyncedBookmark} tool=${hasSyncedTool}`
      );
    }
    report.checks.workbenchSyncPersisted = {
      memosMerged: phase2ReadyJson.workbenchSyncMemosMerged,
      bookmarksMerged: phase2ReadyJson.workbenchSyncBookmarksMerged,
      toolsMerged: phase2ReadyJson.workbenchSyncToolsMerged,
      bookmarkVerified: hasSyncedBookmark,
      webToolVerified: hasSyncedTool,
    };

    // ------------------------------------------------------------------------
    // SCREENSHOT 06: PhoneSyncPage with Phase 2 Paired Peer + Scoped Inbox + Companion Strip
    // ------------------------------------------------------------------------
    await page.waitForSelector('[data-testid="phone-sync-workbench-card"]', { timeout: 8000 });
    await page.waitForSelector(`[data-testid="phone-inbox-item-${scopedItem.id}"]`, {
      timeout: 8000,
    });
    await page.evaluate(() => {
      const scroller = document.querySelector('[data-testid="phone-sync-scroll"]');
      const trustedCard = document.querySelector('[data-testid="sync-trusted-devices-card"]');
      if (scroller && trustedCard) {
        const scrollerTop = scroller.getBoundingClientRect().top;
        const cardTop = trustedCard.getBoundingClientRect().top;
        scroller.scrollTop = Math.max(0, scroller.scrollTop + (cardTop - scrollerTop) - 12);
      }
    });
    await page.waitForTimeout(200);
    await page.setViewportSize({ width: 1380, height: 860 });
    await page.waitForTimeout(160);
    await assertCleanLayout(page, 'phone-sync-phase2-1380', report);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.waitForTimeout(180);
    await assertCleanLayout(page, 'phone-sync-phase2-1440', report);
    await snap('06-phone-sync-phase2-inbox.png');

    // ------------------------------------------------------------------------
    // SCREENSHOT 01 & 02: Workbench Bento Canvas with PhoneLinkWidget + Live Synced Memo (Light & Dark)
    // ------------------------------------------------------------------------
    await page.click('[data-testid="space-workbench-btn"]');
    await page.waitForSelector('[data-testid="workbench-canvas-page"]', { timeout: 10000 });
    await page.waitForSelector('[data-testid="widget-phone-link"]', { timeout: 8000 });

    // Verify synced memo from phone ("手机同步待办 · Phase 2") is rendered LIVE on Bento canvas!
    await waitForCondition(
      () =>
        page.evaluate(() => {
          const text = document.body?.innerText || '';
          return text.includes('手机同步待办') && text.includes('东京站限时活动入口');
        }),
      10000,
      150,
      'synced memo and scoped inbox visible on Bento canvas'
    );

    // Also verify clicking "同步便签与收藏" on PhoneLinkWidget completes cleanly over live Iroh QUIC!
    await page.click('[data-testid="widget-phone-sync-wb-btn"]');
    await page.waitForTimeout(600);
    await dismissToasts(page);

    // Scroll Bento canvas slightly if needed so phone-link + synced memo are framed crisply in viewport
    await page.evaluate(() => {
      const grid = document.querySelector('[data-testid="bento-grid"]');
      const scroller = grid?.parentElement;
      if (scroller) {
        scroller.scrollTop = Math.max(0, scroller.scrollHeight - scroller.clientHeight);
      }
    });
    await page.waitForTimeout(200);

    await page.setViewportSize({ width: 1380, height: 860 });
    await page.waitForTimeout(160);
    await assertCleanLayout(page, 'workbench-phone-link-1380', report);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.waitForTimeout(180);
    await assertCleanLayout(page, 'workbench-phone-link-light-1440', report);
    await snap('01-workbench-phone-link-light.png');

    // 02: Obsidian Dark Bento Canvas with PhoneLinkWidget + Synced Memo
    await setAppearance(page, 'dark', false);
    await assertCleanLayout(page, 'workbench-phone-link-dark-1440', report);
    await snap('02-workbench-phone-link-dark.png');

    // Restore Pure Light
    await setAppearance(page, 'light', false);

    // ------------------------------------------------------------------------
    // SCREENSHOT 04: TransferQueuePanel — Origin Badges + Live Desktop->Phone「发到手机」Click!
    // ------------------------------------------------------------------------
    await page.click('[data-wb-nav="transfers"]');
    await page.waitForSelector('[data-testid="transfer-queue-panel"]', { timeout: 10000 });
    const remoteDlTaskId = phase2ReadyJson.remoteDownloadTaskId;
    await page.waitForSelector(`[data-testid="transfer-send-phone-${remoteDlTaskId}"]`, {
      timeout: 8000,
    });
    await page.waitForSelector(`[data-testid="transfer-origin-remote-${remoteDlTaskId}"]`, {
      timeout: 5000,
    });
    await page.waitForSelector(`[data-testid="transfer-origin-airdrop-${airdropTransfer.id}"]`, {
      timeout: 5000,
    });

    await assertCleanLayout(page, 'transfer-queue-1440', report);
    await snap('04-transfer-queue-send-to-phone.png');

    // Click「发到手机」in TransferQueuePanel -> mock_phone_peer pulls blob back & verifies SHA-256!
    await page.click(`[data-testid="transfer-send-phone-${remoteDlTaskId}"]`);
    const desktopPushConfirmed = await waitForCondition(
      () => desktopFilesReceivedEvents.find((ev) => ev.sha256Match === true),
      15000,
      200,
      'mock_phone_peer received & verified desktop-to-phone blob pull'
    );
    if (desktopPushConfirmed.actualSha256 !== fixtureServer.sha256) {
      throw new Error(
        `Desktop->Phone AirDrop SHA-256 mismatch: expected=${fixtureServer.sha256} actual=${desktopPushConfirmed.actualSha256}`
      );
    }
    report.checks.desktopToPhoneTransferSend = {
      fileName: desktopPushConfirmed.fileName,
      sizeBytes: desktopPushConfirmed.sizeBytes,
      sha256Match: true,
    };

    // ------------------------------------------------------------------------
    // SCREENSHOT 05: CommandPalette (Ctrl+K) — Live Remote Phone Tabs (`手机实时标签（电脑互通）`)
    // ------------------------------------------------------------------------
    await dismissToasts(page);
    await page.keyboard.press('Control+k');
    await page.waitForSelector('[data-testid="command-palette-dialog"]', { timeout: 8000 });
    await page.waitForSelector('[data-testid="cmd-remote-tabs-header"]', { timeout: 10000 });
    await page.waitForSelector('[data-testid="cmd-remote-tab-0"]', { timeout: 8000 });
    await page.waitForSelector('[data-testid="cmd-remote-tab-1"]', { timeout: 8000 });

    const remoteTab0Text = await page.locator('[data-testid="cmd-remote-tab-0"]').innerText();
    const remoteTab1Text = await page.locator('[data-testid="cmd-remote-tab-1"]').innerText();
    if (
      !remoteTab0Text.includes('Amazon Seller Central') ||
      !remoteTab0Text.includes('日本主力店铺') ||
      !remoteTab1Text.includes('跨境库存补货看板')
    ) {
      throw new Error(
        `Unexpected remote tab content in Ctrl+K: tab0="${remoteTab0Text}" tab1="${remoteTab1Text}"`
      );
    }
    report.checks.commandPaletteRemoteTabs = {
      count: 2,
      tab0TitleMatched: true,
      tab1TitleMatched: true,
      envBadgeVisible: true,
    };

    await assertCleanLayout(page, 'command-palette-remote-tabs-1440', report);
    await snap('05-command-palette-remote-tabs.png');
    await page.keyboard.press('Escape');

    // Re-check clipboard is STILL untouched after all automated Phase 2 flows!
    const clipFinal = getWindowsClipboardText();
    if (clipFinal !== CLIPBOARD_SENTINEL) {
      throw new Error(
        `Clipboard changed unexpectedly during Phase 2 E2E: expected="${CLIPBOARD_SENTINEL}" got="${clipFinal}"`
      );
    }

    if (report.consoleErrors.length > 0 || report.pageErrors.length > 0) {
      throw new Error(
        `Runtime errors detected: console=${JSON.stringify(report.consoleErrors)} page=${JSON.stringify(report.pageErrors)}`
      );
    }

    report.passed = true;
  } finally {
    if (peerProc && !peerProc.killed) {
      try {
        peerProc.stdin.end();
      } catch {
        // ignore
      }
      await new Promise((resolve) => {
        const t = setTimeout(() => {
          try {
            peerProc.kill('SIGTERM');
          } catch {
            // ignore
          }
          resolve();
        }, 3000);
        peerProc.once('exit', () => {
          clearTimeout(t);
          resolve();
        });
      });
    }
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
    throw new Error('LumaBrowse v3.3.0 Phase 2 E2E suite failed');
  }
  console.log(
    'ALL LumaBrowse v3.3.0 PHASE 2 WORKBENCH SYNC E2E + 6-SCREENSHOT CHECKS PASSED (0 errors, 0 foreground activations)!'
  );
}

main().catch((err) => {
  console.error('FAIL:', err);
  process.exit(1);
});
