// Real background lifecycle events, opt-in persistence and memory accounting.
// Only the explicitly isolated manager uses 3 seconds per configured minute.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { once } from 'node:events';
import { setTimeout as sleep } from 'node:timers/promises';
import { hash, isolated, root } from './v50-fixture.mjs';
import { verifyBreakdown } from './check-memory-breakdown.mjs';

const { version } = JSON.parse(fs.readFileSync(path.join(root, 'package.json')));
const src = path.resolve(process.argv[2] ?? path.join(root, 'artifacts', 'release-v' + version,
  'LumaBrowse-v' + version + '-Windows-x64', 'LumaBrowse.exe'));
assert(src.startsWith(path.join(root, 'artifacts') + path.sep) && fs.realpathSync(src) === src);
assert.equal(path.basename(src), 'LumaBrowse.exe');
process.env.LUMA_TEST_AUTO_FREEZE = '1';
const events = [];
const latest = new Map();
const server = http.createServer((req, res) => {
  const uri = new URL(req.url, 'http://127.0.0.1');
  const name = uri.searchParams.get('name');
  if (uri.pathname === '/state') {
    const data = Object.fromEntries(uri.searchParams);
    events.push(data);
    latest.set(name, data);
    req.resume();
    return res.writeHead(204).end();
  }
  if (!['main', 'idle', 'draft', 'current', 'background'].includes(name)) return res.writeHead(404).end();
  res.writeHead(200, { 'Content-Type': 'text/html', 'Cache-Control': 'no-store' });
  res.end(`<!doctype html><title>${name}</title>
    <main>${name}</main>${name === 'draft' ? '<div contenteditable="true">Draft</div>' : ''}
    <script>
      let ticks = 0;
      const report = event => navigator.sendBeacon('/state?' + new URLSearchParams({
        name:document.title, event, visible:document.visibilityState, focus:document.hasFocus(), ticks,
        transitions:performance.getEntriesByType('visibility-state').map(e => e.name).join(',')
      }));
      for(const event of ['freeze','resume','visibilitychange'])
        document.addEventListener(event, () => report(event));
      addEventListener('load', () => report('load'));
      setInterval(() => { if (!document.hidden) { ticks++; report('tick'); } }, 500);
    </script>`);
});
server.listen(0, '127.0.0.1');
await once(server, 'listening');
const local = 'http://127.0.0.1:' + server.address().port;
const frozen = () => events.filter(e => e.event === 'freeze').map(e => e.name);
try {
  await isolated('idle-tabs', async ({ cwd, data, launch, tracked }) => {
    const exe = path.join(cwd, 'LumaBrowse.exe');
    for (const file of ['LumaBrowse.exe', 'WebView2Loader.dll']) {
      const from = path.join(path.dirname(src), file);
      fs.copyFileSync(from, path.join(cwd, file));
      assert.equal(hash(from), hash(path.join(cwd, file)));
    }
    await launch(exe, version, async ({ page, cmd, api, boot, until }) => {
      const prefs = () => cmd('get_prefs');
      const change = async patch => cmd('save_prefs', { prefs: { ...await prefs(), ...patch } });
      const ui = testId => page.getByTestId(testId);
      const inspectControls = async scope => {
        const control = ui(scope + '-auto-freeze-mins');
        await control.scrollIntoViewIfNeeded();
        const rect = await control.boundingBox();
        assert(rect?.width >= 50 && rect.height > 0);
        const panel = ui(scope === 'settings' ? 'settings-updater-card' : 'memory-monitor-popover');
        const layout = await panel.evaluate(el => ({
          page: document.documentElement.scrollWidth - document.documentElement.clientWidth,
          control: el.scrollWidth - el.clientWidth,
        }));
        assert(layout.page <= 1 && layout.control <= 1, JSON.stringify(layout));
        if (process.env.LUMA_TEST_CONTROL_SCREENSHOTS === '1') {
          await page.screenshot({ path: path.join(root, 'artifacts', scope + '-v' + version + '.png'),
            scale: 'css', animations: 'disabled' });
        }
      };
      const tabs = () => cmd('list_profile_tabs', { profileId });
      const profileId = boot.profiles[0].id;
      const takeover = active => cmd('set_profile_human_takeover', { profileId, active });
      assert.equal(boot.prefs.autoFreezeIdleTabs, false);
      assert.equal(boot.prefs.autoFreezeIdleMins, 10);
      const cfg = JSON.parse(fs.readFileSync(path.join(data, 'control_api.json'), 'utf8'));
      const denied = await fetch('http://127.0.0.1:' + cfg.port + '/api/v1/memory/breakdown');
      assert.equal(denied.status, 401);
      await denied.arrayBuffer();
      await change({ autoFreezeIdleMins: 255 });
      assert.equal((await prefs()).autoFreezeIdleMins, 120);
      await change({ autoFreezeIdleMins: 0 });
      assert.equal((await prefs()).autoFreezeIdleMins, 1);
      await cmd('set_active_kernel', { family: 'chromium', kernelId: '__system__' });
      const session = await api('profiles/' + profileId + '/open', {
        mode: 'headless', urls: ['main', 'idle', 'draft'].map(n => local + '/?name=' + n),
      });
      tracked.add(session.pid);
      await until(() => latest.size === 3, 20000, 80, 'three live fixture tabs');
      const live = await tabs();
      const find = key => live.find(t => t.url === local + '/?name=' + key);
      const activate = key => cmd('activate_profile_tab', { profileId, targetId: find(key).id });
      await activate('main');
      // The debugging endpoint may list background targets before the
      // selected page. Check visibility from each actual document.
      await until(() => latest.get('main').visible === 'visible' && latest.get('idle').visible === 'hidden' &&
        latest.get('draft').visible === 'hidden', 10000, 100, 'visible main with two hidden tabs');
      console.log('Tab order and active document', (await tabs()).map(t => t.title), latest.get('main').name);
      const memory = await api('memory/breakdown');
      const manager = memory.processes.find(p => p.image === 'LumaBrowse.exe');
      assert(manager && tracked.has(manager.pid));
      verifyBreakdown(memory, manager.pid, new Set([profileId]), tracked);
      assert(memory.snapshot.profiles[0].rootPid === session.pid);
      assert(!JSON.stringify(memory).includes(cfg.token));
      console.log('PASS authenticated process breakdown', memory.source, memory.processes.length, 'processes');

      await sleep(5200);
      assert.deepEqual(frozen(), [], 'Default off should never freeze a page');
      await takeover(true);
      await page.locator('[data-nav="settings"]').click();
      assert(await ui('settings-auto-freeze-mins').isDisabled());
      await ui('settings-auto-freeze-switch').click();
      await until(async () => (await prefs()).autoFreezeIdleTabs, 5000);
      await ui('settings-auto-freeze-mins').fill('2');
      await ui('settings-auto-freeze-mins').press('Enter');
      await until(async () => (await prefs()).autoFreezeIdleMins === 2, 5000);
      await inspectControls('settings');
      await ui('topbar-memory-pill').click();
      await ui('memory-auto-freeze-mins').waitFor();
      await inspectControls('memory');
      assert.equal(await ui('memory-auto-freeze-mins').inputValue(), '2');
      await ui('memory-auto-freeze-mins').fill('1');
      await ui('memory-auto-freeze-mins').press('Enter');
      await until(async () => (await prefs()).autoFreezeIdleMins === 1, 5000);
      await page.keyboard.press('Escape');
      await sleep(5200);
      assert.deepEqual(frozen(), [], 'Do not freeze during human control');
      console.log('PASS default off, 1–120 clamp, bidirectional UI and human takeover guard');
      await takeover(false);
      const release = performance.now();
      const ticks = Number(latest.get('main').ticks);
      await until(() => frozen().length > 0, 16000, 90, 'native freeze event');
      assert(performance.now() - release >= 2750, 'Idle qualification must restart after takeover');
      await sleep(4200);
      assert.deepEqual(frozen(), ['idle'], 'Protect the foreground and editor, freeze eligible page only once');
      assert(Number(latest.get('main').ticks) > ticks + 3, 'Active page timer stalled');
      await activate('idle');
      await until(() => events.some(e => e.name === 'idle' && e.event === 'resume') &&
        latest.get('idle').visible === 'visible' && Number(latest.get('idle').ticks) > 0,
        10000, 80, 'resumed foreground timer');
      console.log('PASS one native freeze, live primary timer, protected draft and native resume');
      await api('profiles/' + profileId + '/close', {});
      assert.equal((await api('memory/breakdown')).snapshot.profiles.length, 0);
    });
    await launch(exe, version, async ({ boot, page, cmd, until, api }) => {
      assert.equal(boot.prefs.autoFreezeIdleTabs, true);
      assert.equal(boot.prefs.autoFreezeIdleMins, 1);
      const profileId = boot.profiles[0].id;
      const session = await api('profiles/' + profileId + '/open', {
        mode: 'headless', urls: ['current', 'background'].map(n => local + '/?name=' + n),
      });
      tracked.add(session.pid);
      await until(() => latest.has('current') && latest.has('background'), 15000, 80, 'two live pages');
      const tabs = await cmd('list_profile_tabs', { profileId });
      const current = tabs.find(t => t.url === local + '/?name=current');
      await cmd('activate_profile_tab', { profileId, targetId: current.id });
      await until(() => latest.get('current').visible === 'visible' &&
        latest.get('background').visible === 'hidden', 8000, 80, 'current tab after restart');
      const ticks = Number(latest.get('current').ticks);
      await until(() => frozen().includes('background'), 16000, 100, 'two-tab freeze');
      assert.deepEqual(frozen().filter(n => ['current', 'background'].includes(n)), ['background']);
      assert(Number(latest.get('current').ticks) > ticks + 2);
      console.log('PASS two tabs, order', tabs.map(tab => tab.title), 'visible current, frozen background');
      await page.getByTestId('topbar-memory-pill').click();
      await page.getByTestId('memory-auto-freeze-switch').click();
      await until(async () => !(await cmd('get_prefs')).autoFreezeIdleTabs, 5000);
      await api('profiles/' + profileId + '/close', {});
      console.log('PASS settings survive restart and can be switched off in the memory panel');
    });
  });
} catch (error) {
  console.error('Loopback lifecycle', [...latest.values()], 'freeze events', frozen());
  throw error;
} finally {
  server.closeAllConnections();
  server.close();
}
console.log('ALL PASS: e2e-v52-idle-tabs.mjs');
