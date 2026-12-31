// node scripts/compare-windows.mjs 5.6.1
// Run sequentially on one machine. Don't overlap with builds or E2E tests.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';

const root = fs.realpathSync(path.resolve(import.meta.dirname, '..'));
const read = name => fs.readFileSync(path.join(root, name));
const json = name => JSON.parse(read(name));
const sha = bytes => createHash('sha256').update(bytes).digest('hex');
const versions = [process.argv[2], json('package.json').version];
assert.notEqual(...versions);
const binaries = {};
for (const v of versions) {
  assert.match(v, /^\d+\.\d+\.\d+$/);
  const dir = 'artifacts/release-v' + v + '/LumaBrowse-v' + v + '-Windows-x64';
  assert.equal(fs.realpathSync(path.join(root, dir)), path.join(root, dir));
  binaries[v] = sha(read(dir + '/LumaBrowse.exe'));
  assert(read(dir + '/SHA256SUMS.txt').toString().split(/\r?\n/)
    .includes(binaries[v] + '  LumaBrowse.exe'));
}
function run(cmd, args) {
  const env = { ...process.env, LUMA_STAGE_TRACE: '1', LUMA_TEST_BACKGROUND: '1', LUMA_BACKGROUND_TEST: '1' };
  for (const k of ['WEBVIEW2_USER_DATA_FOLDER', 'WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS', 'LUMA_TEST_CDP_PORT'])
    delete env[k];
  const result = spawnSync(cmd, args, { cwd: root, stdio: 'inherit', windowsHide: true, env });
  if (result.error) throw result.error;
  assert.equal(result.status, 0, args[0] + ' failed');
}

function summarize(raw, five) {
  for (const sample of [raw, five]) {
    assert.equal(sample.version, raw.version);
    assert.equal(sample.exeSha256, binaries[raw.version]);
    assert.equal(sample.foregroundActivations, 0);
  }
  assert.equal(five.memoryIpc.count, 21);
  assert.equal(five.detailApi.count, 120);
  const idle = raw.idleManager;
  const cpuMsByRole = {};
  for (const {role, cpuMs} of idle.processes)
    cpuMsByRole[role] = (cpuMsByRole[role] ?? 0) + cpuMs;
  const s = raw.stagesUs;
  return {
    version: raw.version, measuredAt: raw.measuredAt, coldStartMs: raw.coldStartMs,
    stagesUs: s,
    durationsUs: {
      spawnToEntry: s.entry, entryToInit: s.init - s.entry, entryToBefore: s.before - s.entry,
      webviewBuild: s.built - s.before, bootstrapIpc: s.bootReply - s.bootSend,
      builtToFirstPaint: s.firstPaint - s.built, firstPaintToReady: s.ready - s.firstPaint,
    },
    idleManagerWithRunningBrowserCpuPct: raw.idleManagerWithRunningBrowserCpuPct,
    elapsedMs: idle.elapsedMs, cpuMsByRole, idleAnimations: idle.animations,
    idleDomMutations: raw.idleDomMutations,
    gpu3D: idle.gpu.filter(g => g.engine === '3D').map(({percent, counters, spanMs}) => ({percent, counters, spanMs})),
    managerPrivateWorkingSetMiB: raw.managerPrivateWorkingSetMB,
    managerPrivateCommitMiB: raw.managerPrivateMB,
    headlessLaunchMs: raw.headless.launchMs, headlessPrivateWorkingSetMiB: raw.headless.privateWorkingSetMB,
    visibleLaunchMs: raw.visible.launchMs, visiblePrivateWorkingSetMiB: raw.visible.privateWorkingSetMB,
    parallelHeadlessPrivateWorkingSetMiB: raw.concurrentHeadless.totalPrivateWorkingSetMB,
    parallelHeadlessAllReadyMs: raw.concurrentHeadless.allReadyMs,
    fiveWindows: { allReadyMs: five.allReadyMs, totalPrivateWSMiB: five.totalPrivateWSMiB },
    memoryIpc: five.memoryIpc, detailApi: five.detailApi, handles: five.handles,
    forcedRefreshVerified: five.forcedRefreshVerified,
    foregroundActivations: raw.foregroundActivations + five.foregroundActivations,
  };
}

const runs = [];
for (let round = 1; round <= 3; round++) {
  for (const version of versions) {
    const bench = 'artifacts/bench-v' + version + '-pair-' + round + '.json';
    const stress = 'artifacts/stress-v' + version + '-' + round + '.json';
    if (process.argv[3] !== '--summarize') {
      console.log(new Date().toISOString(), { round, version });
      run('pwsh.exe', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', 'scripts/Bench-Windows.ps1',
        '-ExpectedVersion', version, '-OutJson', bench]);
      run(process.execPath, ['tests/e2e-v52-memory-stress.mjs', '--single', version, String(round)]);
    }
    const raw = json(bench);
    assert.equal(raw.version, version);
    assert(raw.stagesUs && raw.concurrentHeadless.allReadyMs > 0);
    assert(!runs.length || raw.measuredAt > runs.at(-1).measuredAt);
    runs.push({ round, ...summarize(raw, json(stress)) });
  }
}
function medians(rows) {
  const out = {};
  for (const k of Object.keys(rows[0])) {
    const values = rows.map(r => r[k]);
    if (k === 'round') continue;
    if (values.every(Number.isFinite)) out[k] = values.sort((a, b) => a - b)[1];
    else if (values.every(v => v?.constructor === Object)) out[k] = medians(values);
  }
  return out;
}
async function tables() {
  const samples = [];
  for (let round = 1; round <= 3; round++) {
    const file = 'artifacts/table-v' + versions[1] + '-' + round + '.json';
    if (process.argv[3] !== '--summarize') {
      run(process.execPath, ['tests/perf-v57-table.mjs']);
      fs.copyFileSync(path.join(root, 'artifacts/table-v' + versions[1] + '.json'), path.join(root, file));
    }
    const report = json(file);
    assert.equal(report.foregroundActivations, 0);
    assert.equal(report.profiles, 1000);
    assert.deepEqual(report.runs.map(r => r.version), versions);
    for (const r of report.runs) {
      assert.equal(r.exeSha256, binaries[r.version]);
      const { frameIntervals, maxMountedRows, avgFps, framesOver50Ms, renders } = r.scroll;
      const tasks = [r.scroll, r.filter, r.selectOne, r.selectAll].flatMap(p => p.longTasksMs);
      samples.push({
        round, version: r.version, foregroundActivations: report.foregroundActivations,
        scroll: { frameIntervals, avgFps, maxMountedRows, framesOver50Ms, renders },
        filter: r.filter.domCommit, selectOne: r.selectOne.domCommit, selectAll: r.selectAll.domCommit,
        longTaskCount: tasks.length, cdpMs: r.cdpMs,
      });
    }
  }
  return {
    method: '1000 profiles, 1440x900 CSS px at 2x in an isolated WebView. 240 rAF intervals scrolling one row per frame, then 24 filter, single and all selection changes each. DOM commit timings include observation. rAF does not measure physical display presentation.',
    medians: Object.fromEntries(versions.map(v => [v, medians(samples.filter(r => r.version === v))])),
    runs: samples,
  };
}
const scripts = ['scripts/Bench-Windows.ps1', 'scripts/bench-windows.mjs', 'scripts/Measure-IdleManager.ps1',
  'tests/e2e-v52-memory-stress.mjs', 'tests/v50-fixture.mjs', 'tests/perf-v57-table.mjs'];
const result = {
  method: [
    'Windows x64, eco mode, isolated release copies, new data directories, no OS cache flush. Three consecutive A/B pairs.',
    'Stage offsets in microseconds from spawn. Native init runs in parallel with WebView2 build. Renderer uses Performance.timeOrigin + mark. Clock precision varies.',
    'FirstPaint uses PerformancePaintTiming.paintTime where available. Presentation uses startTime. Ready is the first authenticated health reply after table visibility and API opt-in. Presentation can trail ready.',
    'DOM mutations count body subtree records over the whole external meter invocation, including process-tree discovery.',
    'Idle CPU is percent of one logical core over at least 4 seconds after 5 seconds settling with one headed browser. 15.625 ms CPU ticks. Absent GPU counters are unknown.',
    'Private WS and commit in MiB. Three-window canvas and five-window dashboard are separate workloads. Median of three WS readings spaced 500 ms apart.',
    'Five-window latency uses nearest rank within each run. 21 sequential IPC calls and 30 batches of 4 authenticated detail requests. Handles count the isolated manager before and after these 120 requests.',
    'Medians are computed independently per metric across three runs. Per-role medians need not sum to median CPU. All runs require zero foreground activations.',
  ],
  reproduce: 'node scripts/compare-windows.mjs ' + versions[0],
  scriptSha256LF: Object.fromEntries(scripts.map(f => [f, sha(read(f).toString().replaceAll('\r\n', '\n'))])),
  binaries,
  medians: Object.fromEntries(versions.map(v => [v, medians(runs.filter(r => r.version === v))])),
  runs,
  table: await tables(),
};
const output = path.join(root, 'artifacts', 'compare-v' + versions[1] + '.json');
fs.writeFileSync(output, JSON.stringify(result, null, 2) + '\n');
console.log(JSON.stringify(result.medians, null, 2));
