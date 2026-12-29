// Playwright only drives the packaged manager. All profile operations go through
// the same local transports that a real desktop user or MCP client uses.
import assert from 'node:assert/strict';
import { execFile, spawn } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { promisify } from 'node:util';
import { chromium } from 'playwright';
import {
  getFreePort, invoke, startForegroundWatcher, waitForCondition, waitForHttp,
} from './e2e-v340-phase3-companions-cloud.mjs';

const exe = path.resolve(process.argv[2] || 'artifacts/release-v4.3.0/LumaBrowse.exe');
const cwd = path.dirname(exe);
const ctl = path.join(cwd, 'lumactl.exe');
assert(fs.existsSync(exe) && fs.existsSync(ctl), 'Expected both packaged binaries');
const artifacts = fs.realpathSync(path.resolve(import.meta.dirname, '../artifacts'));
const dir = fs.mkdtempSync(path.join(artifacts, 'v430-runtime-'));
const tracked = new Set();
const watcher = startForegroundWatcher();
const fixture = http.createServer((_req, res) => {
  res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8', 'Cache-Control': 'no-store' });
  res.end(`<!doctype html><meta charset="utf-8"><title>Runtime fixture</title>
    <button hidden>Hidden</button>
    <main><button id="send">提交</button><input id="entry" placeholder="搜索">
    <input type="password" value="private-test-marker">
    <output id="result">等待</output></main>
    <script>
      let clicks = 0, inputs = 0, changes = 0;
      const box = document.getElementById('entry');
      box.oninput = () => inputs++;
      box.onchange = () => changes++;
      document.getElementById('send').onclick = () => {
        document.getElementById('result').textContent =
          [++clicks, box.value, inputs, changes].join('/');
      };
    </script>`);
});

const cliOptions = { cwd, windowsHide: true, encoding: 'utf8', timeout: 35000 };
async function cli(...args) {
  const pending = promisify(execFile)(ctl, ['--data-dir', dir, ...args], cliOptions);
  tracked.add(pending.child.pid);
  const { stdout } = await pending;
  return JSON.parse(stdout);
}
async function mcp(requests) {
  const child = execFile(ctl, ['--data-dir', dir, 'mcp'], cliOptions);
  tracked.add(child.pid);
  let buffer = '';
  child.stdout.on('data', (s) => { buffer += s; });
  const done = new Promise((resolve, reject) => {
    child.once('error', reject);
    child.once('close', resolve);
  });
  child.stdin.end(requests.map((params, id) => JSON.stringify({
    jsonrpc: '2.0', id, method: params ? 'tools/call' : 'tools/list', params: params || {},
  })).join('\n') + '\n');
  assert.equal(await done, 0);
  const replies = buffer.trim().split(/\r?\n/).map((s) => JSON.parse(s));
  assert.equal(replies.length, requests.length);
  return replies.map(({ result, error }, i) => {
    assert(!error, JSON.stringify(error));
    if (!requests[i]) return result.tools;
    const text = result.content[0].text;
    return result.isError ? { error: text } : JSON.parse(text);
  });
}

let app, browser, page, id;
try {
  await watcher.ready;
  await new Promise((resolve, reject) => fixture.once('error', reject).listen(0, '127.0.0.1', resolve));
  const url = `http://127.0.0.1:${fixture.address().port}/runtime?token=fixture-only#local`;
  const managerPort = await getFreePort();
  const managerUrl = `http://127.0.0.1:${managerPort}`;
  app = spawn(exe, [], {
    cwd, windowsHide: true, stdio: 'ignore',
    env: { ...process.env, LUMA_DATA_DIR: dir, LUMA_TEST_BACKGROUND: '1', LUMA_TEST_CDP_PORT: String(managerPort) },
  });
  tracked.add(app.pid);
  await waitForHttp(managerUrl + '/json/version');
  browser = await chromium.connectOverCDP(managerUrl);
  page = browser.contexts()[0].pages()[0];
  page.setDefaultTimeout(15000);
  await page.waitForSelector('[data-row-profile-id]');
  id = (await invoke(page, 'list_profiles'))[0].id;
  const port = await getFreePort();
  await invoke(page, 'set_control_api_enabled', { enabled: true, port });
  const { token } = JSON.parse(fs.readFileSync(path.join(dir, 'control_api.json'), 'utf8'));
  const request = async (route, body, expected = 200) => {
    const response = await fetch(`http://127.0.0.1:${port}/api/v1/${route}`, {
      method: body === undefined ? 'GET' : 'POST',
      headers: { Authorization: 'Bearer ' + token, 'Content-Type': 'application/json' },
      body: JSON.stringify(body), signal: AbortSignal.timeout(30000),
    });
    const data = await response.json();
    assert.equal(response.status, expected, route + ' ' + (data.error ?? response.status));
    if (expected === 423) {
      assert.equal(response.statusText, 'Locked');
      assert.match(data.error, /人工接管中.*剩余 \d+s.*交还 AI/);
    }
    return data;
  };
  const profile = (op, body, status) => request(`profiles/${id}/${op}`, body, status);
  const timeline = () => profile('ai-activity');
  const snapshot = () => profile('page/snapshot', {});
  const session = await profile('open', { mode: 'headless', urls: [url] });
  tracked.add(session.pid);
  assert.equal(session.mode, 'headless');
  await waitForHttp(`http://127.0.0.1:${session.cdpPort}/json/version`);
  await waitForCondition(async () => (await snapshot()).url === url, 10000, 100, 'loopback page');
  const idle = await profile('page/wait-idle', { quietMs: 250 });
  assert(idle.idle && idle.elapsedMs >= 250 && idle.readyState === 'complete');
  assert.equal(idle.url, url);
  const initial = await snapshot();
  assert.equal(initial.title, 'Runtime fixture');
  assert(initial.viewport.width > 0 && initial.viewport.height > 0);
  assert.deepEqual(initial.elements.map((el) => el.ref), ['e1', 'e2', 'e3']);
  assert.match(initial.compactTree, /^\[e1\] button "提交"\n\[e2\] input\[text\] "搜索"/);
  assert(!JSON.stringify(initial).includes('private-test-marker'));
  console.log('PASS [1/8] Headless snapshot, visibility, stable refs and password redaction');

  assert((await profile('page/type', { ref: 'e2', text: 'hello' })).typed);
  assert((await profile('page/click', { refId: 'e1' })).clicked);
  assert((await snapshot()).excerpt.includes('1/hello/1/1'));
  await profile('page/click', { ref: 'e1"]', text: '提交' }, 409);
  const diag = await profile('page/diagnostics');
  assert(diag.responsive && diag.healthy && diag.interactiveCount >= 3);
  assert.equal(diag.activity.profileId, id);
  assert.equal(diag.activity.humanTakeover, false);
  assert((await invoke(page, 'page_wait_idle', { profileId: id, args: { quietMs: 150 } })).idle);
  assert.equal((await invoke(page, 'page_snapshot', { profileId: id })).elements[1].value, 'hello');
  console.log('PASS [2/8] Ref type, input/change, click, validation, wait-idle and diagnostics');

  // A synthetic title change only. No external challenge site or verification flow.
  const localEval = (expression) => invoke(page, 'page_eval_js', { profileId: id, args: { expression } });
  await localEval("document.title = 'HTTP 429'");
  await waitForCondition(async () => (await timeline()).status === 'needs_human', 8000, 100, '429 alert');
  await localEval("document.title = 'Runtime fixture'");
  await waitForCondition(async () => !(await timeline()).alertReason, 8000, 100, 'cleared alert');
  await localEval("document.title = 'Just a moment...'");
  await waitForCondition(async () => (await timeline()).status === 'needs_human', 8000, 100, 'title-only alert');
  for (let i = 0; i < 2; i++) assert((await profile('page/diagnostics')).needsHuman);
  const attention = await timeline();
  assert.equal(attention.recentEvents.filter((e) => e.kind === 'alert' && e.summary.includes('人机验证')).length, 1);
  assert(!JSON.stringify(attention).includes('fixture-only'));
  assert(!JSON.stringify(attention).includes('hello'));
  await page.getByTestId('topbar-running-pill').click();
  const cue = page.getByTestId(`quick-run-activity-${id}`);
  await cue.waitFor();
  assert.match(await cue.innerText(), /需人工介入/);
  await cue.click();
  await page.getByTestId('viewer-screencast-img').waitFor();
  await page.getByText('检测到人机验证，请人工接管', { exact: true }).first().waitFor();
  console.log('PASS [3/8] Title-only cue, deduplication, timeline privacy and quick viewer');

  await page.getByTestId('viewer-takeover').click();
  await page.getByTestId('viewer-release').waitFor();
  const locked = await timeline();
  assert.equal(locked.status, 'human_takeover');
  assert(locked.takeoverRemainingSecs > 100 && locked.takeoverRemainingSecs <= 120);
  assert.equal(locked.alertReason, null);
  await page.getByRole('button', { name: '延长', exact: true }).click();
  await waitForCondition(async () => (await timeline()).recentEvents[0].id > locked.recentEvents[0].id);
  for (const [op, args] of [
    ['page/click', { ref: 'e1' }], ['page/type', { ref: 'e2', text: 'blocked' }],
    ['page/eval', { expression: '1' }], ['page/recover', {}], ['close', {}],
  ]) await profile(op, args, 423);
  await request('sync-broadcast', { profileIds: [id], action: { type: 'reload' } }, 423);
  assert((await snapshot()).excerpt.includes('1/hello/1/1'));
  assert((await profile('page/diagnostics')).activity.humanTakeover);
  assert((await profile('screenshot')).dataBase64.length > 500);
  const overview = await request('ai-activity');
  assert.equal(overview.length, 1);
  assert.equal(overview[0].recentEvents.length, 8);
  assert(overview[0].recentEvents.some((e) => e.kind === 'takeover' && !e.ok));
  console.log('PASS [4/8] Viewer lock and extension, HTTP 423, read-only HTTP 200, overview');

  const invokeTool = (name, args = {}) => ({ name, arguments: { id, ...args } });
  const [tools, activity, denial, tree, diagnostic, quiet] = await mcp([
    null, invokeTool('get_ai_activity'), invokeTool('page_click', { ref: 'e1' }),
    invokeTool('page_snapshot'), invokeTool('page_diagnostics'), invokeTool('page_wait_idle', { quietMs: 150 }),
  ]);
  for (const name of ['get_ai_activity', 'page_snapshot', 'page_wait_idle', 'page_diagnostics', 'page_recover']) {
    assert(tools.some((tool) => tool.name === name), name);
  }
  assert(activity.humanTakeover && diagnostic.activity.humanTakeover && quiet.idle);
  assert.match(denial.error, /423/);
  assert.equal(tree.elements[1].value, 'hello');
  assert.equal((await cli('get_ai_activity', String(id))).status, 'human_takeover');
  assert.equal((await cli('page-snapshot', String(id))).elements[0].ref, 'e1');
  console.log('PASS [5/8] Packaged lumactl and stdio MCP schema, dispatch and lock parity');

  await localEval("document.title = 'Runtime fixture'");
  await page.getByTestId('viewer-release').click();
  await page.getByTestId('viewer-takeover').waitFor();
  assert.equal((await timeline()).humanTakeover, false);
  assert((await profile('page/click', { ref: 'e1' })).clicked);
  assert((await snapshot()).excerpt.includes('2/hello/1/1'));
  await cli('page-type', String(id), '--ref', 'e2', 'cli');
  await cli('page-click', String(id), '--ref', 'e1');
  assert((await snapshot()).excerpt.includes('3/cli/2/2'));
  const history = (await timeline()).recentEvents;
  assert(history.length > 8 && history.length <= 40);
  assert(history.every((ev, i) => !i || history[i - 1].id > ev.id));
  assert(history.some((e) => e.summary === 'page_click' && e.ok && Number.isInteger(e.durationMs)));
  await page.getByTestId('viewer-timeline').click();
  await page.locator('details[open]').getByText(/\d+ ms/).first().waitFor();
  await page.getByTestId('viewer-close-btn').click();
  await page.getByTestId('live-ai-viewer-modal').waitFor({ state: 'hidden' });
  console.log('PASS [6/8] Release, resumed writes, CLI refs and timestamped viewer history');

  // A lock acquired during the sleep must stop the next macro step.
  const macro = await invoke(page, 'save_rpa_macro', {
    macroItem: {
      id: '', name: 'Runtime gate',
      steps: [
        { type: 'eval', expression: 'window.macroStarted = true' },
        { type: 'sleep', ms: 1800 },
        { type: 'click', selector: '#send' },
      ],
    },
  });
  const inFlight = request('rpa/run', { profileIds: [id], macroId: macro.id }, 423);
  await waitForCondition(async () => (await localEval('window.macroStarted')).result, 5000, 50, 'macro start');
  const temporary = await invoke(page, 'set_profile_human_takeover', {
    profileId: id, active: true, durationSecs: 1, reason: '交互测试',
  });
  assert.equal(temporary.takeoverRemainingSecs, 15);
  await inFlight;
  assert((await snapshot()).excerpt.includes('3/cli/2/2'));
  await invoke(page, 'delete_rpa_macro', { macroId: macro.id });
  await waitForCondition(async () => !(await timeline()).humanTakeover, 19000, 500, 'takeover expiry');
  const expired = await invoke(page, 'get_profile_ai_timeline', { profileId: id });
  assert.equal(expired.takeoverUntil, null);
  assert.equal(expired.takeoverReason, null);
  assert.equal(expired.takeoverRemainingSecs, 0);
  assert((await profile('page/click', { ref: 'e1' })).clicked);
  console.log('PASS [7/8] Mid-macro lock, minimum duration, lazy expiry and resumed writes');

  await localEval("document.cookie = 'wave=43; path=/'");
  await profile('page/open-url', { url: 'about:blank' });
  await waitForCondition(async () => (await profile('page/diagnostics')).url === 'about:blank');
  const [restored] = await mcp([invokeTool('page_recover')]);
  assert(restored.recovered && restored.url === url, JSON.stringify(restored));
  assert((await profile('page/wait-idle', {})).idle);
  assert.equal((await snapshot()).url, url);
  assert.match((await localEval('document.cookie')).result, /wave=43/);
  const boot = await invoke(page, 'get_bootstrap_state', { compact: false });
  assert.equal(boot.running.find((s) => s.profileId === id).pid, session.pid);
  assert((await timeline()).recentEvents.some((e) => e.kind === 'recovery' && e.ok));
  await profile('close', {});
  assert.deepEqual(await request('ai-activity'), []);
  await profile('ai-activity', undefined, 404);
  console.log('PASS [8/8] Same-process recovery from blank, cookie continuity and exit pruning');
} finally {
  fixture.closeAllConnections();
  fixture.close();
  if (page && id) await invoke(page, 'close_profile', { id }).catch(() => {});
  if (browser) await browser.close().catch(() => {});
  if (app && app.exitCode === null) app.kill();
  await new Promise((resolve) => setTimeout(resolve, 700));
  const fg = await watcher.stopAndCount(tracked);
  console.log('Observed foreground activations: ' + fg.count);
  assert.equal(fg.count, 0, 'Unexpected foreground activation');
  assert.equal(path.dirname(fs.realpathSync(dir)), artifacts);
  fs.rmSync(dir, { recursive: true, force: true, maxRetries: 8, retryDelay: 180 });
}
console.log('ALL PASS: e2e-v43-ai-runtime.mjs');
