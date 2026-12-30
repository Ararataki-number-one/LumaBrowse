// Run each suite in its own short-lived root, using a copy of the validated payload.
// Usage: node tests/run-packaged.mjs [smoke|chrome|edge|v45|...]
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';

const root = path.resolve(import.meta.dirname, '..');
const { version } = JSON.parse(fs.readFileSync(path.join(root, 'package.json'), 'utf8'));
assert.match(version, /^\d+\.\d+\.\d+$/);
const artifacts = path.join(root, 'artifacts');
const payload = path.join(artifacts, 'release-v' + version, 'LumaBrowse-v' + version + '-Windows-x64');
function checkDirectory(dir) {
  const stat = fs.lstatSync(dir);
  assert(stat.isDirectory() && !stat.isSymbolicLink(), 'Unsafe directory: ' + dir);
  assert.equal(fs.realpathSync(dir).toLowerCase(), dir.toLowerCase());
}
for (const dir of [artifacts, path.dirname(payload), payload]) checkDirectory(dir);
const hashes = new Map();
const hash = file => createHash('sha256').update(fs.readFileSync(file)).digest('hex');
for (const line of fs.readFileSync(path.join(payload, 'SHA256SUMS.txt'), 'utf8').trimEnd().split(/\r?\n/)) {
  const match = /^([a-f0-9]{64})  (.+)$/.exec(line);
  assert(match && !hashes.has(match[2]), 'Malformed or duplicate checksum entry');
  hashes.set(match[2], match[1]);
}
const suites = {
  smoke: null,
  chrome: 'v51-fingerprint-matrix',
  edge: 'v51-fingerprint-matrix',
  v52: 'v52-idle-tabs',
  v55: 'v55-safe-imports',
  v45: 'v45-antidetect-arena',
  v46: 'v46-ai-gateway',
  v44: 'v44-maintenance',
  v43: 'v43-ai-runtime',
  v41: 'v41-power',
  v40: 'v40-ultimate',
  v37: 'v37-memory-headless',
};
const selected = process.argv.length > 2 ? process.argv.slice(2) : Object.keys(suites);
for (const name of selected) assert(Object.hasOwn(suites, name), 'Unknown suite: ' + name);
const logDir = fs.mkdtempSync(path.join(artifacts, 'checks-v' + version + '-'));
console.log('Logs:', logDir);
const results = [];
async function run(name) {
  const sandbox = fs.mkdtempSync(path.join(artifacts, 'qa-'));
  const bin = path.join(sandbox, 'bin');
  const exe = path.join(bin, 'LumaBrowse.exe');
  const log = path.join(logDir, name + '.log');
  const startedAt = new Date();
  try {
    fs.mkdirSync(bin);
    for (const file of ['LumaBrowse.exe', 'lumactl.exe', 'WebView2Loader.dll']) {
      const src = path.join(payload, file);
      assert(fs.lstatSync(src).isFile());
      const dest = path.join(bin, file);
      fs.copyFileSync(src, dest, fs.constants.COPYFILE_EXCL);
      assert.equal(hash(dest), hashes.get(file), 'Payload hash mismatch: ' + file);
    }
    const env = {
      ...process.env, TEMP: sandbox, TMP: sandbox, LUMA_QA_ROOT: sandbox,
      LUMA_KERNELS_DIR: path.join(sandbox, 'kernels'), LUMA_DATA_DIR: path.join(sandbox, 'data'),
      LUMA_TEST_BACKGROUND: '1', LUMA_BACKGROUND_TEST: '1',
    };
    for (const k of Object.keys(env)) {
      if (/^(WEBVIEW2_(USER_DATA_FOLDER|ADDITIONAL_BROWSER_ARGUMENTS)|LUMA_TEST_CDP_PORT)$/i.test(k))
        delete env[k];
    }
    const suite = suites[name];
    const args = suite ? ['tests/e2e-' + suite + '.mjs', exe]
      : ['-NoProfile', '-NonInteractive', '-File', 'scripts/Test-Windows.ps1', '-Executable', exe];
    if (name === 'edge') args.push('--edge');
    const fd = fs.openSync(log, 'wx');
    let exit;
    try {
      exit = await new Promise((resolve, reject) => {
        const child = spawn(suite ? process.execPath : 'powershell.exe', args,
          { env, cwd: root, windowsHide: true, stdio: ['ignore', fd, fd] });
        child.once('error', reject);
        child.once('close', (code, signal) => resolve({ code, signal }));
      });
    } finally {
      fs.closeSync(fd);
    }
    const lines = fs.readFileSync(log, 'utf8').split(/\r?\n/).filter(Boolean);
    const foreground = lines.filter(s => s.startsWith('Observed foreground activations:'));
    const last = lines.at(-1);
    for (const line of lines) {
      if (/^(System engine|PASS live|Observed foreground activations|ALL PASS|PASS silent)/.test(line))
        console.log(line);
    }
    assert.equal(exit.code, 0, name + ' failed: ' + JSON.stringify(exit) + '\n' + lines.slice(-18).join('\n'));
    assert.deepEqual(foreground, ['Observed foreground activations: 0']);
    assert.match(last, suite ? /^ALL PASS:/ : /^PASS silent background smoke test/);
    if (name === 'edge' || name === 'chrome') {
      assert(lines.some(s => s.startsWith(name === 'edge' ? 'System engine Microsoft Edge ' : 'System engine Google Chrome ')));
      for (const os of ['windows', 'macos']) assert(lines.includes('PASS live ' + os + ' 100/100 A+ liveVerified true'));
      assert.match(last, /15\/15/);
    }
    return { name, startedAt, elapsedMs: Date.now() - startedAt, foregroundActivations: 0, last, logSha256: hash(log) };
  } finally {
    checkDirectory(sandbox);
    assert.equal(path.dirname(sandbox), artifacts);
    assert.match(path.basename(sandbox), /^qa-[\w-]{6}$/);
    await fs.promises.rm(sandbox, { recursive: true, maxRetries: 18, retryDelay: 150 });
  }
}
for (const name of selected) {
  console.log(new Date().toISOString(), name);
  results.push(await run(name));
  fs.writeFileSync(path.join(logDir, 'report.json'), JSON.stringify({
    version, exeSha256: hashes.get('LumaBrowse.exe'), results,
  }, null, 2) + '\n');
}
console.log('Packaged tests complete:', results.length, '/', selected.length);
