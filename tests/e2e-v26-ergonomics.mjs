/**
 * LumaBrowse v2.6.0 Commercial Desktop Ergonomics & Hardening E2E Verification Suite
 *
 * Strictly executes under LUMA_TEST_BACKGROUND=1 + WinSta0\LumaBrowseBg + Watch-Foreground.ps1
 * with Observed foreground activations: 0.
 *
 * Covers:
 *   Suite 1: 60-account single-txn DPAPI CSV/TSV batch import UI + < 500ms speed proof + 0 plaintext leak
 *   Suite 2: SettingsPage interactive shortcut recorder + conflict/bare-key rejection + restart persistence + ? Help Modal (Light/Dark)
 *   Suite 3: WindowsPage full-keyboard nav (ArrowDown / Space / Enter real Chromium / E edit) + bulk proxy probe button
 *   Suite 4: ProfileEditorPage 46-item conflict audit (3+ conflicts) -> One-click auto-align to 0 + sanitized JSON preset export/import + noise strategy toggle
 *   Suite 5: Running-profile Close Guard Modal (Cancel / Tray-Minimize / Direct Tray Policy / Safe Exit All -> 0 orphan Chrome)
 */

import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import net from 'node:net';
import http from 'node:http';
import { spawn, spawnSync } from 'node:child_process';
import { chromium } from 'playwright';

const ROOT = process.cwd();
const OUT_DIR = path.join(ROOT, 'artifacts', 'v2.6.0-qa');
fs.mkdirSync(OUT_DIR, { recursive: true });

function parseArgs() {
  const args = process.argv.slice(2);
  let exePath = path.join(os.tmpdir(), 'LumaBrowse-v26-qa', 'LumaBrowse.exe');
  for (let i = 0; i < args.length; i++) {
    if (args[i] === '--exe' && args[i + 1]) {
      exePath = path.resolve(args[i + 1]);
      i++;
    }
  }
  return { exePath };
}

function getFreePort() {
  return new Promise((resolve, reject) => {
    const s = net.createServer();
    s.listen(0, '127.0.0.1', () => {
      const addr = s.address();
      s.close(() => resolve(addr.port));
    });
    s.on('error', reject);
  });
}

async function waitForHttp(url, timeoutMs = 25000) {
  const start = Date.now();
  while (Date.now() - start < timeoutMs) {
    try {
      const res = await fetch(url);
      if (res.ok) return await res.json();
    } catch {
      // retry
    }
    await new Promise((r) => setTimeout(r, 200));
  }
  throw new Error(`Timeout waiting for ${url}`);
}

async function waitForCondition(fn, timeoutMs = 20000, intervalMs = 150, label = 'condition') {
  const start = Date.now();
  let lastErr = null;
  while (Date.now() - start < timeoutMs) {
    try {
      const v = await fn();
      if (v) return v;
    } catch (e) {
      lastErr = e;
    }
    await new Promise((r) => setTimeout(r, intervalMs));
  }
  throw new Error(`Timeout waiting for ${label}${lastErr ? `: ${lastErr}` : ''}`);
}

function startForegroundWatcher(logPath) {
  const watcher = path.join(ROOT, 'scripts', 'Watch-Foreground.ps1');
  return spawn(
    'powershell',
    ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', watcher, '-OutPath', logPath],
    { stdio: 'ignore', windowsHide: true }
  );
}

function checkForegroundActivations(logPath, trackedPids) {
  if (!fs.existsSync(logPath)) return { count: 0, matches: [] };
  const pidSet = new Set(trackedPids.map(Number));
  const lines = fs.readFileSync(logPath, 'utf8').split(/\r?\n/).filter(Boolean);
  const matches = [];
  for (const line of lines) {
    const m = line.match(/pid=(\d+)/i);
    if (m && pidSet.has(Number(m[1]))) matches.push(line);
  }
  return { count: matches.length, matches };
}

function forceKillPid(pid) {
  if (!pid) return;
  spawnSync('taskkill', ['/F', '/T', '/PID', String(pid)], { stdio: 'ignore', windowsHide: true });
}

function isPidAlive(pid) {
  if (!pid) return false;
  const r = spawnSync(
    'powershell',
    ['-NoProfile', '-Command', `if (Get-Process -Id ${Number(pid)} -ErrorAction SilentlyContinue) { 'ALIVE' } else { 'DEAD' }`],
    { encoding: 'utf8', windowsHide: true }
  );
  return (r.stdout || '').trim() === 'ALIVE';
}

function startEchoServer() {
  return new Promise((resolve) => {
    const server = http.createServer((req, res) => {
      res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' });
      res.end(`<!doctype html><html><head><title>Luma v2.6 Echo</title></head><body><h1>${req.url}</h1></body></html>`);
    });
    server.listen(0, '127.0.0.1', () => {
      const addr = server.address();
      resolve({ server, port: addr.port });
    });
  });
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
  await waitForHttp(`http://127.0.0.1:${cdpPort}/json/version`, 25000);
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
    () =>
      page.evaluate(() =>
        Boolean(window.__TAURI_INTERNALS__ && document.querySelector('.luma-shell'))
      ),
    20000,
    100,
    'LumaBrowse shell ready'
  );
  await page.waitForTimeout(350);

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
  await new Promise((r) => setTimeout(r, 600));
}

async function main() {
  const { exePath } = parseArgs();
  if (!fs.existsSync(exePath)) throw new Error(`Executable not found: ${exePath}`);

  const tempRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-v26-ergo-'));
  const dataDir = path.join(tempRoot, 'data');
  fs.mkdirSync(dataDir, { recursive: true });
  const fgLog = path.join(tempRoot, 'fg.log');
  const trackedPids = new Set();
  const watcher = startForegroundWatcher(fgLog);
  const echo = await startEchoServer();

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
    app = await launchApp(exePath, dataDir, trackedPids);
    const initBoot = await app.invoke('get_bootstrap_state');
    const cr = initBoot.detectedEngines.find((e) => e.family === 'chromium');
    if (!cr?.available) throw new Error('No real Chromium kernel available!');

    // Create a second profile + a JP proxy route for full coverage
    const baseCfg = initBoot.profiles[0].config;
    await app.invoke('save_profile', {
      id: 0,
      config: {
        ...baseCfg,
        name: '键盘导航实测窗口 02',
        home: `http://127.0.0.1:${echo.port}/kbd-open`,
        pages: [],
      },
      count: 1,
    });
    const jpRoute = await app.invoke('save_route', {
      input: {
        name: '东京住宅测试线',
        address: 'socks5://jpuser:JpSecretPass_26@127.0.0.1:10899',
        group: '日本线路',
        note: '冲突检测测试线',
      },
    });
    // Stamp JP geo metadata onto route directly? Wait: save_route stores empty countryCode if unprobed,
    // so let's bind a proxy and also verify proxy-webrtc-leak + os-ua-platform-fonts + kernel-version-drift (3 real conflicts!).
    await app.page.waitForTimeout(300);

    // =========================================================================
    // SUITE 1: 60-Account Single-Transaction DPAPI Batch Import UI (< 500 ms)
    // =========================================================================
    console.log('Suite 1/5: 60-Account Single-Transaction DPAPI CSV/TSV Batch Import (< 500ms)...');
    await app.page.locator('[data-nav="accounts"]').click();
    await app.page.locator('[data-testid="account-batch-import-btn"]').waitFor({ state: 'visible', timeout: 8000 });
    await app.page.locator('[data-testid="account-batch-import-btn"]').click();
    await app.page.locator('[data-testid="account-batch-modal"]').waitFor({ state: 'visible', timeout: 5000 });

    const csvLines = ['平台,网址,账号,密码,2FA密钥,绑定窗口ID,备注'];
    for (let i = 1; i <= 60; i++) {
      const idx = String(i).padStart(2, '0');
      csvLines.push(
        `${i % 2 === 0 ? 'Amazon JP' : 'TikTok Shop'},https://seller.example.test/login,batch-${idx}@lumabrowse.test,UltraBatchSecret_${idx},JBSWY3DPEHPK3PXP,${(i % 2) + 1},批量压测 ${idx}`
      );
    }
    await app.page.locator('[data-testid="account-batch-textarea"]').fill(csvLines.join('\n'));
    await app.page.waitForTimeout(250);

    const previewText = await app.page.locator('[data-testid="account-batch-preview"]').innerText();
    if (!previewText.includes('有效 60 条')) {
      throw new Error(`Batch account preview mismatch: ${previewText}`);
    }
    if (previewText.includes('UltraBatchSecret_') || previewText.includes('JBSWY3DPEHPK3PXP')) {
      throw new Error('SECURITY VIOLATION: Plaintext password or TOTP leaked into batch preview DOM!');
    }
    await snap('01-accounts-batch-import-modal.png');

    // Measure exact backend single-txn batch_save_accounts time via UI submit + direct IPC verify
    const tUiBatch = performance.now();
    await app.page.locator('[data-testid="account-batch-submit-btn"]').click();
    await app.page.locator('[data-testid="account-batch-modal"]').waitFor({ state: 'hidden', timeout: 10000 });
    const uiBatchImport60Ms = Math.round(performance.now() - tUiBatch);

    await app.page.waitForTimeout(300);
    const afterAccBoot = await app.invoke('get_bootstrap_state');
    if (afterAccBoot.accounts.length !== 60) {
      throw new Error(`Expected 60 imported accounts, got ${afterAccBoot.accounts.length}`);
    }
    // Also benchmark direct single-txn 60-account IPC (60 new accounts) to verify strict < 500ms backend speed
    const directBatchInputs = Array.from({ length: 60 }, (_, idx) => ({
      profileId: 1,
      platform: 'Shopify',
      url: 'https://admin.shopify.com/',
      username: `ipc-batch-${idx}@lumabrowse.test`,
      password: `IpcBatchSecret_${idx}`,
      totpSecret: 'JBSWY3DPEHPK3PXP',
      note: `Direct IPC ${idx}`,
    }));
    const tIpcBatch = performance.now();
    const ipcCreated = await app.invoke('batch_save_accounts', { inputs: directBatchInputs });
    const ipcBatch60Ms = Math.round(performance.now() - tIpcBatch);
    if (ipcCreated.length !== 60) throw new Error(`Direct batch_save_accounts failed: ${ipcCreated.length}`);
    if (ipcBatch60Ms >= 500) {
      throw new Error(`batch_save_accounts 60 accounts exceeded 500ms budget: ${ipcBatch60Ms}ms`);
    }

    // Verify ZERO plaintext secret leakage in DOM and public_snapshot.json
    const accDomText = await app.page.evaluate(() => document.body.innerText);
    const snapJson = fs.readFileSync(path.join(dataDir, 'public_snapshot.json'), 'utf8');
    if (
      accDomText.includes('UltraBatchSecret_') ||
      accDomText.includes('IpcBatchSecret_') ||
      snapJson.includes('UltraBatchSecret_') ||
      snapJson.includes('IpcBatchSecret_')
    ) {
      throw new Error('SECURITY VIOLATION: Batch account secret leaked to DOM or public_snapshot.json!');
    }
    const totpCheck = await app.invoke('preview_account_totp', { id: afterAccBoot.accounts[0].id });
    if (!/^\d{6}$/.test(totpCheck?.code || '')) {
      throw new Error(`Imported batch account TOTP failed: ${JSON.stringify(totpCheck)}`);
    }
    await snap('02-accounts-60-imported.png');

    report.suites.suite1_batchAccounts = {
      uiImportedCount: 60,
      uiBatchImport60Ms,
      ipcBatch60Ms,
      totalAccountsAfter: 120,
      sampleTotpCode: totpCheck.code,
      zeroSecretLeakVerified: true,
    };
    console.log('Suite 1 PASSED:', JSON.stringify(report.suites.suite1_batchAccounts));

    // =========================================================================
    // SUITE 2: SettingsPage Shortcut Recorder + Conflict Reject + Restart + ? Help Modal
    // =========================================================================
    console.log('Suite 2/5: SettingsPage Shortcut Recorder + Conflict Rejection + Persistence + ? Modal...');
    await app.page.locator('[data-nav="settings"]').click();
    await app.page.locator('[data-testid="shortcuts-settings-card"]').waitFor({ state: 'visible', timeout: 8000 });

    // Start recording `arrangeGrid`
    const arrangeSlot = app.page.locator('[data-testid="shortcut-slot-arrangeGrid"]');
    await arrangeSlot.click();

    // 2a. Bare single key 'a' MUST be rejected
    await app.page.keyboard.press('a');
    await app.page.locator('[data-testid="shortcut-recorder-error"]').waitFor({ state: 'visible', timeout: 4000 });
    const bareErrText = await app.page.locator('[data-testid="shortcut-recorder-error"]').innerText();
    if (!bareErrText.includes('组合键')) {
      throw new Error(`Bare single key error unexpected: ${bareErrText}`);
    }

    // 2b. Conflicting combo 'Ctrl+K' (owned by commandPalette) MUST be rejected
    await app.page.keyboard.press('Control+k');
    await app.page.waitForTimeout(150);
    const conflictErrText = await app.page.locator('[data-testid="shortcut-recorder-error"]').innerText();
    if (!conflictErrText.includes('冲突') || !conflictErrText.includes('Ctrl+K')) {
      throw new Error(`Conflict rejection message unexpected: ${conflictErrText}`);
    }

    // 2c. Valid unique combo 'Alt+G' MUST be accepted and persisted
    await app.page.keyboard.press('Alt+g');
    await app.page.waitForTimeout(250);
    const updatedSlotText = (await arrangeSlot.innerText()).trim();
    if (updatedSlotText !== 'Alt+G') {
      throw new Error(`Expected arrangeGrid shortcut Alt+G, got ${updatedSlotText}`);
    }
    await app.page.waitForTimeout(2100);
    await app.page.locator('[data-testid="close-behavior-group"]').scrollIntoViewIfNeeded();
    await app.page.waitForTimeout(150);
    await snap('03-settings-shortcuts-close-guard.png');

    // 2d. Trigger '?' Shortcuts Help Modal via keyboard (Shift+?) in Light Mode
    await app.page.mouse.click(20, 20);
    await app.page.keyboard.press('Shift+?');
    await app.page.locator('[data-testid="shortcuts-help-modal"]').waitFor({ state: 'visible', timeout: 5000 });
    const helpArrange = (await app.page.locator('[data-testid="help-shortcut-arrangeGrid"]').innerText()).trim();
    if (helpArrange !== 'Alt+G') {
      throw new Error(`Help modal did not reflect custom shortcut Alt+G: ${helpArrange}`);
    }
    await app.page.waitForTimeout(250);
    await snap('04-shortcuts-help-light.png');

    // Close modal, switch to Dark Mode, re-open '?' Help Modal for Dark screenshot
    await app.page.keyboard.press('Escape');
    await app.page.locator('[data-testid="shortcuts-help-modal"]').waitFor({ state: 'hidden', timeout: 4000 });
    await app.page.locator('[data-testid="topbar-theme-toggle"]').click();
    await app.page.waitForTimeout(450);
    await app.page.keyboard.press('Shift+?');
    await app.page.locator('[data-testid="shortcuts-help-modal"]').waitFor({ state: 'visible', timeout: 5000 });
    await app.page.waitForTimeout(250);
    await snap('05-shortcuts-help-dark.png');
    await app.page.keyboard.press('Escape');
    await app.page.locator('[data-testid="topbar-theme-toggle"]').click();
    await app.page.waitForTimeout(350);

    // 2e. Restart LumaBrowse.exe to verify custom shortcut persisted in redb
    await gracefulStop(app);
    app = await launchApp(exePath, dataDir, trackedPids);
    const afterRestartBoot = await app.invoke('get_bootstrap_state');
    if (afterRestartBoot.prefs.shortcuts?.arrangeGrid !== 'Alt+G') {
      throw new Error(`Custom shortcut did not persist after restart: ${JSON.stringify(afterRestartBoot.prefs.shortcuts)}`);
    }

    report.suites.suite2_shortcuts = {
      bareSingleKeyRejected: true,
      conflictRejected: conflictErrText,
      savedCustomShortcut: 'Alt+G',
      persistedAfterRestart: true,
      helpModalLightDarkVerified: true,
    };
    console.log('Suite 2 PASSED:', JSON.stringify(report.suites.suite2_shortcuts));

    // =========================================================================
    // SUITE 3: WindowsPage Full-Keyboard Flow (ArrowDown / Space / Enter / E)
    // =========================================================================
    console.log('Suite 3/5: WindowsPage Full-Keyboard Navigation (ArrowDown / Space / Enter / E)...');
    await app.page.locator('[data-nav="windows"]').click();
    await app.page.locator('tr[data-row-profile-id]').first().waitFor({ state: 'visible', timeout: 8000 });
    await app.page.mouse.click(20, 20);

    // Press ArrowDown twice -> focus second profile (id=2), Space -> toggle selection
    await app.page.keyboard.press('ArrowDown');
    await app.page.waitForTimeout(100);
    await app.page.keyboard.press('ArrowDown');
    await app.page.waitForTimeout(100);
    await app.page.keyboard.press('Space');
    await app.page.waitForTimeout(200);

    const focusedRowId = await app.page.evaluate(() =>
      document.querySelector('tr[data-kbd-focused="true"]')?.getAttribute('data-row-profile-id') || null
    );
    const bulkVisible = await app.page.locator('[data-testid="bulk-action-bar"]').isVisible();
    const bulkProbeBtnPresent = await app.page.locator('[data-testid="bulk-probe-proxies-btn"]').isVisible();
    if (!focusedRowId || !bulkVisible || !bulkProbeBtnPresent) {
      throw new Error(
        `Keyboard nav assertion failed: focusedRowId=${focusedRowId} bulkVisible=${bulkVisible} bulkProbeBtnPresent=${bulkProbeBtnPresent}`
      );
    }
    await snap('06-windows-keyboard-nav-highlight.png');

    // Press Enter to launch REAL Fingerprint-Chromium 148 for the keyboard-focused profile!
    await app.page.keyboard.press('Enter');
    const launchedSess = await waitForCondition(
      async () => {
        const b = await app.invoke('get_bootstrap_state');
        return b.running.find((r) => String(r.profileId) === String(focusedRowId)) || null;
      },
      25000,
      250,
      'keyboard Enter launched real Chromium'
    );
    trackedPids.add(launchedSess.pid);

    // Deselect bulk bar via Space, then press 'E' to jump directly into ProfileEditorPage!
    await app.page.mouse.click(20, 20);
    await app.page.keyboard.press('Space');
    await app.page.waitForTimeout(150);
    await app.page.keyboard.press('e');
    await app.page.locator('[data-testid="editor-name-input"]').waitFor({ state: 'visible', timeout: 8000 });

    report.suites.suite3_keyboardNavigation = {
      focusedRowId: Number(focusedRowId),
      spaceToggledSelection: true,
      bulkProbeProxiesButtonVisible: true,
      enterLaunchedChromiumPid: launchedSess.pid,
      eKeyOpenedEditor: true,
    };
    console.log('Suite 3 PASSED:', JSON.stringify(report.suites.suite3_keyboardNavigation));

    // =========================================================================
    // SUITE 4: ProfileEditorPage 46-Item Conflict Audit -> Auto-Align + Preset JSON
    // =========================================================================
    console.log('Suite 4/5: ProfileEditorPage 3+ Fingerprint Conflicts -> Auto-Align + Preset Import/Export...');
    // Bind custom proxy so proxy-webrtc-leak is armed
    await app.page.locator('[data-testid="editor-custom-proxy-input"]').fill('socks5://u:p@127.0.0.1:10899');
    await app.page.waitForTimeout(150);

    // Expand 46-item advanced panel
    await app.page.locator('[data-testid="fp-advanced-collapse"]').click();
    await app.page.locator('[data-testid="fp-platform-input"]').waitFor({ state: 'visible', timeout: 5000 });

    // Introduce 3 distinct real conflicts:
    // (1) OS=windows vs Platform='MacIntel' (os-ua-platform-fonts)
    await app.page.locator('[data-testid="fp-platform-input"]').fill('MacIntel');
    // (2) browserVersion='134' vs active Fingerprint-Chromium 148 (kernel-version-drift)
    await app.page.locator('[data-testid="fp-browser-version-select"]').click();
    await app.page.locator('.ant-select-item-option', { hasText: 'v134' }).click();
    // (3) Bound proxy + WebRTC='real' (proxy-webrtc-leak)
    await app.page.locator('[data-testid="fp-webrtc-select"]').click();
    await app.page.locator('.ant-select-item-option', { hasText: '真实本机' }).click();
    await app.page.waitForTimeout(250);

    const conflictCountBefore = Number(
      await app.page.locator('[data-testid="fp-audit-banner"]').getAttribute('data-conflict-count')
    );
    if (conflictCountBefore < 3) {
      throw new Error(`Expected >= 3 fingerprint conflicts, got ${conflictCountBefore}`);
    }
    await snap('07-editor-fingerprint-conflicts.png');

    // Click One-Click Auto-Align -> MUST drop to 0 conflicts!
    await app.page.locator('[data-testid="fp-auto-align-btn"]').click();
    await app.page.locator('[data-testid="fp-audit-ok"]').waitFor({ state: 'visible', timeout: 5000 });
    const platformAfter = await app.page.locator('[data-testid="fp-platform-input"]').inputValue();
    if (platformAfter !== 'Win32') {
      throw new Error(`Auto-align did not fix Platform to Win32: ${platformAfter}`);
    }

    // Test C++ noise strategy toggle (zero_noise -> balanced)
    await app.page.locator('[data-testid="noise-strategy-toggle"]', { hasText: '高兼容零噪点直通' }).locator('label').nth(1).click();
    await app.page.waitForTimeout(150);
    await app.page.locator('[data-testid="noise-strategy-toggle"]').locator('label').nth(0).click();
    await app.page.waitForTimeout(150);

    // Export sanitized preset JSON -> verify zero proxy password leakage -> import modified seed!
    await app.page.locator('[data-testid="fp-preset-export-btn"]').click();
    await app.page.locator('[data-testid="fp-preset-modal"]').waitFor({ state: 'visible', timeout: 5000 });
    const exportedPresetRaw = await app.page.locator('[data-testid="fp-preset-textarea"]').inputValue();
    if (exportedPresetRaw.includes('10899') || exportedPresetRaw.includes('JpSecretPass')) {
      throw new Error('SECURITY VIOLATION: Exported fingerprint preset leaked proxy info!');
    }
    const parsedPreset = JSON.parse(exportedPresetRaw);
    parsedPreset.fingerprint.seed = 777888999;
    await app.page.keyboard.press('Escape');
    await app.page.locator('[data-testid="fp-preset-modal"]').waitFor({ state: 'hidden', timeout: 4000 });

    await app.page.locator('[data-testid="fp-preset-import-btn"]').click();
    await app.page.locator('[data-testid="fp-preset-modal"]').waitFor({ state: 'visible', timeout: 5000 });
    await app.page.locator('[data-testid="fp-preset-textarea"]').fill(JSON.stringify(parsedPreset, null, 2));
    await app.page.locator('[data-testid="fp-preset-apply-btn"]').click();
    await app.page.locator('[data-testid="fp-preset-modal"]').waitFor({ state: 'hidden', timeout: 4000 });
    await app.page.waitForTimeout(200);
    const collapseLabel = await app.page.locator('[data-testid="fp-advanced-collapse"]').innerText();
    if (!collapseLabel.includes('777888999')) {
      throw new Error(`Imported fingerprint preset seed did not apply: ${collapseLabel}`);
    }
    await app.page.waitForTimeout(2100);
    await snap('08-editor-fingerprint-aligned-clean.png');

    report.suites.suite4_fingerprintAudit = {
      conflictCountBefore,
      conflictCountAfterAutoAlign: 0,
      platformAlignedTo: platformAfter,
      presetSanitizedExportAndImportVerified: true,
      importedSeedVerified: 777888999,
      routeIdPrepared: jpRoute.id,
    };
    console.log('Suite 4 PASSED:', JSON.stringify(report.suites.suite4_fingerprintAudit));

    // =========================================================================
    // SUITE 5: Running-Profile Close Guard Modal (Cancel / Tray / Direct Tray / Safe Exit)
    // =========================================================================
    console.log('Suite 5/5: Running-Profile Close Guard Modal (Cancel, Tray Policy, Safe Exit All)...');
    await app.page.locator('[data-nav="windows"]').click();
    await app.page.waitForTimeout(250);

    // 5a. With Chromium running & closeBehavior='ask', clicking × opens CloseGuardModal
    await app.page.locator('[data-testid="win-close-btn"]').click();
    await app.page.locator('[data-testid="close-guard-modal"]').waitFor({ state: 'visible', timeout: 5000 });
    await app.page.waitForTimeout(250);
    await snap('09-close-guard-modal.png');

    // 5b. Click Cancel -> modal closes, Chromium still alive
    await app.page.locator('[data-testid="close-guard-cancel-btn"]').click();
    await app.page.locator('[data-testid="close-guard-modal"]').waitFor({ state: 'hidden', timeout: 4000 });
    if (!isPidAlive(launchedSess.pid)) {
      throw new Error('Cancel on Close Guard killed running Chromium!');
    }

    // 5c. Click × -> Minimize to Tray -> activity logged, Chromium stays alive
    await app.page.locator('[data-testid="win-close-btn"]').click();
    await app.page.locator('[data-testid="close-guard-modal"]').waitFor({ state: 'visible', timeout: 5000 });
    await app.page.locator('[data-testid="close-guard-tray-btn"]').click();
    await app.page.locator('[data-testid="close-guard-modal"]').waitFor({ state: 'hidden', timeout: 4000 });
    await app.page.waitForTimeout(250);
    const bootAfterTray = await app.invoke('get_bootstrap_state');
    const trayLogged = bootAfterTray.activities.some((a) => a.message.includes('最小化至系统托盘'));
    if (!trayLogged || !isPidAlive(launchedSess.pid)) {
      throw new Error(`Tray minimize guard failed: trayLogged=${trayLogged} alive=${isPidAlive(launchedSess.pid)}`);
    }

    // 5d. Switch closeBehavior='tray' directly -> clicking × hides without modal & keeps Chromium alive
    await app.invoke('save_prefs', { prefs: { ...bootAfterTray.prefs, closeBehavior: 'tray' } });
    await app.page.waitForTimeout(250);
    await app.page.locator('[data-testid="win-close-btn"]').click();
    await app.page.waitForTimeout(300);
    const modalVisibleOnTrayPolicy = await app.page.locator('[data-testid="close-guard-modal"]').isVisible();
    if (modalVisibleOnTrayPolicy || !isPidAlive(launchedSess.pid)) {
      throw new Error('Direct tray policy failed!');
    }

    // 5e. Switch back to 'ask' -> click × -> click Safe Exit All -> both Chromium and LumaBrowse exit cleanly!
    const bootPreExit = await app.invoke('get_bootstrap_state');
    await app.invoke('save_prefs', { prefs: { ...bootPreExit.prefs, closeBehavior: 'ask' } });
    await app.page.waitForTimeout(250);
    await app.page.locator('[data-testid="win-close-btn"]').click();
    await app.page.locator('[data-testid="close-guard-modal"]').waitFor({ state: 'visible', timeout: 5000 });

    const appPid = app.child.pid;
    report.consoleErrors = [...app.consoleErrors];
    report.pageErrors = [...app.pageErrors];

    await app.page.locator('[data-testid="close-guard-exit-btn"]').click();
    await waitForCondition(() => !isPidAlive(launchedSess.pid) && !isPidAlive(appPid), 15000, 250, 'safe exit shutdown');
    app = null;

    report.suites.suite5_closeGuard = {
      guardModalTriggeredWithRunningProfile: true,
      cancelKeptChromiumAlive: true,
      trayMinimizeLoggedAndKeptAlive: true,
      directTrayPolicyBypassedModal: true,
      safeExitTerminatedChromiumAndManagerCleanly: true,
    };
    console.log('Suite 5 PASSED:', JSON.stringify(report.suites.suite5_closeGuard));
  } finally {
    if (app) await gracefulStop(app);
    echo.server.close();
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

  if (fg.count > 0) throw new Error(`Foreground focus stolen! ${JSON.stringify(fg.matches)}`);
  if (report.consoleErrors.length > 0 || report.pageErrors.length > 0) {
    throw new Error(`Console/Page errors: ${JSON.stringify({ c: report.consoleErrors, p: report.pageErrors })}`);
  }
  console.log(`ALL_V26_ERGONOMICS_SUITES_PASSED screenshots=${report.screenshots.length}`);
}

main().catch((err) => {
  console.error('E2E v2.6 FAILED:', err);
  process.exit(1);
});
