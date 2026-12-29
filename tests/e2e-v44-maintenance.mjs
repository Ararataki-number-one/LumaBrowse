// Packaged WebView2 + real Chromium session. No desktop input or external sites.
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { chromium } from 'playwright';

const artifacts = fs.realpathSync(path.join(import.meta.dirname, '../artifacts'));
const exe = path.resolve(process.argv[2] || path.join(artifacts,
  'release-v4.4.0/LumaBrowse-v4.4.0-Windows-x64/LumaBrowse.exe'));
const cwd = path.dirname(exe);
const ctl = path.join(cwd, 'lumactl.exe');
assert(fs.existsSync(exe) && fs.existsSync(ctl));
const dir = fs.mkdtempSync(path.join(artifacts, 'v440-ui-'));
process.env.LUMA_QA_ROOT = process.env.TEMP = process.env.TMP = dir;
const { getFreePort, startForegroundWatcher, invoke, waitForCondition, waitForHttp } =
  await import('./e2e-v340-phase3-companions-cloud.mjs');
const watcher = startForegroundWatcher();
const tracked = new Set();
const run = (args, input) => {
  const child = spawnSync(ctl, ['--data-dir', dir, ...args], {
    input, cwd, windowsHide: true, encoding: 'utf8', timeout: 35000,
  });
  tracked.add(child.pid);
  assert.equal(child.status, 0, child.stderr);
  return JSON.parse(child.stdout);
};
function mcp(name, args = {}) {
  const msg = { jsonrpc: '2.0', id: 1, method: name ? 'tools/call' : 'tools/list' };
  if (name) msg.params = { name, arguments: args };
  const { result, error } = run(['mcp'], JSON.stringify(msg) + '\n');
  assert(!error, JSON.stringify(error));
  if (!name) return result.tools.map((t) => t.name);
  const value = result.content[0].text;
  return result.isError ? { error: value } : JSON.parse(value);
}

let app, browser, page, id;
try {
  await watcher.ready;
  const port = await getFreePort();
  const url = 'http://127.0.0.1:' + port;
  app = spawn(exe, [], {
    cwd, windowsHide: true, stdio: 'ignore',
    env: { ...process.env, LUMA_DATA_DIR: dir, LUMA_TEST_CDP_PORT: String(port),
      LUMA_BACKGROUND_TEST: '1', LUMA_TEST_BACKGROUND: '1' },
  });
  tracked.add(app.pid);
  await waitForHttp(url + '/json/version');
  browser = await chromium.connectOverCDP(url);
  page = browser.contexts()[0].pages()[0];
  page.setDefaultTimeout(12000);
  const errors = [];
  page.on('pageerror', (err) => errors.push(err.message));
  const ui = (key) => page.getByTestId(key);
  await page.waitForSelector('[data-row-profile-id]');
  const boot = await invoke(page, 'get_bootstrap_state', { compact: false });
  id = boot.profiles[0].id;
  const others = await invoke(page, 'save_profile', {
    id: 0, count: 5, config: { ...boot.prefs.quick, name: 'Neighbor', proxy: '' },
  });
  for (const n of others) await page.locator(`[data-row-profile-id="${n}"]`).waitFor();
  const apiPort = await getFreePort();
  await invoke(page, 'set_control_api_enabled', { enabled: true, port: apiPort });
  const { token } = JSON.parse(fs.readFileSync(path.join(dir, 'control_api.json'), 'utf8'));
  const tools = mcp();
  for (const tool of ['scan_browser_caches', 'clean_browser_caches', 'freeze_inactive_tabs']) {
    assert(tools.includes(tool), tool);
  }
  const stopped = others[0];
  const session = path.join(dir, 'sessions', String(stopped));
  const seed = (rel, content) => {
    const file = path.join(session, rel);
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, content);
    return file;
  };
  const protectedFiles = ['Default/Network/Cookies', 'Default/GPUCache/data', 'ShaderCache/data',
    'Default/Cache/outside', 'Default/IndexedDB/state'].map((rel) => seed(rel, 'unchanged'));
  const cache = seed('Default/Cache/Cache_Data/blob', Buffer.alloc(1572864, 1));
  assert.equal(run(['cache-scan']).totalReclaimableBytes, 1572864);
  assert.equal(mcp('scan_browser_caches').totalFiles, 1);
  await ui('topbar-memory-pill').click();
  await ui('memory-clean-cache-btn').hover();
  await page.getByText(/可清理 1\.50 MB/).waitFor();
  await ui('memory-clean-cache-btn').click();
  await page.getByText(/释放 1\.50 MB/).first().waitFor();
  assert(!fs.existsSync(cache));
  await page.keyboard.press('Escape');
  seed('Crashpad/reports/test', '12345');
  assert.equal(mcp('clean_browser_caches', { profileId: stopped }).reclaimedBytes, 5);
  assert.equal(run(['cache-clean', String(stopped)]).filesRemoved, 0);
  for (const file of protectedFiles) assert.equal(fs.readFileSync(file, 'utf8'), 'unchanged');
  console.log('PASS [1/5] Hover scan, one-click cleanup, CLI/MCP, protected stores and shaders');

  const live = await invoke(page, 'open_profile', { id, mode: 'headless', urls: ['about:blank'] });
  tracked.add(live.pid);
  await waitForHttp('http://127.0.0.1:' + live.cdpPort + '/json/version');
  const tabs = () => invoke(page, 'list_profile_tabs', { profileId: id });
  await waitForCondition(async () => (await tabs()).length === 1);
  const badge = ui('live-tabs-badge-' + id).first();
  await badge.waitFor();
  await page.waitForTimeout(1000);
  const counts = () => page.evaluate(() => structuredClone(window.__LUMA_PERF__));
  const before = await counts();
  await invoke(page, 'create_profile_tab', { profileId: id, url: 'about:blank' });
  await waitForCondition(async () => (await badge.textContent()).includes('2 页'), 12000);
  await page.waitForTimeout(350);
  const after = await counts();
  for (const n of others) {
    assert(before.pagedRows[n] > 0);
    assert.equal(after.pagedRows[n], before.pagedRows[n], 'unrelated row rerender ' + n);
    assert.equal(after.trafficCellRenders[n], before.trafficCellRenders[n]);
  }
  console.log('PASS [2/5] Live tab count updated, unrelated row and telemetry cell renders = 0');

  const first = (await tabs())[0].id;
  await invoke(page, 'set_profile_human_takeover', { profileId: id, active: true });
  const response = await fetch(`http://127.0.0.1:${apiPort}/api/v1/profiles/${id}/tabs/freeze-inactive`, {
    method: 'POST', headers: { Authorization: 'Bearer ' + token }, body: '{}',
  });
  assert.equal(response.status, 423);
  assert.equal(response.statusText, 'Locked');
  assert.match(mcp('freeze_inactive_tabs', { id }).error, /423/);
  await invoke(page, 'set_profile_human_takeover', { profileId: id, active: false });
  const freeze = run(['freeze-inactive-tabs', String(id), first]);
  assert.equal(freeze.keptTargetId, first);
  assert.equal(freeze.frozenCount, 1);
  assert.equal(mcp('freeze_inactive_tabs', { id, keepTargetId: first }).frozenCount, 1);
  const ipc = await invoke(page, 'freeze_profile_background_tabs', { profileId: id, keepTargetId: 'missing' });
  assert.equal(ipc.keptTargetId, first);
  assert.equal(ipc.profileId, id);
  assert.equal(mcp('clean_browser_caches', { profileId: id }).runningSkipped, 1);
  console.log('PASS [3/5] HTTP 423 and MCP lock, CLI, explicit target and IPC fallback');

  await ui('inspect-profile-btn-' + id).click();
  const drawer = ui('profile-detail-drawer');
  await ui('drawer-kernel-title').waitFor();
  await ui('drawer-snapshots-strip').waitFor();
  for (const [label, content] of [
    ['代理与流量', /当前绑定出口线路/], ['实时标签页', /冻结后台标签/],
    ['账号与 Cookie', /绑定平台账号/], ['书签栏', /下次启动|书签网址|业务书签/],
  ]) {
    await drawer.getByText(label, { exact: true }).first().click();
    await drawer.getByText(content).first().waitFor();
  }
  await page.keyboard.press('Escape');
  await drawer.waitFor({ state: 'hidden' });
  await invoke(page, 'close_profile', { id });
  console.log('PASS [4/5] Runtime, snapshots and all five drawer tabs');

  await page.locator('[data-nav="proxies"]').click();
  await ui('proxies-table').waitFor();
  await ui('proxies-empty-state').getByRole('button', { name: '添加单条' }).click();
  await page.getByPlaceholder(/线路名称/).fill('local-fixture');
  await page.getByPlaceholder(/^代理地址/).fill('http://127.0.0.1:18091');
  await page.getByRole('button', { name: '保存', exact: true }).click();
  await ui('proxies-table').getByText('local-fixture').first().waitFor();
  await ui('proxy-batch-import-btn').click();
  await ui('proxy-batch-textarea').fill('http://127.0.0.1:18092');
  await page.getByText(/导入有效代理.*1/).waitFor();
  await page.keyboard.press('Escape');
  await ui('space-workbench-btn').click();
  await ui('bento-grid').waitFor();
  await page.locator('[data-testid^="bento-widget-"]').first().waitFor();
  assert.deepEqual(errors, []);
  console.log('PASS [5/5] Proxy editor, table, batch preview and workbench widgets');
} finally {
  if (page && id) await invoke(page, 'close_profile', { id }).catch(() => {});
  if (page) await invoke(page, 'window_close').catch(() => {});
  if (browser) await browser.close().catch(() => {});
  if (app && app.exitCode === null) app.kill();
  await new Promise((resolve) => setTimeout(resolve, 700));
  const fg = await watcher.stopAndCount(tracked);
  console.log('Observed foreground activations: ' + fg.count);
  assert.equal(path.dirname(fs.realpathSync(dir)), artifacts);
  fs.rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  assert.equal(fg.count, 0);
}
console.log('ALL PASS: e2e-v44-maintenance.mjs');
