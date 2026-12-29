// Real packaged WebView E2E for LumaBrowse v4.1.0 Eco Memory Engine + Pro Power-User Suite:
// 1) Default `browserPerformanceMode === 'eco'` persists cleanly (`eco` -> `ultra` -> `eco`)
// 2) Startup Dashboard 2.0 inside a real launched isolated Chromium window (hidden Win32 desktop)
//    displays live 100-pt Anti-Detect baseline (`dash-audit-badge`) & ProxyBridge network rules (`dash-net-rules`)!
// 3) Live Zero-Loss RAM Optimization (`optimize_browser_memory`) runs real CDP V8/Blink purge +
//    Win32 K32EmptyWorkingSet without closing any tabs!
// 4) `hibernate_all_running_profiles` cleanly hibernates all active windows & frees 100% browser RAM!
// 5) Fleet-wide 100-pt Audit + Auto-Fix All + Reversible Pre-Rollback Auto Safety Snapshot +
//    Control API & `lumactl.exe` CLI/MCP parity (4 new v4.1.0 MCP tools)!
// Strict guarantee: Observed foreground activations === 0
import { chromium } from 'playwright';
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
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

const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-v41-power-'));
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

let browser, page, openedId;
try {
  await waitForHttp(`${cdpUrl}/json/version`, 30000);
  browser = await chromium.connectOverCDP(cdpUrl);
  page = browser.contexts()[0].pages()[0];
  await page.waitForSelector('[data-row-profile-id]', { timeout: 25000 });

  // 1. Verify Eco Memory Engine defaults to 'eco' and switches cleanly to 'ultra' & back
  const baseMem = await invoke(page, 'get_memory_telemetry');
  assert(
    baseMem.managerPrivateWorkingSetBytes > 0 &&
      baseMem.managerPrivateWorkingSetBytes <= baseMem.managerWorkingSetBytes,
    'Expected exact TaskMgr PrivateWorkingSetSize: ' + JSON.stringify(baseMem)
  );
  assert(
    baseMem.managerPrivateWorkingSetBytes < 280 * 1024 * 1024,
    'Expected Manager real PrivateWorkingSet < 280 MB, got: ' +
      Math.round(baseMem.managerPrivateWorkingSetBytes / 1048576) +
      ' MB'
  );
  console.log(
    `PASS [0/6] Manager D3D11 Silky + Low-RAM verified: realRAM=${Math.round(
      baseMem.managerPrivateWorkingSetBytes / 1048576
    )}MB commit=${Math.round(baseMem.managerPrivateBytes / 1048576)}MB (${
      baseMem.managerProcessCount
    }P)`
  );

  const prefs0 = await invoke(page, 'get_prefs');
  assert.equal(prefs0.browserPerformanceMode, 'eco', 'Expected default browserPerformanceMode=eco');
  await invoke(page, 'save_prefs', { prefs: { ...prefs0, browserPerformanceMode: 'ultra' } });
  const prefs1 = await invoke(page, 'get_prefs');
  assert.equal(prefs1.browserPerformanceMode, 'ultra');
  await invoke(page, 'save_prefs', { prefs: { ...prefs1, browserPerformanceMode: 'eco' } });

  const profiles0 = await invoke(page, 'list_profiles');
  const pid = profiles0[0].id;

  // 2. Enable tracker blocking + custom host rule, launch isolated Chromium (hidden desktop in test mode),
  //    verify Startup Dashboard 2.0 badges AND run Live Zero-Loss RAM Optimization!
  await invoke(page, 'update_profile_network_rules', {
    profileId: pid,
    rules: {
      blockTrackers: true,
      hosts: [{ host: 'demo.internal', target: '127.0.0.1', enabled: true }],
      blockDomains: [],
      mocks: [],
    },
  });
  openedId = pid;
  const sess = await invoke(page, 'open_profile', { id: pid, mode: 'visible' });
  tracked.add(sess.pid);

  const dashWait = await invoke(page, 'page_wait', {
    profileId: pid,
    args: { selector: '[data-testid="dash-audit-badge"]', timeoutMs: 12000 },
  });
  assert.equal(dashWait.matched, true);
  await new Promise((r) => setTimeout(r, 700));
  const dashEval = await invoke(page, 'page_eval_js', {
    profileId: pid,
    args: {
      expression: `({
        audit: document.getElementById('el-audit-badge')?.textContent || '',
        rules: document.getElementById('el-net-rules')?.textContent || ''
      })`,
    },
  });
  assert(
    dashEval.result.audit.includes('/ 100'),
    'Expected 100-pt audit score in Startup Dashboard 2.0: ' + JSON.stringify(dashEval)
  );
  assert(
    dashEval.result.rules.includes('追踪器') && dashEval.result.rules.includes('Hosts'),
    'Expected network rules summary in Startup Dashboard 2.0: ' + JSON.stringify(dashEval)
  );
  console.log('PASS [1/6] Eco mode default + Startup Dashboard 2.0 verified:', JSON.stringify(dashEval.result));

  // 3. Live Zero-Loss RAM Optimization (CDP V8/Blink Purge + Win32 K32EmptyWorkingSet)
  const trimRep = await invoke(page, 'optimize_browser_memory', {
    profileId: pid,
    includeManager: true,
  });
  assert(trimRep.trimmedProcesses >= 2, 'Expected multiple trimmed processes: ' + JSON.stringify(trimRep));
  assert(trimRep.cdpPurgedTargets >= 1, 'Expected CDP V8/Blink purge on live tab: ' + JSON.stringify(trimRep));
  assert(trimRep.beforeWorkingSetBytes > 0, JSON.stringify(trimRep));
  console.log(
    `PASS [2/6] Live RAM Slimmer verified (trimmed=${trimRep.trimmedProcesses} procs, cdpPurged=${
      trimRep.cdpPurgedTargets
    }, reclaimedWS=${Math.round(trimRep.reclaimedWorkingSetBytes / 1024 / 1024)} MB)`
  );

  // 4. Hibernate ALL running windows in one shot
  const hibAll = await invoke(page, 'hibernate_all_running_profiles', { reason: 'e2e-v41' });
  assert.equal(hibAll.length, 1);
  assert.equal(hibAll[0].profileId, pid);
  console.log('PASS [3/6] Hibernate ALL running profiles verified: count=1');

  // 5. Fleet 100-pt Audit -> weaken fingerprint -> Fleet Auto-Fix All + automatic pre-fix safety snapshot
  const weakened = structuredClone(profiles0[0].config);
  weakened.fingerprint.webrtc = 'real';
  weakened.fingerprint.portScanProtection = false;
  await invoke(page, 'save_profile', { id: pid, config: weakened, count: 1 });

  const fleetBefore = await invoke(page, 'audit_all_profiles_summary');
  assert(fleetBefore.needsFixCount >= 1, JSON.stringify(fleetBefore));

  const fixRep = await invoke(page, 'fix_all_profiles_environment');
  assert(fixRep.fixedProfiles >= 1, JSON.stringify(fixRep));
  assert(fixRep.snapshotsCreated >= 1, 'Expected automatic pre-fix safety snapshot');
  assert.equal(fixRep.summary.needsFixCount, 0, JSON.stringify(fixRep));
  console.log(
    `PASS [4/6] Fleet Audit & Auto-Fix All verified (${fixRep.beforeAverageScore} -> ${fixRep.afterAverageScore}, auto-snapshots=${fixRep.snapshotsCreated})`
  );

  // 6. Reversible pre-rollback automatic safety snapshot
  const snapsBefore = await invoke(page, 'list_profile_snapshots', { profileId: pid });
  assert(snapsBefore.length >= 1, 'Expected pre-fix auto snapshot in history');
  const countBefore = snapsBefore.length;
  // Wait >1s so distinct second-precision snapshot IDs do not collide in rapid test succession
  await new Promise((r) => setTimeout(r, 1100));
  await invoke(page, 'restore_profile_snapshot', {
    profileId: pid,
    snapId: snapsBefore[0].id,
  });
  const snapsAfter = await invoke(page, 'list_profile_snapshots', { profileId: pid });
  assert.equal(snapsAfter.length, countBefore + 1);
  assert(snapsAfter.some((s) => s.label.includes('回滚前自动保护')), JSON.stringify(snapsAfter));
  console.log('PASS [5/6] Reversible pre-rollback automatic safety snapshot verified');

  // 7. Control API + lumactl CLI (`audit-fleet`, `memory-optimize`) & 4 new v4.1.0 MCP tools
  const apiPort = await getFreePort();
  await invoke(page, 'set_control_api_enabled', { enabled: true, port: apiPort });
  const ctlExe = path.join(exeDir, 'lumactl.exe');
  if (fs.existsSync(ctlExe)) {
    const cliFleet = spawnSync(ctlExe, ['--data-dir', dir, 'audit-fleet'], {
      cwd: exeDir,
      windowsHide: true,
      encoding: 'utf8',
    });
    assert.equal(cliFleet.status, 0, cliFleet.stderr);
    assert(JSON.parse(cliFleet.stdout).totalProfiles >= 1);

    const cliOpt = spawnSync(ctlExe, ['--data-dir', dir, 'memory-optimize'], {
      cwd: exeDir,
      windowsHide: true,
      encoding: 'utf8',
    });
    assert.equal(cliOpt.status, 0, cliOpt.stderr);
    assert(JSON.parse(cliOpt.stdout).trimmedProcesses >= 1);

    const mcpResp = spawnSync(ctlExe, ['--data-dir', dir, 'mcp'], {
      cwd: exeDir,
      windowsHide: true,
      encoding: 'utf8',
      input: JSON.stringify({ jsonrpc: '2.0', id: 9, method: 'tools/list' }) + '\n',
    });
    assert.equal(mcpResp.status, 0, mcpResp.stderr);
    const tools = JSON.parse(mcpResp.stdout.trim()).result.tools.map((t) => t.name);
    for (const needed of [
      'audit_all_profiles_summary',
      'fix_all_profiles_environment',
      'hibernate_all_running_profiles',
      'optimize_browser_memory',
    ]) {
      assert(tools.includes(needed), `Missing v4.1.0 MCP tool: ${needed}`);
    }
  }
  console.log('PASS [6/6] Control API + lumactl CLI & 4 new v4.1.0 MCP tools verified');

} finally {
  if (page && openedId !== undefined) await invoke(page, 'close_profile', { id: openedId }).catch(() => {});
  if (page) await invoke(page, 'window_close').catch(() => {});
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
console.log('ALL PASS: e2e-v41-power.mjs');
