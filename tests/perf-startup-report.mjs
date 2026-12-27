// Compare complete alternating runs. Stage medians overlap and must not be summed.
import fs from 'node:fs';
import assert from 'node:assert/strict';
const [traces, final, idle, ...extra] = process.argv.slice(2);
if (!traces || !final || !idle) throw Error('Expected trace, candidate and idle JSON file names');
function load(path) {
  const data = JSON.parse(fs.readFileSync(path, 'utf8'));
  assert.equal(data.foregroundActivations, 0);
  return data;
}
const percentile = (values, p = 0.5) => {
  assert(values.length && values.every(Number.isFinite));
  return [...values].sort((a, b) => a - b)[Math.ceil(p * values.length) - 1];
};
// Include every sample from all supplied runs, including outliers.
function combine(suffix) {
  const runs = [final, ...extra].map((file) => load(file + suffix));
  for (const run of runs) {
    assert(run.empty.length >= 20 && run.scale.length === run.empty.length);
    assert.equal(run.bootstrap.length, 30);
    assert.equal(run.compact.length, 30);
    assert.equal(run.marks.length, run.empty.length * 2);
  }
  const merged = { bytes: runs[0].bytes };
  for (const key of ['empty', 'scale', 'bootstrap', 'compact', 'marks'])
    merged[key] = runs.flatMap((r) => r[key]);
  return merged;
}
const candidate = combine(''),
  baseline = combine('.baseline.json');
const staged = {};
for (const [version, file] of [
  ['v3.6.2', traces + '.baseline.json'],
  ['6bde6d2', traces],
  ['candidate', final],
]) {
  const d = version === 'candidate' ? candidate : load(file);
  for (const kind of ['empty', 'scale']) {
    const rows = d.marks
      .filter((r) => r.kind === kind)
      .map(({ native: n, origin: o, spawn: s, navigation: v, timings: t, table: a }) => {
        const send = t['boot-send'],
          reply = t['boot-reply'],
          set = t['boot-set'],
          dom = t['table-dom'],
          frame = t['table-frame'];
        return {
          process: n.entry / 1000 - s,
          init: n.init / 1000,
          builderStart: n.before / 1000,
          webview: (n.built - n.before) / 1000,
          html: o + v.response - (n.entry + n.built) / 1000,
          parse: v.parsed - v.response,
          main: t.main - v.parsed,
          send: send - v.response,
          reply: reply - v.response,
          ipc: reply - send,
          ...(a ? { requestAfterSend: a[0] - send, download: a[1] - a[0] } : {}),
          readyAfterReply: set - reply,
          rows: dom - set,
          raf: frame - dom,
          firstFrame: o + frame - s,
        };
      });
    assert.equal(rows.length, d[kind].length);
    staged[version + ' ' + kind] = Object.fromEntries(
      Object.keys(rows[0]).map((k) => [k, +percentile(rows.map((row) => row[k])).toFixed(1)])
    );
  }
}
console.table(staged);
const background = idle.split(',').map(load);
if (background.length === 2) assert.notEqual(background[0].reverse, background[1].reverse);
const comparison = {};
for (const key of ['empty', 'scale']) {
  assert.equal(baseline[key].length, candidate[key].length);
  assert(candidate[key].length >= 20);
  for (const p of [0.5, 0.95]) {
    comparison[key + ' p' + Math.round(p * 100)] = {
      baseline: percentile(baseline[key], p),
      candidate: percentile(candidate[key], p),
    };
  }
}
comparison.ipc = { baseline: percentile(baseline.bootstrap), candidate: percentile(candidate.compact) };
comparison.payload = { baseline: baseline.bytes.full, candidate: candidate.bytes.compact };
for (const run of background) {
  assert.equal(run.schema, 3);
  assert.equal(run.results.length, 2);
  for (const result of run.results) {
    assert(result.actualDurationMs >= 600000);
    assert.equal(result.restored, true);
  }
  console.table(run.results);
}
// Balance run order by weighting each complete 10-minute interval equally.
for (const k of ['cpuSeconds', 'sampledPeakBytes', 'lastBytes']) {
  const mean = (i) => background.reduce((s, run) => s + run.results[i][k], 0) / background.length;
  comparison[k] = { baseline: mean(0), candidate: mean(1) };
}
console.table(comparison);
for (const [key, { baseline, candidate }] of Object.entries(comparison))
  assert(candidate < baseline, key + ' regressed');
