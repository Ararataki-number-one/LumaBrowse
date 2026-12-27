import assert from 'node:assert/strict';
import { inspectMore, measure, serveNotes, usageLine } from './phase5-checks.mjs';
const phase5 = process.env.LUMA_QA_PHASE5 === '1';
import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { chromium } from 'playwright';
import {
  getFreePort,
  waitForHttp,
  waitForCondition,
  startForegroundWatcher,
  invoke,
  assertCleanLayout,
  dismissToasts,
  setAppearance,
} from './e2e-v340-phase3-companions-cloud.mjs';

const root = path.resolve(import.meta.dirname, '..');
const out = path.join(
  process.env.LUMA_QA_ROOT ?? path.join(root, 'artifacts'),
  phase5 ? 'v3.6.0-qa' : 'v3.5.0-qa',
);
fs.mkdirSync(out, { recursive: true });
const exe = process.argv.includes('--exe')
  ? process.argv[process.argv.indexOf('--exe') + 1]
  : path.join(root, 'src-tauri/target/release/lumabrowse.exe');
assert(fs.existsSync(exe));
const report = {
  version: phase5 ? '3.6.0' : '3.5.0',
  sha256: crypto.createHash('sha256').update(fs.readFileSync(exe)).digest('hex'),
  checks: {},
  screenshots: [],
  layoutAudits: {},
  errors: [],
  passed: false,
};
const keys = [crypto.randomUUID(), crypto.randomUUID()];
const token = crypto.randomUUID();
const calls = [];
const upstream = http.createServer((req, res) => {
  if (serveNotes(req, res)) return;
  const id = keys.indexOf((req.headers.authorization ?? '').replace('Bearer ', ''));
  calls.push({
    id,
    path: req.url,
    privateHeader: !!(req.headers.cookie || req.headers['x-api-key'] || req.headers['x-forwarded-for']),
  });
  if (id < 0) {
    res.writeHead(401).end();
    return;
  }
  if (req.url === '/v1/models') {
    res.writeHead(200, {
      'Content-Type': 'application/json',
      'x-ratelimit-remaining-requests': id ? '82' : '35',
      'x-ratelimit-limit-requests': '100',
      'x-ratelimit-reset-requests': '20s',
    });
    res.end('{"data":[]}');
    return;
  }
  if (!id) {
    res.writeHead(429, { 'Retry-After': '3600' });
    res.end(JSON.stringify({ error: { code: 'rate_limit_exceeded', message: keys[0] } }));
    return;
  }
  if (req.url === '/v1/responses') {
    res.writeHead(200, { 'content-type': 'text/event-stream' });
    res.write('data: first\n\n');
    if (phase5) {
      res.write(usageLine.slice(0, 20));
      res.write(usageLine.slice(20));
    }
    setTimeout(() => res.end('data: [DONE]\n\n'), 180);
    return;
  }
  res
    .writeHead(200, { 'content-type': 'application/json' })
    .end(phase5 ? '{"ok":true,"usage":{"prompt_tokens":5,"completion_tokens":6}}' : '{"ok":true}');
});
await new Promise((resolve, reject) => upstream.once('error', reject).listen(0, '127.0.0.1', resolve));
const baseUrl = 'http://127.0.0.1:' + upstream.address().port;
const data = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-ai-qa-'));
const watch = startForegroundWatcher();
await watch.ready;
const tracked = new Set();
let child, browser;
try {
  const cdp = await getFreePort();
  child = spawn(exe, [], {
    cwd: path.dirname(exe),
    env: {
      ...process.env,
      LUMA_DATA_DIR: data,
      LUMA_TEST_UPDATE_MANIFEST_URL: baseUrl + '/latest.json',
      LUMA_TEST_BACKGROUND: '1',
      LUMA_TEST_CDP_PORT: String(cdp),
    },
    stdio: 'ignore',
    windowsHide: true,
  });
  tracked.add(child.pid);
  await waitForHttp('http://127.0.0.1:' + cdp + '/json/version', 60000);
  browser = await chromium.connectOverCDP('http://127.0.0.1:' + cdp);
  const page = browser.contexts()[0].pages()[0];
  await page.setViewportSize({ width: 1440, height: 900 });
  page.on('pageerror', (e) => report.errors.push(e.message));
  page.on('console', (m) => {
    if (m.type() === 'error') report.errors.push(m.text());
  });
  const test = (id) => page.getByTestId(id);
  const cmd = (input) => invoke(page, 'ai_quota_command', { input });
  const inspect = async (name) => {
    await dismissToasts(page);
    await page.mouse.move(5, 5);
    await page.waitForTimeout(350);
    await assertCleanLayout(page, name, report);
    const leaks = await page.evaluate(
      (secrets) => secrets.some((s) => document.body.innerText.includes(s)),
      [...keys, token],
    );
    assert(!leaks);
    const cut = await page.evaluate(() =>
      [...document.querySelectorAll('#quota-root button,[data-testid="widget-ai-quota"] button')]
        .filter((e) => e.clientWidth > 0 && e.scrollWidth > e.clientWidth + 2)
        .map((e) => e.textContent),
    );
    assert.deepEqual(cut, []);
    if (phase5) await measure(page, name, report);
    await page.screenshot({ path: path.join(out, name + '.png') });
    report.screenshots.push(name + '.png');
  };
  await test('luma-shell').waitFor();
  const boot = await invoke(page, 'get_bootstrap_state');
  assert(boot.version === JSON.parse(fs.readFileSync(path.join(root, 'package.json'), 'utf8')).version);
  report.version = boot.version;
  const profile = boot.profiles.find((p) => !p.archived && !p.trashed);
  assert(profile);
  await page.click('[data-nav="ai-quota"]');
  await test('ai-quota-page').waitFor();
  assert.equal((await cmd({ action: 'status' })).gatewayRunning, false);
  await test('ai-add').click();
  const form = test('ai-form');
  await form.locator('select').nth(1).selectOption('openai_compatible');
  await form.locator('[name="name"]').fill('开发工作区');
  await form.locator('[name="apiKey"]').fill(keys[0]);
  await form.locator('[name="baseUrl"]').fill(baseUrl);
  if (phase5) await form.locator('[name="modelFilter"]').fill('gpt-,o3-');
  await test('ai-submit').click();
  await form.waitFor({ state: 'hidden' });
  await cmd({
    action: 'add',
    mode: 'api_key',
    name: '独立项目',
    group: '默认组',
    provider: 'openai_compatible',
    priority: 2,
    modelFilter: phase5 ? 'gpt-,deepseek-' : '',
    apiKey: keys[1],
    baseUrl,
  });
  await cmd({
    action: 'add',
    mode: 'browser_profile',
    name: '写作工作区',
    group: '浏览器',
    provider: 'openai',
    profileId: profile.id,
    priority: 3,
    windowSec: 18000,
    url: 'https://chatgpt.com/',
  });
  await test('ai-refresh').click();
  await waitForCondition(
    async () => (await cmd({ action: 'status' })).accounts[1].remainingPercent === 82,
    25000,
    200,
    'probe',
  );
  report.checks.probe = true;
  const port = await getFreePort();
  const address = 'http://127.0.0.1:' + port;
  await test('ai-gateway').click();
  await form.locator('[name=port]').fill(String(port));
  await form.locator('[name=token]').fill(token);
  await form.locator('[name=independent]').check();
  await test('ai-submit').click();
  await form.waitFor({ state: 'hidden' });
  const headers = {
    Authorization: 'Bearer ' + token,
    'Content-Type': 'application/json',
    Cookie: 'reject=1',
    'x-api-key': 'must-not-propagate',
    'x-forwarded-for': '127.0.0.1',
  };
  assert.equal((await fetch(address + '/v1/models')).status, 401);
  assert.equal((await fetch(address + '/v1/billing', { headers })).status, 404);
  assert.equal(
    (await fetch(address + '/v1/models', { headers: { ...headers, Origin: 'https://example.com' } }))
      .status,
    404,
  );
  const post = (path) =>
    fetch(address + path, {
      method: 'POST',
      headers,
      body: JSON.stringify({ model: phase5 ? 'gpt-test' : 'qa', stream: true }),
    });
  const reply = await post('/v1/chat/completions');
  assert.equal(reply.status, 200);
  assert.equal((await reply.json()).ok, true);
  assert.deepEqual(
    calls.filter((c) => c.path === '/v1/chat/completions').map((c) => c.id),
    [0, 1],
  );
  assert(!calls.some((c) => c.privateHeader));
  const sse = await post('/v1/responses');
  assert.equal(sse.headers.get('content-type'), 'text/event-stream');
  assert.equal(await sse.text(), 'data: first\n\n' + (phase5 ? usageLine : '') + 'data: [DONE]\n\n');
  const current = await cmd({ action: 'status' });
  assert.equal(current.accounts[0].status, 'cooldown');
  assert.equal(current.activeAccountId, current.accounts[1].id);
  assert.equal(current.recentSwitches.length, 1);
  const raw = fs.readFileSync(path.join(data, 'quota_pool.dpapi'), 'utf8');
  assert(raw.startsWith('dpapi:v1:'));
  for (const value of [...keys, token]) {
    assert(!JSON.stringify(current).includes(value));
    assert(!raw.includes(value));
  }
  report.checks.gateway = {
    auth: true,
    routeAllowlist: true,
    sse: true,
    failover: true,
    redaction: true,
    dpapi: true,
  };
  await test('quota-account').nth(2).waitFor();
  for (const [theme, label] of [
    ['light', '01-radar-light'],
    ['dark', '02-radar-dark'],
    ['warm', '03-radar-warm'],
  ]) {
    await setAppearance(page, theme);
    await inspect(label);
  }
  if (phase5) {
    await inspectMore({ page, test, inspect, cmd, current, headers, address, report });
  } else {
    await test('ai-add').click();
    await inspect('04-new-account-warm');
    await page.getByLabel('取消操作').click();
    await setAppearance(page, 'light');
    await test('space-workbench-btn').click();
    await test('workbench-canvas-page').waitFor();
    assert.equal(await test('widget-ai-quota').count(), 0);
    await test('wb-add-widget-btn').click();
    await test('add-widget-btn-ai-quota').click();
    await page.keyboard.press('Escape');
    await test('widget-ai-quota').waitFor();
    await inspect('05-workbench-light');
    await setAppearance(page, 'dark');
    await inspect('06-workbench-dark');
    report.checks.optionalWidget = true;
  }
  await cmd({ action: 'gateway', enabled: false });
  assert.equal((await cmd({ action: 'status' })).gatewayRunning, false);
  assert.deepEqual(report.errors, []);
  report.passed = true;
} finally {
  if (browser) await browser.close().catch(() => {});
  if (child && !child.killed) {
    child.kill();
    await new Promise((resolve) => setTimeout(resolve, 900));
  }
  upstream.closeAllConnections();
  upstream.close();
  const fg = await watch.stopAndCount(tracked);
  report.foregroundActivations = fg.count;
  report.passed &&= fg.count === 0;
  fs.writeFileSync(path.join(out, 'report.json'), JSON.stringify(report, null, 2));
  fs.rmSync(data, { recursive: true, force: true, maxRetries: 3, retryDelay: 350 });
}
console.log('Observed foreground activations: ' + report.foregroundActivations);
assert(report.passed);
console.log(
  phase5 ? 'Phase 5 real-app checks PASS' : 'Phase 4 quota radar, gateway and six-screen checks PASS',
);
