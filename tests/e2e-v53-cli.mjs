// Compare two packaged CLIs against the same synthetic loopback endpoint.
// The fixture records requests and never executes or forwards an action.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { once } from 'node:events';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { hash, root } from './v50-fixture.mjs';

const artifacts = path.join(root, 'artifacts');
const { version } = JSON.parse(fs.readFileSync(path.join(root, 'package.json')));
const label = 'LumaBrowse-v' + version + '-Windows-x64';
const current = path.join(artifacts, 'release-v' + version, label);
assert(process.argv[2], 'Provide an extracted v5.2.0 package under artifacts/');
const previous = path.resolve(process.argv[2]);
const checksums = fs.readFileSync(path.join(current, 'SHA256SUMS.txt'), 'utf8').trim().split(/\r?\n/);
const digest = Object.fromEntries(checksums.map(row => row.split('  ').reverse()))['lumactl.exe'];
const temp = fs.mkdtempSync(path.join(artifacts, 'cli-'));
assert.equal(fs.realpathSync(temp), temp);
Object.assign(process.env, { TEMP: temp, TMP: temp, LUMA_QA_ROOT: temp, LUMA_DATA_DIR: temp,
  LUMA_KERNELS_DIR: temp, LUMA_TEST_BACKGROUND: '1', LUMA_BACKGROUND_TEST: '1' });
const { startForegroundWatcher } = await import('./e2e-v340-phase3-companions-cloud.mjs');
const watcher = startForegroundWatcher();
const seen = new Set();
const token = randomBytes(32).toString('hex');
const requests = [];
const server = http.createServer(async (req, res) => {
  if (req.headers.authorization !== 'Bearer ' + token || !req.url.startsWith('/api/v1/')) {
    return res.writeHead(401).end();
  }
  let body = '';
  for await (const chunk of req) body += chunk;
  requests.push([req.method, req.url, body]);
  const reply = JSON.stringify({ ok: true, route: req.url });
  res.writeHead(200, { 'Content-Type': 'application/json', 'Content-Length': Buffer.byteLength(reply),
    'Connection': 'close' }).end(reply);
});

const cases = [
  'profiles', 'windows', 'status', 'summary', 'projects', 'tabs', 'memory', 'align-geo 1',
  'align-profile-geo 1 --probe-if-missing', 'align_profile_geo 1', 'freeze-inactive-tabs 1 target',
  'freeze_inactive_tabs 1', 'cache-scan', 'cache-clean', 'cache-clean 1', 'memory-optimize',
  'integrity', 'kernels-health', 'kernels-repair', 'hibernated', 'hibernate-all', 'audit-fleet',
  'audit-fix-all', 'rpa-list', 'hibernate 1', 'wake 1 --headless', 'snapshots 1',
  'snapshot-create 1 Test label', 'rpa-run fixture 1,2', 'open 1 --headless', 'mode 1 visible',
  'screenshot 1', 'audit 1', 'ai-quota-health', 'get-ai-quota-health', 'get_ai_quota_health',
  'ai-activity', 'ai-activity 1', 'get-ai-activity 1', 'get_ai_activity 1',
  'page-snapshot 1 main 10 400', 'page-wait-idle 1 100 1000', 'page-diagnostics 1',
  'page-recover 1', 'page-open 1 http://127.0.0.1/', 'page-dom 1 main', 'page-click 1 main',
  'page-type 1 input example', 'page-eval 1 document.title', 'close 1', 'clone 1', 'cdp 1',
  'hot-swap 1 direct',
];
const invalid = ['open 0', 'align-geo a', 'mode 0 unknown', 'rpa-run abc', 'page-click 1', 'unknown'];
const rpc = (id, method, params) => ({ jsonrpc: '2.0', id, method, params });

async function exercise(source, expectedHash, expectedVersion) {
  assert(source.startsWith(artifacts + path.sep) && fs.realpathSync(source) === source);
  const data = path.join(temp, 'data-' + expectedVersion);
  fs.mkdirSync(data);
  const exe = path.join(data, 'lumactl.exe');
  const from = path.join(source, 'lumactl.exe');
  assert(fs.lstatSync(from).isFile());
  fs.copyFileSync(from, exe);
  assert.equal(hash(exe), expectedHash);
  const results = [];
  async function run(command, lines = [], status = 0) {
    const child = spawn(exe, ['--data-dir', data, ...command.split(' ')],
      { cwd: data, windowsHide: true, timeout: 25000, stdio: ['pipe', 'pipe', 'pipe'] });
    seen.add(child.pid);
    const done = once(child, 'close');
    let out = '', err = '';
    child.stdout.setEncoding('utf8').on('data', s => { out += s; });
    child.stderr.setEncoding('utf8').on('data', s => { err += s; });
    child.stdin.end(lines.map(row => JSON.stringify(row)).join('\n') + '\n');
    const [code] = await done;
    assert(!out.includes(token) && !err.includes(token), 'Credential in CLI response');
    assert.equal(code, status, command + ': ' + err.slice(0, 100));
    const parsed = out.trim() ? out.trim().split(/\r?\n/).map(row => JSON.parse(row)) : [];
    results.push({ command, code, parsed, err });
    return parsed;
  }
  fs.writeFileSync(path.join(data, 'public_snapshot.json'), JSON.stringify({
    version: 'fixture', apiEnabled: true, windows: [{ id: 1, name: 'Sample' }],
    projects: [{ name: 'Example', count: 1 }], projectLayouts: {},
  }));
  const offline = await run('mcp', [rpc(1, 'tools/list')]);
  assert.equal(offline[0].result.tools.length, 4);
  fs.writeFileSync(path.join(data, 'control_api.json'), JSON.stringify({ token, port: server.address().port }));
  for (const command of cases) await run(command);
  for (const command of invalid) await run(command, [], 2);
  const [init, ping, list] = await run('mcp', [rpc(1, 'initialize'), rpc(2, 'ping'), rpc(3, 'tools/list')]);
  assert.equal(init.result.serverInfo.version, expectedVersion);
  init.result.serverInfo.version = '<version>';
  assert.deepEqual(ping.result, {});
  const tools = list.result.tools;
  assert(tools.length > 30 && new Set(tools.map(t => t.name)).size === tools.length);
  const calls = tools.map((tool, i) => rpc(i + 10, 'tools/call', {
    name: tool.name, arguments: { id: 1, profileId: 1, profileIds: [1], proxy: 'direct', mode: 'headless',
      label: 'Demo', url: 'http://127.0.0.1/', selector: 'main', expression: 'document.title' },
  }));
  const replies = await run('mcp', calls);
  assert.equal(replies.length, tools.length);
  for (const [i, reply] of replies.entries()) {
    assert.equal(reply.id, calls[i].id);
    assert.equal(reply.result?.isError, false, tools[i].name);
  }
  return { results, requests: requests.splice(0), toolCount: tools.length };
}
try {
  await watcher.ready;
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  const baseline = await exercise(previous, '5c9e89a726f59d4e1cbf282552f682cb9f205c3619cd4109f6cf8b4afccfd115', '5.2.0');
  const candidate = await exercise(current, digest, version);
  assert.deepEqual(candidate, baseline, 'CLI, MCP or route behavior changed');
  console.log('PASS', cases.length, 'valid CLI cases,', invalid.length, 'invalid cases,',
    candidate.toolCount, 'MCP tools,', candidate.requests.length, 'loopback requests per version');
} finally {
  server.closeAllConnections();
  server.close();
  const result = await watcher.stopAndCount(seen);
  console.log('Observed foreground activations: ' + result.count);
  assert.equal(path.dirname(fs.realpathSync(temp)), artifacts);
  await fs.promises.rm(temp, { recursive: true, maxRetries: 8, retryDelay: 200 });
  assert.equal(result.count, 0);
}
console.log('ALL PASS: CLI/MCP release comparison');
