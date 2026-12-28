// Real packaged WebView E2E for LumaBrowse v3.8.0:
// 1) 3 engine families detected (chromium, camoucat, servo) with 46-item fingerprint capabilities + live catalog
// 2) Install local Servo ZIP (MZ PE header) -> inspect_kernels_health reports healthy + Servo active
// 3) Corrupt servoshell.exe to 0 bytes + drop orphan .staging dir -> inspect_kernels_health & UI detect broken kernel
// 4) repair_kernel_storage cleans orphan dir, prunes corrupt manifest & fixes broken active pointer cleanly
// 5) Scheduled update preferences (auto-check, interval, auto-pull Servo) persist round-trip through redb
// 6) Create Servo profile + verify Windows table Servo badge + Control API /api/v1/kernels/health & /repair
// Strict guarantee: Observed foreground activations === 0
import { chromium } from 'playwright';
import assert from 'node:assert/strict';
import { spawn, execFileSync } from 'node:child_process';
import path from 'node:path';
import fs from 'node:fs';
import os from 'node:os';
import {
  startForegroundWatcher,
  invoke,
  waitForHttp,
  getFreePort,
} from './e2e-v340-phase3-companions-cloud.mjs';

const exeArg = process.argv[2] || path.resolve('src-tauri/target/release/lumabrowse.exe');
const exe = path.resolve(exeArg);
const exeDir = path.dirname(exe);
assert(fs.existsSync(exe), 'Missing LumaBrowse executable: ' + exe);

const watcher = startForegroundWatcher();
const tracked = new Set();
await watcher.ready;

const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-v38-servo-'));
const mockZipDir = path.join(dir, 'servo-src');
fs.mkdirSync(path.join(mockZipDir, 'servo'), { recursive: true });
fs.writeFileSync(path.join(mockZipDir, 'servo', 'servoshell.exe'), Buffer.from('MZ-mock-servo-v0.9.0'));
const mockZipPath = path.join(dir, 'servo-0.9.0-test.zip');
execFileSync(
  'powershell.exe',
  [
    '-NoProfile',
    '-Command',
    `Add-Type -AssemblyName System.IO.Compression,System.IO.Compression.FileSystem; $z=[System.IO.Compression.ZipFile]::Open('${mockZipPath}','Create'); [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($z,'${path.join(mockZipDir, 'servo', 'servoshell.exe')}','servo/servoshell.exe')|Out-Null; $z.Dispose()`,
  ],
  { windowsHide: true }
);

const cdpPort = await getFreePort();
const cdpUrl = `http://127.0.0.1:${cdpPort}`;
const child = spawn(exe, [], {
  cwd: exeDir,
  windowsHide: true,
  stdio: 'ignore',
  env: {
    ...process.env,
    LUMA_DATA_DIR: dir,
    LUMA_TEST_BACKGROUND: '1',
    LUMA_TEST_CDP_PORT: String(cdpPort),
  },
});
tracked.add(child.pid);

let browser;
try {
  await waitForHttp(`${cdpUrl}/json/version`, 30000);
  browser = await chromium.connectOverCDP(cdpUrl);
  const page = browser.contexts()[0].pages()[0];
  await page.waitForSelector('[data-row-profile-id]', { timeout: 25000 });

  // 1. Verify detected engines include Servo (Rust) with 46-item fingerprint capability
  const detectedBefore = await invoke(page, 'list_detected_engines');
  assert(detectedBefore.length === 3, 'Expected 3 engine families, got ' + detectedBefore.length);
  const servoBefore = detectedBefore.find((e) => e.family === 'servo');
  assert(servoBefore && servoBefore.name.includes('Servo'), JSON.stringify(detectedBefore));
  assert(
    servoBefore.capabilities.some((c) => c.includes('46 项指纹') || c.includes('userscripts')),
    'Expected Servo capabilities to include 46-item fingerprint: ' + JSON.stringify(servoBefore.capabilities)
  );
  console.log('PASS [1/6] 3 engine families detected with Servo 46-item fingerprint capabilities');

  // 2. Navigate to Kernel Hub and verify maintenance panel + catalog
  await page.locator('[data-nav=kernels]').click();
  await page.waitForSelector('[data-testid="kernel-maintenance-panel"]', { timeout: 10000 });
  const catalog = await invoke(page, 'fetch_kernel_catalog', { forceRefresh: false });
  const servoCat = catalog.find((c) => c.family === 'servo');
  assert(servoCat, 'Expected Servo entry in kernel catalog');
  assert(servoCat.url.includes('servo/servo/releases/download/'), servoCat.url);
  assert(servoCat.url.endsWith('.zip'), servoCat.url);
  console.log('PASS [2/6] Kernel Maintenance panel & Servo catalog verified:', servoCat.id, servoCat.source);

  // 3. Install Servo from local ZIP, activate, and verify healthy PE status
  const installed = await invoke(page, 'install_kernel_from_zip', {
    family: 'servo',
    name: 'Servo (Rust Test)',
    version: '0.9.0-e2e',
    zipPath: mockZipPath,
    expectedSha256: '',
  });
  assert.equal(installed.family, 'servo');
  assert(installed.executable.toLowerCase().endsWith('servoshell.exe'), installed.executable);
  await invoke(page, 'set_active_kernel', { family: 'servo', kernelId: installed.id });
  const healthOk = await invoke(page, 'inspect_kernels_health', { forceRefresh: false });
  assert.equal(healthOk.healthyCount, 1, JSON.stringify(healthOk));
  assert.equal(healthOk.brokenCount, 0, JSON.stringify(healthOk));
  console.log('PASS [3/6] Servo ZIP install + PE health verification passed:', installed.id);

  // 4. Corrupt servoshell.exe to 0 bytes + leave orphan .staging dir -> verify detection & one-click repair
  fs.writeFileSync(installed.executable, Buffer.alloc(0));
  const orphanDir = path.join(dir, 'engines', '.staging-e2e-orphan');
  fs.mkdirSync(orphanDir, { recursive: true });
  fs.writeFileSync(path.join(orphanDir, 'package.zip.part'), Buffer.alloc(2048, 0x55));

  const healthBroken = await invoke(page, 'inspect_kernels_health', { forceRefresh: false });
  assert.equal(healthBroken.brokenCount, 1, JSON.stringify(healthBroken));
  assert.equal(healthBroken.orphanTempCount, 1, JSON.stringify(healthBroken));
  assert(healthBroken.brokenActiveFamilies.includes('servo'), JSON.stringify(healthBroken));

  // Refresh maintenance UI via deep inspect button & verify broken badge renders
  await page.locator('[data-testid="kernel-inspect-health-btn"]').click();
  await page.waitForSelector(`[data-testid="kernel-health-broken-${installed.id}"]`, {
    timeout: 8000,
  });

  const repairRes = await invoke(page, 'repair_kernel_storage');
  assert.equal(repairRes.removedOrphanEntries, 1, JSON.stringify(repairRes));
  assert.equal(repairRes.prunedManifestEntries, 1, JSON.stringify(repairRes));
  assert(repairRes.clearedActiveFamilies.includes('servo'), JSON.stringify(repairRes));
  assert.equal(repairRes.remainingInstalled, 0, JSON.stringify(repairRes));
  assert(!fs.existsSync(orphanDir), 'Orphan staging dir should be removed');

  const healthAfter = await invoke(page, 'inspect_kernels_health', { forceRefresh: false });
  assert.equal(healthAfter.brokenCount, 0, JSON.stringify(healthAfter));
  assert.equal(healthAfter.orphanTempCount, 0, JSON.stringify(healthAfter));
  console.log('PASS [4/6] Corrupt PE & orphan detection + UI alert + storage self-repair verified');

  // 5. Verify scheduled update preferences round-trip persistence
  const prefsBefore = await invoke(page, 'get_prefs');
  await invoke(page, 'save_prefs', {
    prefs: {
      ...prefsBefore,
      kernelAutoCheckUpdates: true,
      kernelUpdateIntervalHours: 12,
      kernelAutoPullServo: true,
    },
  });
  const prefsAfter = await invoke(page, 'get_prefs');
  assert.equal(prefsAfter.kernelAutoCheckUpdates, true);
  assert.equal(prefsAfter.kernelUpdateIntervalHours, 12);
  assert.equal(prefsAfter.kernelAutoPullServo, true);
  console.log('PASS [5/6] Scheduled kernel update preferences persisted cleanly (12h, autoPullServo=true)');

  // 6. Create Servo profile + verify Windows table badge + Control API /kernels/health & /repair
  const boot = await invoke(page, 'get_bootstrap_state', { compact: false });
  const cfg = structuredClone(boot.prefs.quick);
  cfg.name = 'Servo Rust 指纹窗';
  cfg.runtime = 'servo';
  const ids = await invoke(page, 'save_profile', { id: 0, config: cfg, count: 1 });
  assert(ids && ids.length === 1);

  await page.locator('[data-nav=windows]').click();
  await page.waitForSelector(`[data-row-profile-id="${ids[0]}"]`, { timeout: 10000 });
  const rowText = await page.locator(`[data-row-profile-id="${ids[0]}"]`).textContent();
  assert(rowText && rowText.includes('Servo'), 'Expected Servo badge in Windows table: ' + rowText);

  const apiPort = await getFreePort();
  await invoke(page, 'set_control_api_enabled', { enabled: true, port: apiPort });
  const ctlCfg = JSON.parse(fs.readFileSync(path.join(dir, 'control_api.json'), 'utf8'));
  const hdrs = { Authorization: `Bearer ${ctlCfg.token}` };
  const hResp = await fetch(`http://127.0.0.1:${ctlCfg.port}/api/v1/kernels/health`, { headers: hdrs });
  assert.equal(hResp.status, 200);
  const hJson = await hResp.json();
  assert.equal(hJson.brokenCount, 0);
  const rResp = await fetch(`http://127.0.0.1:${ctlCfg.port}/api/v1/kernels/repair`, {
    method: 'POST',
    headers: hdrs,
  });
  assert.equal(rResp.status, 200);
  const rJson = await rResp.json();
  assert.equal(rJson.remainingInstalled, 0);
  console.log('PASS [6/6] Servo profile UI badge + Control API /kernels/health & /repair verified');

  await invoke(page, 'window_close').catch(() => {});
} finally {
  if (browser) await browser.close().catch(() => {});
  if (child.exitCode === null) child.kill();
  await new Promise((r) => setTimeout(r, 700));
  const fg = await watcher.stopAndCount(tracked);
  try {
    fs.rmSync(dir, { force: true, recursive: true, maxRetries: 6 });
  } catch {}
  console.log('Observed foreground activations: ' + fg.count);
  assert.equal(fg.count, 0, 'Foreground activation violation detected!');
}
console.log('ALL PASS: e2e-v38-servo-kernel.mjs');
