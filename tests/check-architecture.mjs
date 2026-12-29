// Run after vite build. Use the TS parser so imports in comments do not create edges.
import ts from 'typescript';
import fs from 'node:fs';
import path from 'node:path';
import assert from 'node:assert/strict';

const config = ts.readConfigFile('tsconfig.json', ts.sys.readFile);
assert.equal(config.error, undefined);
const opts = config.config.compilerOptions;
for (const key of ['strict', 'noUnusedLocals', 'noUnusedParameters', 'noFallthroughCasesInSwitch']) {
  assert.equal(opts[key], true, key);
}
const pkg = JSON.parse(fs.readFileSync('package.json', 'utf8'));
for (const key of Object.keys({ ...pkg.dependencies, ...pkg.devDependencies }))
  assert(!/^(antd|@ant-design\/)/.test(key), key);

const graph = new Map();
const entryLimits = new Map([
  ['api/types.ts', 100], ['store/useAppStore.ts', 400],
  ['components/AppShell.tsx', 350], ['components/CommandPalette.tsx', 350],
  ...['PhoneSync', 'Settings', 'Kernels', 'AiQuota', 'Accounts'].map(page => ['pages/' + page + 'Page.tsx', 350]),
  ['pages/AutomationHubPage.tsx', 300],
]);
let longest = 0;
const norm = (f) => path.resolve(f).replaceAll('\\', '/');
const sourceRoot = norm('src') + '/';
for (const rel of fs.readdirSync('src', { recursive: true })) {
  if (!/\.(?:tsx?|css)$/.test(rel)) continue;
  const f = norm(path.join('src', rel));
  const source = fs.readFileSync(f, 'utf8');
  assert(!/\.ant-|class(?:Name)?=["']ant-/.test(source), f);
  if (f.endsWith('.css')) continue;
  const key = f.slice(sourceRoot.length);
  const rows = source.split('\n').length - Number(source.endsWith('\n'));
  const limit = entryLimits.get(key) ?? 750;
  assert(rows <= limit, key + ': ' + rows + ' lines, maximum ' + limit);
  longest = Math.max(longest, rows);
  const file = ts.createSourceFile(f, source, ts.ScriptTarget.Latest, true);
  const imports = new Set();
  graph.set(f, imports);
  const split = /\/pages\/(windows|profile-editor|data)\//.test(f);
  function inspect(node) {
    if (split) assert(node.kind !== ts.SyntaxKind.AnyKeyword, 'Explicit any in ' + f);
    const dynamic = ts.isCallExpression(node) && node.expression.kind === ts.SyntaxKind.ImportKeyword;
    const typeImport = ts.isImportTypeNode(node);
    if (ts.isImportDeclaration(node) || ts.isExportDeclaration(node) || dynamic || typeImport) {
      const ref = dynamic
        ? node.arguments[0]?.text
        : typeImport ? node.argument.literal?.text : node.moduleSpecifier?.text;
      if (ref?.startsWith('.') || ref?.startsWith('@/')) {
        const dest = ref.startsWith('@/')
          ? norm('src/' + ref.slice(2))
          : norm(path.join(path.dirname(f), ref));
        const full = [dest, dest + '.ts', dest + '.tsx', dest + '/index.ts', dest + '/index.tsx'].find(
          (x) => fs.existsSync(x) && fs.statSync(x).isFile()
        );
        if (full?.startsWith(sourceRoot)) imports.add(full);
      }
    }
    if (
      /\/PagedWindowsTable\.tsx$/.test(f) &&
      ts.isCallExpression(node) &&
      node.expression.getText(file) === 'useAppStore'
    ) {
      assert(!/=>\s*\w+\.bootstrap\s*\)?$/.test(node.getText(file)), 'Whole bootstrap in table row');
    }
    ts.forEachChild(node, inspect);
  }
  inspect(file);
}
const complete = new Set();
function visit(f, stack = []) {
  if (complete.has(f)) return;
  assert(
    !stack.includes(f),
    'Source cycle ' + [...stack, f].map((p) => path.relative(sourceRoot, p)).join(' -> ')
  );
  for (const to of graph.get(f) ?? []) visit(to, [...stack, f]);
  complete.add(f);
}
for (const f of graph.keys()) visit(f);
console.log('Strict TS, no AntD, acyclic source imports:', graph.size, 'largest TS/TSX file:', longest);
