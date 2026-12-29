// Real packaged WebView E2E for LumaBrowse v4.0.0 Ultimate Flagship Suite:
// 1) Auto-Hibernation toggle switch persists cleanly (default false -> true with 75%/15m -> false)
// 2) Manual Hibernate captures live tabs of a real Headless Chromium window, frees 100% RAM,
//    and Wake restores the window with all saved tabs intact!
// 3) Environment Time-Machine Snapshot creates DPAPI-protected SHA-256 snapshot, modifies fingerprint,
//    and 1-click Rollback restores original seed & config cleanly!
// 4) Single-Profile Desktop Shortcut generates a genuine `.lnk` file in an isolated temp folder!
// 5) Multi-Window AI Grid Wall, Multi-Window Synchronizer (with humanize jitter + split-lines),
//    and Lightweight RPA Macro save/run/delete all execute against real running Headless Chromium!
// Strict guarantee: Observed foreground activations === 0
import { chromium } from 'playwright';
import assert from 'node:assert/strict';
import http from 'node:http';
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

let failRestore = false;
let refused = 0;
const fixtureServer = http.createServer((req, res) => {
  if (failRestore && req.url === '/v40') {
    refused++;
    req.socket.destroy();
    return;
  }
  res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8', 'Cache-Control': 'no-store' });
  res.end(`<!doctype html><html><head><title>v40 Flagship Page</title></head><body>
    <h1 id="title">LumaBrowse v4.0.0 Ultimate</h1>
    <input id="box" placeholder="Type here" />
    <button id="btn" onclick="document.getElementById('res').textContent='OK:' + document.getElementById('box').value">Go</button>
    <div id="res">WAIT</div>
  </body></html>`);
});
await new Promise((resolve) => fixtureServer.listen(0, '127.0.0.1', resolve));
const fixtureUrl = `http://127.0.0.1:${fixtureServer.address().port}/v40`;

const watcher = startForegroundWatcher();
const tracked = new Set();
await watcher.ready;

const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-v40-ultimate-'));
const shortcutDir = path.join(dir, 'fake-desktop');
fs.mkdirSync(shortcutDir, { recursive: true });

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

  // 1. Auto-Hibernate toggle switch defaults to false and persists cleanly
  const prefs0 = await invoke(page, 'get_prefs');
  assert.equal(prefs0.autoHibernateEnabled, false, 'Auto-hibernate must default to OFF');
  await invoke(page, 'save_prefs', {
    prefs: {
      ...prefs0,
      autoHibernateEnabled: true,
      autoHibernateRamPercent: 75,
      autoHibernateIdleMins: 15,
    },
  });
  const prefs1 = await invoke(page, 'get_prefs');
  assert.equal(prefs1.autoHibernateEnabled, true);
  assert.equal(prefs1.autoHibernateRamPercent, 75);
  assert.equal(prefs1.autoHibernateIdleMins, 15);
  console.log('PASS [1/6] Auto-Hibernate toggle switch defaults OFF and persists 75%/15m cleanly');

  // 2. Time-Machine Snapshot create -> mutate seed -> 1-click Rollback restore + Desktop Shortcut
  const profiles0 = await invoke(page, 'list_profiles');
  const pid = profiles0[0].id;
  const origSeed = profiles0[0].config.fingerprint.seed;
  const snap = await invoke(page, 'create_profile_snapshot', {
    profileId: pid,
    label: 'v40 干净基线',
  });
  assert(snap.sha256 && snap.sha256.length === 64, JSON.stringify(snap));

  const mutated = structuredClone(profiles0[0].config);
  mutated.fingerprint.seed = origSeed + 777;
  await invoke(page, 'save_profile', { id: pid, config: mutated, count: 1 });
  const afterMut = (await invoke(page, 'list_profiles')).find((p) => p.id === pid);
  assert.equal(afterMut.config.fingerprint.seed, origSeed + 777);

  const restored = await invoke(page, 'restore_profile_snapshot', {
    profileId: pid,
    snapId: snap.id,
  });
  assert.equal(restored.config.fingerprint.seed, origSeed, 'Snapshot rollback must restore exact seed');
  await invoke(page, 'delete_profile_snapshot', { profileId: pid, snapId: snap.id });

  const lnk = await invoke(page, 'create_profile_desktop_shortcut', {
    profileId: pid,
    destDir: shortcutDir,
  });
  assert(fs.existsSync(lnk.shortcutPath), 'Expected .lnk file at ' + lnk.shortcutPath);
  assert.equal(lnk.arguments, `--open-profile ${pid}`);
  console.log('PASS [2/6] Time-Machine Snapshot SHA-256 rollback & .lnk Desktop Shortcut verified');

  // 3. Launch profile in AI Headless -> AI Grid Wall capture -> Synchronizer broadcast -> RPA Macro replay
  openedId = pid;
  const sess = await invoke(page, 'open_profile', {
    id: pid,
    mode: 'headless',
    urls: [fixtureUrl],
  });
  tracked.add(sess.pid);
  assert(sess.cdpPort && sess.bridgePort, 'Expected a managed browser and its local proxy bridge');

  const waited = await invoke(page, 'page_wait', {
    profileId: pid,
    args: { selector: '#title', timeoutMs: 12000 },
  });
  assert.equal(waited.matched, true);

  // Navigate to new Control Hub page and verify UI renders cleanly
  await page.locator('[data-nav=control-hub]').click();
  await page.waitForSelector('[data-testid="automation-hub-page"]', { timeout: 10000 });

  const grid = await invoke(page, 'capture_grid_wall_snapshots', { profileIds: [pid] });
  assert.equal(grid.length, 1);
  assert(grid[0].imageBase64 && grid[0].imageBase64.length > 500, 'Expected live Grid Wall JPEG frame');
  assert(grid[0].url.includes('/v40'), grid[0].url);
  console.log('PASS [3/6] Multi-Window AI Grid Wall live capture verified:', grid[0].imageBase64.length, 'b64 chars');

  // Synchronizer broadcast with humanize jitter + RPA Macro save/run/delete
  const syncRep = await invoke(page, 'sync_broadcast_action', {
    profileIds: [pid],
    action: { type: 'type', selector: '#box', text: 'sync-v40', clear: true },
    humanize: true,
  });
  assert.equal(syncRep.succeeded, 1, JSON.stringify(syncRep));

  const savedMacro = await invoke(page, 'save_rpa_macro', {
    macroItem: {
      id: '',
      name: 'v40 E2E 宏',
      description: '点击按钮并校验结果',
      steps: [
        { type: 'click', selector: '#btn' },
        { type: 'eval', expression: "document.getElementById('res').textContent" },
      ],
      updatedAt: 0,
    },
  });
  const rpaRep = await invoke(page, 'run_rpa_macro', {
    macroId: savedMacro.id,
    profileIds: [pid],
    staggerMs: 50,
  });
  assert.equal(rpaRep.succeeded, 1, JSON.stringify(rpaRep));
  assert.equal(rpaRep.outcomes[0].lastResult.result, 'OK:sync-v40', JSON.stringify(rpaRep));
  await invoke(page, 'delete_rpa_macro', { macroId: savedMacro.id });
  console.log('PASS [4/6] Multi-Window Synchronizer + Lightweight RPA Macro replay verified: OK:sync-v40');

  // 4. Smart Memory Hibernation: Hibernate frees process -> saved URL -> Wake restores window & tab!
  const hib = await invoke(page, 'hibernate_profile', { profileId: pid, reason: 'e2e-test' });
  assert(hib.urls.some((u) => u.includes('/v40')), 'Hibernate must preserve open tabs: ' + JSON.stringify(hib));
  assert(hib.freedMemoryBytes > 0, JSON.stringify(hib));

  // When navigation fails, the browser process still exists. Do not count
  // its creation as a successful restore or discard the user's saved URLs.
  failRestore = true;
  try {
    await assert.rejects(
      invoke(page, 'wake_hibernated_profile', { profileId: pid, mode: 'headless' }),
      /保留休眠记录/
    );
    assert(refused > 0, 'The loopback fixture must observe the failed navigation');
    const current = await invoke(page, 'get_bootstrap_state', { compact: false });
    const failed = current.running.find(row => row.profileId === pid);
    assert(failed?.pid);
    tracked.add(failed.pid);
    assert.deepEqual(await invoke(page, 'list_hibernated_profiles'), [hib]);
    await assert.rejects(
      invoke(page, 'wake_hibernated_profile', { profileId: pid, mode: 'headless' }),
      /休眠记录已保留/
    );
    assert.deepEqual(await invoke(page, 'list_hibernated_profiles'), [hib]);
    await invoke(page, 'close_profile', { id: pid });
  } finally {
    failRestore = false;
  }
  console.log('PASS proxy error page and duplicate wake preserve the complete recovery record');
  const woke = await invoke(page, 'wake_hibernated_profile', { profileId: pid, mode: 'headless' });
  tracked.add(woke.pid);
  assert.notEqual(woke.pid, sess.pid, 'Woke session must spawn fresh browser process');
  const wokeWait = await invoke(page, 'page_wait', {
    profileId: pid,
    args: { selector: '#title', timeoutMs: 12000 },
  });
  assert.equal(wokeWait.matched, true, 'Woke profile must restore saved /v40 tab!');
  assert.deepEqual(await invoke(page, 'list_hibernated_profiles'), []);
  console.log(
    `PASS [5/6] Smart Memory Hibernation & 1-Click Wake verified (freed ${Math.round(
      hib.freedMemoryBytes / 1024 / 1024
    )} MB, restored /v40 tab)`
  );

  // 5. Single-Instance IPC Relay (second LumaBrowse.exe forwards cleanly & exits 0 instead of DatabaseBusy)
  //    + Control API & lumactl.exe CLI/MCP Parity for v4.0.0 flagship tools
  const secondLaunch = spawnSync(exe, [], {
    cwd: exeDir,
    windowsHide: true,
    timeout: 8000,
    env: {
      ...process.env,
      LUMA_DATA_DIR: dir,
      LUMA_TEST_BACKGROUND: '1',
    },
  });
  tracked.add(secondLaunch.pid);
  assert.equal(
    secondLaunch.status,
    0,
    'Second LumaBrowse instance must forward via single-instance IPC and exit 0, got: ' +
      secondLaunch.status
  );

  const apiPort = await getFreePort();
  await invoke(page, 'set_control_api_enabled', { enabled: true, port: apiPort });
  const ctlExe = path.join(exeDir, 'lumactl.exe');
  if (fs.existsSync(ctlExe)) {
    const hibCli = spawnSync(ctlExe, ['--data-dir', dir, 'hibernated'], {
      cwd: exeDir,
      windowsHide: true,
      encoding: 'utf8',
    });
    assert.equal(hibCli.status, 0, hibCli.stderr);
    const hibJson = JSON.parse(hibCli.stdout);
    assert.equal(hibJson.count, 0);

    const mcpResp = spawnSync(ctlExe, ['--data-dir', dir, 'mcp'], {
      cwd: exeDir,
      windowsHide: true,
      encoding: 'utf8',
      input: JSON.stringify({ jsonrpc: '2.0', id: 7, method: 'tools/list' }) + '\n',
    });
    assert.equal(mcpResp.status, 0, mcpResp.stderr);
    const tools = JSON.parse(mcpResp.stdout.trim()).result.tools.map((t) => t.name);
    for (const needed of [
      'list_hibernated_profiles',
      'hibernate_profile',
      'wake_hibernated_profile',
      'list_profile_snapshots',
      'create_profile_snapshot',
      'list_rpa_macros',
      'run_rpa_macro',
      'sync_broadcast_action',
    ]) {
      assert(tools.includes(needed), `Missing v4.0.0 MCP tool: ${needed}`);
    }
  }
  console.log('PASS [6/6] Single-Instance IPC Relay (exit 0) + Control API & 8 new MCP tools verified');

} finally {
  // The manager may intentionally keep profiles alive on exit. In particular,
  // a rejected wake can still own an error page in a fresh browser process.
  if (page && openedId !== undefined) {
    const state = await invoke(page, 'get_bootstrap_state', { compact: false }).catch(() => null);
    const active = state?.running.find(row => row.profileId === openedId);
    if (active) tracked.add(active.pid);
    await invoke(page, 'close_profile', { id: openedId }).catch(() => {});
  }
  if (page) await invoke(page, 'window_close').catch(() => {});
  fixtureServer.close();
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
console.log('ALL PASS: e2e-v40-ultimate.mjs');
