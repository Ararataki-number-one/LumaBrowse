// Run the packaged gateway against two independent loopback protocols. All
// credentials are random fixtures, and failures must never print their values.
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { once } from 'node:events';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { chromium } from 'playwright';

const artifacts = fs.realpathSync(path.join(import.meta.dirname, '../artifacts'));
const original = fs.realpathSync(process.argv[2] || path.join(artifacts,
  'release-v4.6.0/LumaBrowse-v4.6.0-Windows-x64/LumaBrowse.exe'));
assert.equal(path.basename(original).toLowerCase(), 'lumabrowse.exe');
const dir = fs.mkdtempSync(path.join(artifacts, 'v460-gateway-'));
const cwd = path.join(dir, 'bin');
const data = path.join(dir, 'data');
Object.assign(process.env, {
  LUMA_TEST_BACKGROUND: '1', LUMA_BACKGROUND_TEST: '1', LUMA_DATA_DIR: data,
  LUMA_KERNELS_DIR: data, LUMA_QA_ROOT: dir, TMP: dir, TEMP: dir,
});
const { getFreePort, startForegroundWatcher, waitForHttp, waitForCondition, invoke } =
  await import('./e2e-v340-phase3-companions-cloud.mjs');
const watcher = startForegroundWatcher();
const tracked = new Set();
const [keyA, keyB, keyC, bearer] = Array.from({ length: 4 }, () => randomUUID());
const secrets = [keyA, keyB, keyC, bearer];
function safe(value) {
  const text = typeof value === 'string' ? value : JSON.stringify(value);
  assert(!secrets.some((secret) => text.includes(secret)), 'Credential present in output');
  return value;
}
async function checkedFetch(url, options, status = 200) {
  const response = await fetch(url, { signal: AbortSignal.timeout(12000), ...options });
  safe([...response.headers]);
  assert.equal(response.status, status);
  return response;
}
const body = async (response) => JSON.parse(safe(await response.text()));
const calls = [];
let fault = 429, firstSent, secondSent;
const first = 'data: {"delta":"first","usage":{"input_tokens":7}}\n\n';
const second = 'data: {"delta":"last","usage":{"output_tokens":5}}\n\ndata: [DONE]\n\n';
function mock(anthropic) {
  return http.createServer(async (req, res) => {
    const h = req.headers;
    const chunks = [];
    for await (const chunk of req) chunks.push(chunk);
    const text = Buffer.concat(chunks).toString('utf8');
    const who = anthropic
      ? h['x-api-key'] === keyC && h['anthropic-version'] && !h.authorization && 'C'
      : !h['x-api-key'] && (h.authorization === 'Bearer ' + keyA ? 'A'
        : h.authorization === 'Bearer ' + keyB && 'B');
    if (!who || req.method !== 'POST' || req.url !== (anthropic ? '/v1/messages' : '/v1/responses')
      || JSON.stringify(h).includes(bearer) || h.cookie || !text.includes(anthropic ? 'claude-local' : 'gpt-local')) {
      res.writeHead(400).end();
      return;
    }
    calls.push(who);
    if (who === 'A' && fault === 'reset') {
      req.socket.destroy();
      return;
    }
    // These deliberately hostile response headers must never be forwarded.
    res.setHeader('X-Upstream-Debug', anthropic ? keyC : who === 'A' ? keyA : keyB);
    res.setHeader('X-Luma-Account-Id', keyA);
    if (who === 'A' && fault) {
      if (fault === 429) res.setHeader('Retry-After', '2');
      res.writeHead(fault, { 'Content-Type': 'application/json' });
      res.end(JSON.stringify({ error: {
        type: fault === 529 ? 'overloaded_error' : 'rate_limit_exceeded', message: keyA,
      } }));
      return;
    }
    if (who === 'B' && JSON.parse(text).stream) {
      res.writeHead(200, { 'Content-Type': 'text/event-stream; charset=utf-8' });
      firstSent = performance.now();
      res.write(first);
      await delay(300);
      secondSent = performance.now();
      res.end(second);
      return;
    }
    res.writeHead(200, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify({ who, usage: { total_tokens: 9 } }));
  });
}
const openai = mock(false);
const anthropic = mock(true);
async function listen(server) {
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  return 'http://127.0.0.1:' + server.address().port;
}
function ctl(args, input) {
  const c = spawnSync(path.join(cwd, 'lumactl.exe'), ['--data-dir', data, ...args], {
    cwd, windowsHide: true, input, encoding: 'utf8', timeout: 15000,
  });
  tracked.add(c.pid);
  safe(c.stderr || '');
  assert.equal(c.status, 0);
  return JSON.parse(safe(c.stdout));
}
function mcp(method) {
  const req = { jsonrpc: '2.0', id: 1, method, params: { name: 'get_ai_quota_health', arguments: {} } };
  const { result, error } = ctl(['mcp'], JSON.stringify(req) + '\n');
  assert(!error && !result.isError);
  return result.tools || JSON.parse(result.content[0].text);
}

let app, browser, page;
try {
  await watcher.ready;
  fs.mkdirSync(cwd);
  for (const file of ['LumaBrowse.exe', 'lumactl.exe', 'WebView2Loader.dll']) {
    fs.copyFileSync(path.join(path.dirname(original), file), path.join(cwd, file));
  }
  const baseUrl = await listen(openai);
  const messagesUrl = await listen(anthropic);
  const managerPort = await getFreePort();
  const manager = 'http://127.0.0.1:' + managerPort;
  app = spawn(path.join(cwd, 'LumaBrowse.exe'), [], {
    cwd, windowsHide: true, stdio: 'ignore',
    env: { ...process.env, LUMA_TEST_CDP_PORT: String(managerPort) },
  });
  tracked.add(app.pid);
  await waitForHttp(manager + '/json/version');
  browser = await chromium.connectOverCDP(manager);
  page = browser.contexts()[0].pages()[0];
  page.setDefaultTimeout(12000);
  const errors = [];
  page.on('pageerror', (err) => errors.push(err.name));
  await page.waitForSelector('[data-row-profile-id]');
  const cmd = async (action, args = {}) =>
    safe(await invoke(page, 'ai_quota_command', { input: { action, ...args } }));
  const controlPort = await getFreePort();
  const control = 'http://127.0.0.1:' + controlPort + '/api/v1/ai-quota/health';
  const enabled = await invoke(page, 'set_control_api_enabled', { enabled: true, port: controlPort });
  const { token } = JSON.parse(fs.readFileSync(path.join(data, 'control_api.json'), 'utf8'));
  assert(token && token !== bearer);
  secrets.push(token);
  safe(enabled);
  const health = async () => body(await checkedFetch(control, { headers: { Authorization: 'Bearer ' + token } }));
  safe(await (await checkedFetch(control, {}, 401)).text());
  assert.equal((await health()).gatewayRunning, false);
  const add = async (name, priority, apiKey, provider, endpoint) => {
    const v = await cmd('add', {
      name, priority, apiKey, provider, mode: 'api_key', group: 'local', baseUrl: endpoint,
      modelFilter: provider === 'anthropic' ? 'claude-' : 'gpt-',
    });
    return v.accounts.find((a) => a.name === name).id;
  };
  const a = await add('A', 1, keyA, 'openai_compatible', baseUrl);
  const b = await add('B', 2, keyB, 'openai_compatible', baseUrl);
  const c = await add('C', 3, keyC, 'anthropic', messagesUrl);
  const port = await getFreePort();
  await cmd('gateway', { enabled: true, independent: true, port, token: bearer });
  const gateway = 'http://127.0.0.1:' + port;
  const post = async (id, count, stream = false) => {
    const msg = id === c;
    const r = await checkedFetch(gateway + (msg ? '/v1/messages' : '/v1/responses'), {
      method: 'POST',
      headers: { Authorization: 'Bearer ' + bearer, 'Content-Type': 'application/json', Cookie: 'drop=1' },
      body: JSON.stringify({ model: msg ? 'claude-local' : 'gpt-local', stream }),
    });
    assert.equal(r.headers.get('x-luma-account-id'), id);
    assert.equal(r.headers.get('x-luma-failover-count'), String(count));
    assert.equal(r.headers.get('cache-control'), 'no-store');
    assert(!r.headers.has('x-upstream-debug'));
    return r;
  };
  safe(await (await checkedFetch(gateway + '/v1/models', {}, 401)).text());
  const firstAccount = async () => (await cmd('status')).accounts.find((x) => x.id === a);
  const useA = async () => {
    await waitForCondition(async () => (await firstAccount()).status === 'ready', 36500, 250, 'automatic recovery');
    await cmd('activate', { accountId: a });
  };
  for (const [i, mode, expected, streak, reason] of [
    [1, 429, 2, 0, 'HTTP 429 限流自动切换'],
    [2, 'reset', 15, 1, '网络超时/连接中断自动切换'],
    [3, 529, 30, 2, '上游过载/5xx 自动切换'],
  ]) {
    if (i > 1) await useA();
    fault = mode;
    const start = calls.length;
    assert.equal((await body(await post(b, 1))).who, 'B');
    assert.deepEqual(calls.slice(start), ['A', 'B']);
    const account = await firstAccount();
    assert.equal(account.status, 'cooldown');
    assert.equal(account.consecutiveErrors, streak);
    assert.equal(account.lastError, reason);
    assert(account.nextResetSecs > 0 && account.nextResetSecs <= expected);
    const duration = account.cooldownUntilMs - account.lastCheckedMs;
    assert(Math.abs(duration - expected * 1000) < 150);
    console.log('PASS [' + i + '/7] ' + mode + ' -> B, one failover, cooldown ' + expected + 's');
  }

  const response = await post(b, 0, true);
  assert.equal(response.headers.get('x-accel-buffering'), 'no');
  assert.match(response.headers.get('content-type'), /^text\/event-stream/);
  const reader = response.body.getReader();
  const decoder = new TextDecoder();
  let text = '';
  while (text.length < first.length) {
    const part = await reader.read();
    assert(!part.done);
    text += decoder.decode(part.value, { stream: true });
  }
  const firstReceived = performance.now();
  assert.equal(safe(text), first);
  assert.equal(secondSent, undefined, 'First SSE event was buffered until the second send');
  for (;;) {
    const part = await reader.read();
    if (part.done) break;
    text += decoder.decode(part.value, { stream: true });
  }
  assert.equal(safe(text + decoder.decode()), first + second);
  assert(firstReceived < secondSent && secondSent - firstSent >= 285);
  console.log('PASS [4/7] first SSE event received at +' + Math.round(firstReceived - firstSent)
    + 'ms, second sent at +' + Math.round(secondSent - firstSent) + 'ms');

  assert.equal((await body(await post(c, 0))).who, 'C');
  const usage = await cmd('status');
  assert.equal(usage.todayRequests, 5);
  assert.equal(usage.todayFailovers, 3);
  assert.equal(usage.todayTokens, 48);
  assert.equal(usage.accounts.find((x) => x.id === b).todayTokens, 39);
  assert.deepEqual(calls, ['A', 'B', 'A', 'B', 'A', 'B', 'B', 'C']);
  console.log('PASS [5/7] Anthropic Messages, independent auth, exact JSON and SSE token counts');

  const before = calls.length;
  const checkHealth = (h) => {
    assert(h.ok && h.gatewayRunning);
    assert.equal(h.gatewayPort, port);
    assert.equal(h.readyCount, 2);
    assert.equal(h.cooldownCount, 1);
    assert.equal(h.errorCount, 0);
    assert.deepEqual(h.selected, { openai: b, anthropic: c });
    assert.equal(h.accounts.length, 3);
    for (const row of h.accounts) {
      assert(Number.isInteger(row.healthScore) && row.healthScore >= 0 && row.healthScore <= 100);
      assert(Number.isInteger(row.avgLatencyMs) && row.avgLatencyMs > 0);
      assert(!('maskedKey' in row || 'apiKey' in row || 'token' in row || 'baseUrl' in row));
    }
    assert(h.accounts.find((x) => x.id === a).healthScore < h.accounts.find((x) => x.id === b).healthScore);
  };
  checkHealth(await cmd('self_test'));
  checkHealth(await health());
  checkHealth(ctl(['ai-quota-health']));
  const tool = mcp('tools/list').find((t) => t.name === 'get_ai_quota_health');
  assert(tool?.annotations.readOnlyHint);
  checkHealth(mcp('tools/call'));
  assert.equal(calls.length, before);
  console.log('PASS [6/7] IPC, authenticated Control API, lumactl and MCP health, no credential leakage');

  await page.locator('[data-nav="ai-quota"]').click();
  await page.getByTestId('ai-quota-page').waitFor();
  const weighted = page.getByRole('button', { name: '智能健康加权' });
  await weighted.click();
  await waitForCondition(async () => (await health()).strategy === 'health_weighted');
  const row = page.getByTestId('quota-account').filter({ has: page.getByRole('heading', { name: 'B', exact: true }) });
  await row.getByText(/^健康 \d+$/).waitFor();
  await row.getByText(/首包 \d+ ms/).waitFor();
  await page.getByTestId('ai-self-test').click();
  await page.getByText('网关自检通过', { exact: true }).first().waitFor();
  await page.getByTestId('ai-guide').click();
  const claude = page.getByRole('heading', { name: 'Claude Code · settings.json', exact: true })
    .locator('xpath=ancestor::article[1]');
  // Check the copy affordance without overwriting the user's actual clipboard.
  assert(await claude.getByRole('button', { name: '复制配置' }).isEnabled());
  safe(await page.locator('body').innerText());
  assert.deepEqual(errors, []);
  assert.equal(calls.length, before);
  fault = 0;
  await cmd('set_strategy', { strategy: 'priority' });
  await useA();
  assert.equal((await body(await post(a, 0))).who, 'A');
  const restored = await firstAccount();
  assert.equal(restored.consecutiveErrors, 0);
  assert.equal(restored.status, 'ready');
  const poolBytes = fs.readFileSync(path.join(data, 'quota_pool.dpapi'));
  for (const secret of secrets) assert(!poolBytes.includes(secret));
  await cmd('gateway', { enabled: false });
  assert.equal((await health()).gatewayRunning, false);
  console.log('PASS [7/7] visible health and latency, strategy, self-test, Claude Code, half-open reset');
} finally {
  if (page) await invoke(page, 'window_close').catch(() => {});
  if (browser) await browser.close().catch(() => {});
  if (app && app.exitCode === null) {
    const done = once(app, 'exit');
    await Promise.race([done, delay(2000)]);
    if (app.exitCode === null) app.kill();
    await done;
  }
  for (const server of [openai, anthropic]) {
    server.closeAllConnections();
    server.close();
  }
  const fg = await watcher.stopAndCount(tracked);
  console.log('Observed foreground activations: ' + fg.count);
  assert.equal(path.dirname(fs.realpathSync(dir)), artifacts);
  await delay(900);
  await fs.promises.rm(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  assert.equal(fg.count, 0, 'Gateway test unexpectedly took focus');
}
console.log('ALL PASS: e2e-v46-ai-gateway.mjs');
