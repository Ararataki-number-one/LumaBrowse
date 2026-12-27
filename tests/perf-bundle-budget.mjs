import fs from 'node:fs';
import assert from 'node:assert/strict';
const out = 'artifacts/w3';
const graph = JSON.parse(fs.readFileSync(out + '/graph.json', 'utf8'));
const sizes = Object.fromEntries(
  fs.readdirSync('dist/assets').map((f) => [f, fs.statSync('dist/assets/' + f).size])
);
const html = fs.readFileSync('dist/index.html', 'utf8');
function dependencies(...extras) {
  const files = new Set();
  function add(file) {
    if (files.has(file)) return;
    const entry = graph.find((c) => c.file === file);
    assert(entry, file);
    files.add(file);
    for (const dep of entry.imports) add(dep);
  }
  for (const [, file] of html.matchAll(/"(?:\/)?(assets\/[^"]+\.js)"/g)) add(file);
  for (const name of extras) add(graph.find((c) => c.file.startsWith('assets/' + name + '-')).file);
  return [...files].reduce((sum, f) => sum + fs.statSync('dist/' + f).size, 0);
}
const js = dependencies(),
  css = [...html.matchAll(/"(?:\/)?(assets\/[^"]+\.css)"/g)].reduce(
    (sum, [, f]) => sum + fs.statSync('dist/' + f).size,
    0
  );
const chunk = (key) =>
  sizes[Object.keys(sizes).find((f) => f.startsWith(key + '-') && f.endsWith('.js'))];
const measured = {
  entry: chunk('index'),
  windows: chunk('page-windows'),
  js,
  css,
  total: js + css,
  editor: chunk('ProfileEditorPage'),
  data: chunk('DataPage'),
  paged: dependencies('PagedWindowsTable'),
  virtual: dependencies('VirtualWindowsTable'),
};
const limits = {
  entry: 40000,
  windows: 110000,
  js: 645920,
  css: 100000,
  total: 745920,
  editor: 38000,
  data: 30000,
  paged: 645920,
  virtual: 645920,
};
console.table(Object.entries(measured).map(([key, bytes]) => ({ key, bytes, limit: limits[key] })));
fs.writeFileSync(out + '/current.json', JSON.stringify({ measured, limits, sizes }, null, 2));
for (const [name, bytes] of Object.entries(measured))
  assert(bytes > 0 && bytes <= limits[name], name + ' outside budget');
assert(!fs.readFileSync('src/theme/global.css', 'utf8').includes('.ant-'));
