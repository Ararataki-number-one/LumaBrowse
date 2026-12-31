import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import ts from 'typescript';
import { twMerge } from 'tailwind-merge';
const src = readFileSync(new URL('../src/lib/cn.ts', import.meta.url), 'utf8');
const js = ts.transpile(src, { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext });
const { cn } = await import('data:text/javascript;base64,' + Buffer.from(js).toString('base64'));
const cases = [
  'h-8 px-3 bg-canvas border border-strong h-7 px-2 bg-accent',
  'text-[12.5px] text-ink text-[11px] text-danger rounded-[8px] rounded-full',
  'text-center text-sm text-ink text-base/6 text-white',
  'p-1 px-2 py-3 pt-4 pr-5 pb-6 pl-7 p-0',
  'p-1 pl-2 px-4 pt-3 py-5',
  'm-1 mx-2 my-3 -mx-4',
  'min-w-0 w-full max-w-sm w-8 min-w-4 max-w-lg',
  'min-h-0 h-full max-h-8 h-9 min-h-4 max-h-10',
  'hover:bg-hover bg-white hover:bg-red-500 disabled:bg-subtle',
  'data-[checked]:bg-accent data-[checked]:bg-danger',
  'border-b border-hairline border-strong border-b-2',
  'border border-[var(--luma-checkbox-border)] border-2 border-accent',
  'gap-x-1 gap-y-3 gap-2 gap-x-4',
  'inline-flex flex-1 flex-col flex-none flex-row flex-wrap flex-nowrap',
  'grid grid-cols-2 grid-rows-1 grid-cols-3 z-0 z-[1350]',
  'h-8! h-4 h-5! [&_svg]:w-5 [&_svg]:w-4',
  'w-[var(--active-tab-width)] left-[var(--active-tab-left)] w-7',
];
for (const s of cases) assert.equal(cn(s), twMerge(s), s);
assert.equal(cn(false, null, ['p-2', { 'p-3': true, hidden: false }], 'text-ink'), 'p-3 text-ink');
console.log(cases.length + 1, 'passed');

if (process.argv.includes('--dist')) {
  const read = path => readFileSync(new URL('../' + path, import.meta.url));
  const graph = JSON.parse(read('artifacts/w3/graph.json').toString());
  const files = new Set();
  function visit(file) {
    if (files.has(file)) return;
    files.add(file);
    if (file.endsWith('.css')) return;
    const chunk = graph.find(c => c.file === file);
    assert.ok(chunk, file);
    for (const m of chunk.modules) assert.doesNotMatch(m.id, /(^|\/)@base-ui\//);
    chunk.imports.forEach(visit);
  }
  for (const c of graph) if (c.entry) visit(c.file);
  for (const [, file] of read('dist/index.html').toString().matchAll(/(?:src|href)=["'](?:\.\/|\/)?(assets\/[^"']+\.(?:css|js))["']/g)) visit(file);
  const bytes = [...files].reduce((n, file) => n + read('dist/' + file).length, 0);
  console.log([...files], bytes, 'bytes');
  assert.ok(bytes > 0 && bytes < 535000, 'Initial asset budget exceeded or empty');
}
