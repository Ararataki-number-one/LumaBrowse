// node tests/perf-v57-table.mjs
// Packaged WebView2, fresh libraries, identical viewport. No native focus or external URLs.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { hash, isolated, root } from './v50-fixture.mjs';

const artifacts = path.join(root, 'artifacts');
const versions = ['5.6.1', '5.7.0'];
const output = path.join(artifacts, 'table-v5.7.0.json');
for (const key of ['WEBVIEW2_USER_DATA_FOLDER', 'WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS',
  'LUMA_TEST_CDP_PORT']) delete process.env[key];

function copyRelease(cwd, version) {
  const source = path.join(artifacts, 'release-v' + version, 'LumaBrowse-v' + version + '-Windows-x64');
  for (const dir of [artifacts, path.dirname(source), source]) {
    assert(fs.lstatSync(dir).isDirectory() && fs.realpathSync(dir) === dir);
  }
  const manifest = path.join(source, 'SHA256SUMS.txt');
  assert(fs.lstatSync(manifest).isFile());
  const sums = new Map();
  for (const line of fs.readFileSync(manifest, 'utf8').trimEnd().split(/\r?\n/)) {
    const item = /^([a-f0-9]{64})  (.+)$/.exec(line);
    assert(item && !sums.has(item[2]), 'Invalid or duplicate checksum');
    sums.set(item[2], item[1]);
  }
  const dir = path.join(cwd, 'app-' + version);
  fs.mkdirSync(dir);
  for (const file of ['LumaBrowse.exe', 'lumactl.exe', 'WebView2Loader.dll']) {
    const from = path.join(source, file), to = path.join(dir, file);
    assert(fs.lstatSync(from).isFile() && fs.realpathSync(from) === from);
    fs.copyFileSync(from, to, fs.constants.COPYFILE_EXCL);
    assert.equal(hash(to), sums.get(file), 'Release copy mismatch: ' + file);
  }
  return { exe: path.join(dir, 'LumaBrowse.exe'), exeSha256: sums.get('LumaBrowse.exe') };
}

// Executed in the actual manager. Read the app's counters without modifying them.
async function exercise() {
  const body = document.querySelector('[data-testid=virtual-table-body]');
  const input = document.querySelector('[data-testid=windows-search-input]');
  const setQuery = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
  const rows = () => body.querySelectorAll('[data-row-profile-id]');
  const frame = () => new Promise(requestAnimationFrame);
  const pause = ms => new Promise(resolve => setTimeout(resolve, ms));
  const round = n => Math.round(n * 100) / 100;
  const distribution = values => {
    const sorted = values.toSorted((a, b) => a - b);
    const percentile = p => round(sorted[Math.ceil(sorted.length * p) - 1]);
    return { count: sorted.length, p50Ms: percentile(.5), p95Ms: percentile(.95), maxMs: percentile(1) };
  };
  const counts = () => {
    const p = window.__LUMA_PERF__;
    const sum = cells => Object.values(cells).reduce((a, b) => a + b, 0);
    return { tableRenders: p.tableRenders, actionCellRenders: sum(p.rowCellRenders),
      trafficCellRenders: sum(p.trafficCellRenders), sorts: p.sortRuns ?? 0,
      bootstrapRequests: p.bootstrapFetchCalls };
  };
  const delta = start => Object.fromEntries(Object.entries(counts()).map(([k, n]) => [k, n - start[k]]));
  async function until(check) {
    const started = performance.now();
    while (!check()) {
      if (performance.now() - started > 3000) throw Error('Table did not commit the expected change');
      await pause(0);
    }
  }
  const tasks = [];
  const record = entries => tasks.push(...entries.map(e => e.duration));
  const observer = new PerformanceObserver(list => record(list.getEntries()));
  observer.observe({ type: 'longtask' });
  const takeTasks = () => {
    record(observer.takeRecords());
    return tasks.splice(0).map(round);
  };
  const start = counts();
  const intervals = [];
  let maxMountedRows = 0;
  let previous = await frame();
  for (let i = 1; i <= 240; i++) {
    body.scrollTop = i * 54;
    const now = await frame();
    intervals.push(now - previous);
    previous = now;
    maxMountedRows = Math.max(maxMountedRows, rows().length);
  }
  const scroll = { frameIntervals: distribution(intervals), frameIntervalsMs: intervals.map(round),
    avgFps: round(1000 * intervals.length / intervals.reduce((a, b) => a + b)),
    framesOver50Ms: intervals.filter(t => t > 50).length,
    maxMountedRows, renders: delta(start), longTasksMs: takeTasks() };
  if (body.scrollTop < 12000 || !body.querySelector('[data-virtual-row-index="240"]'))
    throw Error('Scroll position not rendered');
  body.scrollTop = body.scrollHeight;
  await until(() => body.querySelector('[data-virtual-row-index="999"]'));
  body.scrollTop = 0;
  await until(() => body.querySelector('[data-virtual-row-index="0"]'));
  await pause(300);
  takeTasks();

  async function measure(run) {
    const before = counts(), commit = [], nextFrame = [];
    for (let i = 0; i < 24; i++) {
      const t = performance.now();
      await run(i);
      commit.push(performance.now() - t);
      await frame();
      nextFrame.push(performance.now() - t);
      await pause(35);
    }
    return { domCommit: distribution(commit), nextFrame: distribution(nextFrame),
      renders: delta(before), longTasksMs: takeTasks() };
  }
  const filter = await measure(async i => {
    const [query, expected] = [['table-alpha', '500'], ['table-zulu', '499'], ['', '1000']][i % 3];
    setQuery.call(input, query);
    input.dispatchEvent(new Event('input', { bubbles: true }));
    await until(() => body.dataset.virtualTotal === expected && rows().length > 0 &&
      (!query || rows()[0].textContent.includes(query)));
  });
  async function select(all, i) {
    const expected = i % 2 === 0;
    const checkbox = all ? body.querySelector('[data-testid=virtual-select-all]')
      : rows()[0].querySelector('input[type=checkbox]');
    checkbox.click();
    await until(() => {
      const bar = document.querySelector('[data-testid=bulk-action-bar]');
      return checkbox.checked === expected &&
        (expected ? bar?.textContent.includes(all ? '已选 1000 项' : '已选 1 项') : !bar);
    });
  }
  const selectOne = await measure(i => select(false, i));
  const selectAll = await measure(i => select(true, i));
  observer.disconnect();
  return { scroll, filter, selectOne, selectAll };
}

async function run({ boot, cmd, page, cdp }) {
  assert.equal(boot.profiles.length, 1);
  assert.equal(boot.running.length, 0);
  for (const [name, count] of [['table-alpha', 500], ['table-zulu', 499]]) {
    const ids = await cmd('save_profile', { id: 0, count, config: { ...boot.prefs.quick, name, proxy: '' } });
    assert.equal(ids.length, count);
  }
  await page.waitForFunction(() => document.querySelector('[data-testid=tab-all]').textContent.includes('1000'));
  await page.getByTestId('virtual-scroll-toggle').click();
  await page.waitForSelector('[data-virtual-total="1000"] [data-row-profile-id]');
  await page.getByTestId('sort-col-name').click();
  await page.waitForSelector('[data-testid=sort-col-name][data-sort-dir=asc]');
  await page.waitForTimeout(750);
  await cdp.send('Performance.enable');
  const metrics = async () => Object.fromEntries((await cdp.send('Performance.getMetrics')).metrics
    .map(({ name, value }) => [name, value]));
  const initial = await metrics();
  const results = await Promise.race([page.evaluate(exercise), delay(90000, null, { ref: false })]);
  assert(results, 'Timed out waiting for background WebView2 animation frames');
  const final = await metrics();
  const cdpMs = {};
  for (const name of ['ScriptDuration', 'LayoutDuration', 'RecalcStyleDuration', 'TaskDuration']) {
    assert(Number.isFinite(final[name] - initial[name]));
    cdpMs[name] = Math.round((final[name] - initial[name]) * 1000);
  }
  assert(results.scroll.maxMountedRows > 0 && results.scroll.maxMountedRows < 40);
  for (const phase of Object.values(results)) {
    assert.equal(phase.renders.sorts, 0, 'Unexpected re-sort');
    assert.equal(phase.renders.bootstrapRequests, 0, 'Unexpected bootstrap request');
  }
  return { ...results, cdpMs };
}

const report = await isolated('table-v57', async ({ cwd, launch }) => {
  const runs = [];
  for (const version of versions) {
    const { exe, exeSha256 } = copyRelease(cwd, version);
    const measured = await launch(exe, version, run, path.join(cwd, 'data-' + version));
    runs.push({ version, exeSha256, ...measured });
    console.log('PASS', version, measured.scroll.avgFps, 'fps', measured.filter.domCommit);
  }
  return { profiles: 1000, viewport: [1440, 900], deviceScaleFactor: 2, runs };
});
assert.equal(report.foregroundActivations, 0);
const prior = fs.lstatSync(output, { throwIfNoEntry: false });
assert(!prior || (prior.isFile() && prior.nlink === 1 && fs.realpathSync(output) === output));
fs.writeFileSync(output, JSON.stringify(report, null, 2) + '\n');
console.log('ALL PASS: packaged 1000-profile table, filtering and selection');
