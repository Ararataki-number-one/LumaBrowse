// Shared by the two packaged Golden checks. No synthetic UI or storage writes.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createHash, randomBytes } from 'node:crypto';
import { once } from 'node:events';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { chromium } from 'playwright';

export const root = fs.realpathSync(path.resolve(import.meta.dirname, '..'));
export const version = JSON.parse(fs.readFileSync(path.join(root, 'package.json'), 'utf8')).version;
assert.match(version, /^\d+\.\d+\.\d+$/);
export const name = 'LumaBrowse-v' + version + '-Windows-x64';
export const release = path.join(root, 'artifacts', 'release-v' + version);
export const hash = file => createHash('sha256').update(fs.readFileSync(file)).digest('hex');
export const secret = () => randomBytes(18).toString('hex');

export function localDirectory(...parts) {
  let dir = root;
  for (const part of parts) {
    assert.match(part, /^[a-z0-9][a-z0-9.-]*$/i);
    dir = path.join(dir, part);
    if (!fs.existsSync(dir)) fs.mkdirSync(dir);
    assert.equal(fs.realpathSync(dir), dir);
  }
  return dir;
}

function localServer() {
  const dashboard = fs.readFileSync(path.join(import.meta.dirname, 'fixtures/v50-review.html'));
  return http.createServer(async (req, res) => {
    if (req.method === 'POST' && ['/v1/responses', '/v1/messages'].includes(req.url)) {
      req.resume();
      await delay(req.url.endsWith('messages') ? 135 : 70);
      const quota = req.url.endsWith('messages')
        ? { 'anthropic-ratelimit-requests-remaining': '62', 'anthropic-ratelimit-requests-limit': '100' }
        : { 'x-ratelimit-remaining-requests': '84', 'x-ratelimit-limit-requests': '100' };
      res.writeHead(200, { 'Content-Type': 'application/json', ...quota });
      return res.end(JSON.stringify({ id: 'local', usage: { input_tokens: 840, output_tokens: 187 } }));
    }
    if (req.url === '/favicon.ico') return res.writeHead(204).end();
    res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8', 'Cache-Control': 'no-store' });
    res.end(dashboard);
  });
}

export async function isolated(kind, test) {
  const parent = localDirectory('v50.tmp', kind);
  const cwd = fs.mkdtempSync(path.join(parent, 'qa-'));
  const data = path.join(cwd, 'data');
  Object.assign(process.env, {
    TEMP: cwd, TMP: cwd, LUMA_QA_ROOT: cwd, LUMA_DATA_DIR: data, LUMA_KERNELS_DIR: data,
    LUMA_TEST_BACKGROUND: '1', LUMA_BACKGROUND_TEST: '1',
  });
  const { invoke, getFreePort, startForegroundWatcher, waitForHttp, waitForCondition: until } =
    await import('./e2e-v340-phase3-companions-cloud.mjs');
  const watcher = startForegroundWatcher();
  const tracked = new Set();
  const server = localServer();
  const errors = [];
  let foregroundActivations, result;
  await watcher.ready;
  try {
    server.listen(0, '127.0.0.1');
    await once(server, 'listening');
    const origin = 'http://127.0.0.1:' + server.address().port;
    const url = origin + '/review';
    async function launch(exe, expected, run, library = data) {
      assert(fs.realpathSync(exe).startsWith(cwd + path.sep));
      assert(library.startsWith(cwd + path.sep));
      const port = await getFreePort();
      const endpoint = 'http://127.0.0.1:' + port;
      const child = spawn(exe, [], { cwd: path.dirname(exe), windowsHide: true, stdio: 'ignore',
        env: { ...process.env, LUMA_DATA_DIR: library, LUMA_KERNELS_DIR: library, LUMA_TEST_CDP_PORT: String(port) } });
      tracked.add(child.pid);
      const exit = once(child, 'exit');
      let browser, page;
      try {
        await waitForHttp(endpoint + '/json/version');
        browser = await chromium.connectOverCDP(endpoint);
        page = browser.contexts()[0].pages()[0];
        page.setDefaultTimeout(15000);
        page.on('pageerror', error => errors.push(error.message));
        page.on('console', message => {
          if (message.type() === 'error') errors.push(message.text());
        });
        const cdp = await page.context().newCDPSession(page);
        cdp.on('Runtime.exceptionThrown', e => errors.push(e.exceptionDetails.text));
        cdp.on('Runtime.consoleAPICalled', e => {
          if (e.type === 'error') errors.push('console.error');
        });
        cdp.on('Log.entryAdded', ({ entry }) => {
          if (entry.level === 'error') errors.push(entry.text);
        });
        await cdp.send('Runtime.enable');
        await cdp.send('Log.enable');
        const setViewport = () => cdp.send('Emulation.setDeviceMetricsOverride', {
          width: 1440, height: 900, deviceScaleFactor: 2, mobile: false,
        });
        await setViewport();
        await page.waitForSelector('[data-row-profile-id]');
        const cmd = (action, args) => invoke(page, action, args);
        const boot = await cmd('get_bootstrap_state', { compact: false });
        assert.equal(boot.version, expected);
        assert(boot.backgroundTestMode);
        assert.equal(path.resolve(boot.dataDir), library);
        if (boot.profiles.length > 1) assert(boot.prefs.apiEnabled, 'Control API preference lost');
        if (!boot.prefs.apiEnabled) {
          await cmd('set_control_api_enabled', { enabled: true, port: await getFreePort() });
        }
        const control = await until(() => JSON.parse(fs.readFileSync(path.join(library, 'control_api.json'), 'utf8')));
        const api = async (route, payload, expectedStatus = 200) => {
          const response = await fetch('http://127.0.0.1:' + control.port + '/api/v1/' + route, {
            method: payload === undefined ? 'GET' : 'POST',
            headers: { Authorization: 'Bearer ' + control.token, 'Content-Type': 'application/json' },
            body: JSON.stringify(payload), signal: AbortSignal.timeout(20000),
          });
          assert.equal(response.status, expectedStatus, route + ' returned ' + response.status);
          return response.json();
        };
        assert.equal((await api('health')).version, expected);
        const open = async profileId => {
          const prefix = 'profiles/' + profileId + '/';
          const session = await api(prefix + 'open', { mode: 'headless', urls: [url] });
          tracked.add(session.pid);
          assert.equal(session.mode, 'headless');
          await waitForHttp('http://127.0.0.1:' + session.cdpPort + '/json/version');
          await until(async () => (await api(prefix + 'page/snapshot', {})).title === '春季选品复核');
          return session;
        };
        const value = await run({ page, cmd, api, open, boot, until, getFreePort, origin, url, errors, cdp, setViewport });
        await cmd('close_all_profiles');
        await cmd('window_close').catch(() => {});
        const [code] = await Promise.race([exit, delay(12000, [], { ref: false })]);
        assert.equal(code, 0, 'Desktop must exit cleanly');
        return value;
      } finally {
        if (child.exitCode === null && !child.signalCode) {
          if (page && !page.isClosed()) {
            await invoke(page, 'close_all_profiles').catch(() => {});
            await invoke(page, 'window_close').catch(() => {});
          }
          await Promise.race([exit, delay(1500)]);
          if (child.exitCode === null && !child.signalCode) child.kill();
        }
        await browser?.close().catch(() => {});
      }
    }
    result = await test({ cwd, data, launch, tracked });
    assert.deepEqual(errors, [], 'WebView2 console errors or uncaught exceptions');
  } finally {
    server.closeAllConnections();
    server.close();
    foregroundActivations = (await watcher.stopAndCount(tracked)).count;
    console.log('Observed foreground activations: ' + foregroundActivations);
    assert.equal(path.dirname(fs.realpathSync(cwd)), parent);
    // WebView2 can release its profile locks shortly after the manager exits.
    await delay(800);
    await fs.promises.rm(cwd, { recursive: true, force: true, maxRetries: 12, retryDelay: 250 });
    assert.equal(foregroundActivations, 0);
  }
  return { ...result, foregroundActivations };
}

export async function seed({ cmd, api, open, url }) {
  await cmd('set_active_kernel', { family: 'chromium', kernelId: '__system__' });
  const boot = await cmd('get_bootstrap_state', { compact: false });
  const engine = boot.detectedEngines.find(e => e.family === 'chromium' && e.available);
  assert(engine?.version);
  assert.equal(boot.profiles.length, 1);
  const groups = ['品牌运营', '产品研究'];
  await cmd('save_prefs', { prefs: { ...boot.prefs, workspace: '青禾工作室', theme: 'warm',
    autoCheckUpdates: false, kernelAutoCheckUpdates: false, autoHibernateEnabled: false,
    showStartupDashboard: false, browserPerformanceMode: 'eco', closeBehavior: 'exit',
    checkProxyBeforeOpen: false, projects: groups } });
  const routes = [];
  for (const [i, name] of ['东京节点', '新加坡节点'].entries()) {
    const address = 'http://demo:' + secret() + '@192.0.2.' + (10 + i) + ':8080';
    const route = await cmd('save_route', { input: { name, address, group: '亚太', note: '演示线路' } });
    assert(route.hasAuth);
    routes.push(address);
  }
  const ids = [];
  for (const [index, [name, note, tag, route]] of [
    ['新品观察', '春季选品复核', '选品', null],
    ['日文站点', '核对商品译名', '本地化', 0],
    ['品牌内容', '整理发布日历', '内容', 1],
    ['设计资料', '收集配色样本', '设计', 0],
    ['体验回访', '归档访谈记录', '调研', 1],
    ['趋势周报', '汇总本周发现', '周报', null],
  ].entries()) {
    const config = { ...boot.prefs.quick, name, note, group: groups[Math.floor(index / 3)], tags: [tag],
      fingerprint: { ...await cmd('generate_fingerprint', { os: 'windows', scope: 'all',
        current: boot.prefs.quick.fingerprint, alignKernelMajor: engine.version.split('.')[0] }),
        timezoneMode: 'custom', timezone: ['Asia/Shanghai', 'Asia/Tokyo', 'Asia/Singapore',
          'Asia/Tokyo', 'Asia/Singapore', 'Asia/Shanghai'][index],
        languageMode: 'custom', languages: [['zh-CN', 'zh'], ['ja-JP', 'ja'], ['en-SG', 'en']][route === null ? 0 : route + 1] },
      proxy: routes[route] || '', runtime: 'chromium', runtimeVersion: '', bridgeAlways: true,
      pages: route === null ? [] : ['https://example.org/catalog/' + index], restore: false };
    const [id] = await cmd('save_profile', { id: index ? 0 : boot.profiles[0].id, count: 1, config });
    ids.push(id);
  }
  for (const [i, profileId] of ids.slice(1, 3).entries()) {
    await cmd('save_account', { input: { profileId, platform: ['编辑台', '素材库'][i],
      username: 'editor' + i + '@example.org', password: secret(), url: 'https://example.org/',
      totpSecret: ['JBSWY3DPEHPK3PXP', 'GEZDGNBVGY3TQOJQ'][i], note: '本地演示' } });
    await cmd('save_profile_bookmarks', { profileId, items: [
      { title: '商品目录', url: 'https://example.org/catalog' },
      { title: '设计规范', url: 'https://example.org/design' },
    ] });
    await cmd('import_profile_cookies', { profileId, rawText: 'review=' + secret(), defaultDomain: 'example.org' });
    const meta = await cmd('create_profile_snapshot', { profileId, label: '春季上新前' });
    assert(meta.hasProxy && meta.tabCount === 1 && meta.cookieCount === 1);
  }
  await open(ids[5]);
  const saved = await api('profiles/' + ids[5] + '/hibernate', { reason: 'manual' });
  assert(saved.urls.includes(url));
  assert.equal((await cmd('list_hibernated_profiles')).length, 1);
  assert.equal((await cmd('list_profiles')).length, 6);
  return ids;
}
