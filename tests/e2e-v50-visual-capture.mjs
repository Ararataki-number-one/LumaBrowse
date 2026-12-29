// node tests/e2e-v50-visual-capture.mjs after Build-Windows.ps1
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { hash, isolated, localDirectory, name, release, root, secret, seed, version as candidate } from './v50-fixture.mjs';
import { inspectLayout } from './v50-layout.mjs';

const prior = process.argv[2] === '--baseline-v53';
const version = prior ? '5.3.0' : candidate;
const source = prior ? path.resolve(process.argv[3]) : path.join(release, name);
assert(source.startsWith(path.join(root, 'artifacts') + path.sep) && fs.realpathSync(source) === source);
const exeHash = hash(path.join(source, 'LumaBrowse.exe'));
if (prior) assert.equal(exeHash, 'eb505dfd6cd24a15ff66e0ae7688fc6bf408da6e820105e26225a3de7c66b864');
else assert(fs.readFileSync(path.join(source, 'SHA256SUMS.txt'), 'utf8').includes(exeHash + '  LumaBrowse.exe'));
const folder = 'v' + version.replaceAll('.', '') + '-visual';

async function quota({ cmd, getFreePort, origin }) {
  const call = (action, args = {}) => cmd('ai_quota_command', { input: { action, ...args } });
  const token = secret(), port = await getFreePort();
  for (const [i, provider] of ['openai_compatible', 'anthropic'].entries()) {
    await call('add', { provider, apiKey: 'demo-' + secret(), mode: 'api_key', group: '内容组',
      name: ['选品助手', '文案复核'][i], baseUrl: origin + '/v1', priority: i + 1,
      modelFilter: i ? 'claude-' : 'gpt-' });
  }
  await call('set_strategy', { strategy: 'health_weighted' });
  await call('gateway', { enabled: true, independent: true, port, token });
  for (const [route, model] of [['responses', 'gpt-local'], ['messages', 'claude-local']]) {
    const r = await fetch('http://127.0.0.1:' + port + '/v1/' + route, { method: 'POST',
      headers: { Authorization: 'Bearer ' + token, 'Content-Type': 'application/json' },
      body: JSON.stringify({ model, stream: false }), signal: AbortSignal.timeout(10000) });
    assert.equal(r.status, 200);
    assert.equal((await r.json()).id, 'local');
  }
  const health = await call('self_test');
  assert(health.ok && health.gatewayRunning && health.strategy === 'health_weighted');
  assert.equal(health.accounts.length, 2);
  assert(health.accounts.every(a => a.avgLatencyMs > 0 && a.healthScore > 0));
  return () => call('gateway', { enabled: false });
}

const report = await isolated('visual', async ({ cwd, launch }) => {
  const bin = path.join(cwd, 'bin');
  fs.cpSync(source, bin, { recursive: true });
  assert.equal(hash(path.join(bin, 'LumaBrowse.exe')), exeHash);
  const files = [], failures = [], audits = [];
  await launch(path.join(bin, 'LumaBrowse.exe'), version, async ctx => {
    const { page, api, cmd, open, until, errors } = ctx;
    const id = key => page.getByTestId(key);
    const nav = key => page.locator('[data-nav="' + key + '"]').click();
    const [live, detail, , , , sleeping] = await seed(ctx);
    const stop = await quota(ctx);
    const session = await open(live);
    const prefix = 'profiles/' + live + '/';
    assert.equal(session.profileId, live);
    assert.equal((await api('health')).running, 1);
    await api(prefix + 'page/wait-idle', { quietMs: 200 });
    assert((await api(prefix + 'page/click', { ref: 'e1' })).clicked);
    await id('topbar-running-pill').waitFor();
    await page.locator('[data-row-profile-id="' + live + '"] [data-live-mem]').waitFor();
    await until(async () => await page.locator('[data-row-profile-id]').count() === 6);
    const theme = async mode => {
      if (await page.locator('html').getAttribute('data-theme') !== mode) {
        await id('topbar-appearance-btn').click();
        await id('theme-opt-' + mode).click();
        await page.locator('html[data-theme="' + mode + '"]').waitFor();
        if (await id('appearance-popover').isVisible()) await page.keyboard.press('Escape');
        await id('appearance-popover').waitFor({ state: 'hidden' });
        await id('topbar-appearance-btn').blur();
      }
    };
    async function capture(key, ...required) {
      await ctx.setViewport();
      for (const control of required) await id(control).waitFor();
      await page.mouse.move(2, 895);
      await page.evaluate(() => document.fonts.ready);
      await delay(550);
      const audit = await page.evaluate(inspectLayout, { theme: key.split('-').at(-1), required });
      if (audit.issues.length) {
        const geometry = await page.evaluate(keys => keys.map(k => {
          const element = document.querySelector('[data-testid="' + k + '"]');
          const { top, bottom, height } = element.getBoundingClientRect();
          return { key: k, top, bottom, height };
        }), required);
        console.error('Screen geometry', key, geometry);
      }
      const file = key + '.png';
      // Rasterize at 2x scale in WebView2. Chromium outputs CSS pixel dimensions.
      const shot = await ctx.cdp.send('Page.captureScreenshot', { format: 'png', fromSurface: true,
        captureBeyondViewport: true, clip: { x: 0, y: 0, width: 1440, height: 900, scale: .5 } });
      const bytes = Buffer.from(shot.data, 'base64');
      fs.writeFileSync(path.join(cwd, file), bytes);
      if (audit.issues.length) {
        const diagnostic = localDirectory('artifacts', folder, 'diagnostics');
        fs.copyFileSync(path.join(cwd, file), path.join(diagnostic, file));
      }
      assert.equal(bytes.readUInt32BE(16), 1440);
      assert.equal(bytes.readUInt32BE(20), 900);
      console.log(key, audit);
      audits.push({ key, ...audit, sha256: hash(path.join(cwd, file)) });
      files.push(file);
      if (audit.issues.length) failures.push({ key, issues: audit.issues });
      assert.deepEqual(errors, []);
    }
    for (const [i, mode] of ['warm', 'dark', 'light'].entries()) {
      await theme(mode);
      await capture('0' + (i + 1) + '-windows-' + mode, 'topbar-memory-pill',
        'topbar-running-pill', 'live-tabs-badge-' + live, 'inspect-profile-btn-' + sleeping);
    }
    await theme('warm');
    await id('topbar-memory-pill').click();
    await capture('04-memory-popover-warm', 'memory-monitor-popover', 'memory-manager-bytes',
      'memory-perf-mode-select', 'memory-clean-cache-btn', 'auto-hibernate-switch', 'hibernated-row-' + sleeping);
    await page.keyboard.press('Escape');
    await id('memory-monitor-popover').waitFor({ state: 'hidden' });
    await id('inspect-profile-btn-' + detail).click();
    assert(await id('drawer-align-geo').isEnabled());
    await id('drawer-audit-score').click();
    await id('drawer-audit-score').filter({ hasText: /\d+\/100/ }).waitFor();
    const audit = await cmd('audit_profile_environment', { profileId: detail, runLiveCheck: false });
    assert.equal((await id('drawer-audit-score').innerText()).trim(), audit.score + '/100');
    await id('drawer-snapshots-strip').getByText(/春季上新前/).waitFor();
    await capture('05-profile-drawer-warm', 'drawer-align-geo', 'drawer-audit-score', 'drawer-snapshots-strip');
    await page.keyboard.press('Escape');
    await id('profile-detail-drawer').waitFor({ state: 'hidden' });
    await id('inspect-profile-btn-' + live).click();
    await id('drawer-observe-ai-btn').click();
    await id('viewer-screencast-img').waitFor();
    await id('viewer-takeover').click();
    await id('viewer-release').waitFor();
    assert((await api(prefix + 'ai-activity')).humanTakeover);
    await id('viewer-timeline').click();
    await page.locator('details[open]').waitFor();
    await capture('06-ai-viewer-warm', 'viewer-release', 'viewer-recover', 'viewer-timeline', 'viewer-screencast-img');
    await id('viewer-release').click();
    await id('viewer-takeover').waitFor();
    await id('viewer-close-btn').click();
    await theme('dark');
    await nav('ai-quota');
    await id('quota-account').nth(1).waitFor();
    for (const row of await id('quota-account').all()) {
      await row.getByText(/^健康 \d+$/).waitFor();
      await row.getByText(/首包 \d+ ms/).waitFor();
    }
    await page.getByRole('button', { name: '智能健康加权' }).waitFor();
    await id('ai-self-test').click();
    await page.getByText('网关自检通过', { exact: true }).first().waitFor();
    await page.getByText('网关自检通过', { exact: true }).first().waitFor({ state: 'hidden' });
    await capture('07-ai-quota-dark', 'ai-self-test', 'ai-usage');
    await theme('warm');
    await nav('control-hub');
    await id('grid-tile-' + live).locator('img').waitFor();
    await page.getByText('多窗群控同步器', { exact: true }).waitFor();
    await page.getByText('RPA 宏与批量回放', { exact: true }).waitFor();
    await capture('08-automation-hub-warm', 'ai-grid-wall-panel', 'grid-tile-' + live);
    await nav('settings');
    await id('settings-updater-card').getByText('lulu浏览器 v' + version, { exact: true }).waitFor();
    // Include the full first startup row at the lower edge of the scrollport.
    await id('settings-updater-card').evaluate(el => el.scrollIntoView({ block: 'start' }));
    await capture('09-settings-warm', 'settings-updater-card', 'settings-perf-mode-select',
      'updater-auto-check-switch', 'default-start-page-select');
    await nav('kernels');
    await page.getByText(/Servo \(Rust 并行渲染内核\)/).waitFor();
    await capture('10-kernels-warm', 'kernel-inspect-health-btn', 'kernel-repair-storage-btn', 'kernel-health-panel');
    await nav('accounts');
    await id('accounts-table').waitFor();
    await id('account-add-btn').click();
    await id('account-platform-input').waitFor();
    await page.keyboard.press('Escape');
    await id('account-platform-input').waitFor({state: 'hidden'});
    await page.keyboard.press('Control+k');
    await id('cmd-palette-input').waitFor();
    await id('cmd-palette-input').fill('设置');
    await page.keyboard.press('Escape');
    await id('command-palette-dialog').waitFor({state:'hidden'});
    console.log('PASS account editor, command palette and keyboard dismissal');
    await stop();
    await cmd('close_profile', { id: live });
  });
  assert.deepEqual(failures, []);
  assert.equal(files.length, 10);
  const out = localDirectory('artifacts', folder);
  for (const file of files) fs.copyFileSync(path.join(cwd, file), path.join(out, file));
  return { version, exeHash, screens: files.length, audits, consoleErrors: 0 };
});
const min = Math.min(...report.audits.map(s => s.minContrast));
assert(min >= 4.5);
fs.writeFileSync(path.join(localDirectory('artifacts', folder), 'report.json'), JSON.stringify(report, null, 2) + '\n');
console.log('Minimum contrast:', min);
console.log('PASS', report.screens, 'screens, 1440x900 @ DPR 2, zero layout/console errors');
