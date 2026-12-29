// Cross-check actual TS call sites and types against the Rust command registry,
// serde fields and public JSON key snapshots. No generated registry required.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import ts from 'typescript';
import { readRustFiles, rustGraph } from './rust/dependencies.mjs';
import { rustContracts } from './rust/contracts.mjs';

const manifest = JSON.parse(fs.readFileSync(new URL('./fixtures/ipc-public-keys.json', import.meta.url)));
const names = new Set(Object.keys(manifest));
assert.equal(names.size, 10);
const { registered, dtos } = rustContracts(rustGraph(readRustFiles()).units, names);
const sources = fs.readdirSync('src/api', { recursive: true })
  .filter(f => /\.tsx?$/.test(f)).map(f => path.join('src/api', f));
const config = ts.readConfigFile('tsconfig.json', ts.sys.readFile);
assert.equal(config.error, undefined);
const { options } = ts.parseJsonConfigFileContent(config.config, ts.sys, process.cwd());
const program = ts.createProgram(sources, options);
const checker = program.getTypeChecker();
const tsDtos = new Map(), invoked = new Set();
let count = 0, totalFields = 0;

function dtoFields(root) {
  const fields = new Map();
  const dto = checker.getTypeAtLocation(root);
  for (const prop of checker.getPropertiesOfType(dto)) {
    const item = checker.getTypeOfSymbolAtLocation(prop, root);
    const kinds = new Set();
    let nullable = false;
    for (const type of item.isUnion() ? item.types : [item]) {
      if (type.flags & ts.TypeFlags.Undefined) continue;
      if (type.flags & ts.TypeFlags.Null) { nullable = true; continue; }
      if (type.flags & ts.TypeFlags.StringLike) kinds.add('string');
      else if (type.flags & ts.TypeFlags.BooleanLike) kinds.add('boolean');
      else if (type.flags & ts.TypeFlags.NumberLike) kinds.add('number');
      else if (checker.isArrayType(type)) kinds.add('array');
      else if (type.flags & ts.TypeFlags.Object) kinds.add('object');
      else assert.fail('Unresolved IPC type: ' + root.name.text + '.' + prop.name);
    }
    assert.equal(kinds.size, 1, 'Mixed or missing value type: ' + root.name.text + '.' + prop.name);
    fields.set(prop.name, { key: prop.name, kind: [...kinds][0], nullable });
  }
  return fields;
}

function inspect(source) {
  const direct = new Set();
  const wrappers = new Set(['tauriInvoke']);
  if (path.basename(source.fileName) === 'flagshipClient.ts') wrappers.add('call');
  for (const stmt of source.statements) {
    if (!ts.isImportDeclaration(stmt) || stmt.moduleSpecifier.text !== '@tauri-apps/api/core') continue;
    const bindings = stmt.importClause?.namedBindings;
    if (bindings && ts.isNamedImports(bindings)) {
      for (const arg of bindings.elements)
        if ((arg.propertyName ?? arg.name).text === 'invoke') direct.add(arg.name.text);
    }
  }
  function visit(node) {
    if ((ts.isTypeAliasDeclaration(node) || ts.isInterfaceDeclaration(node)) && names.has(node.name.text)) {
      const name = node.name.text;
      assert(!tsDtos.has(name), 'Duplicate shared TS type: ' + name);
      tsDtos.set(name, dtoFields(node));
    }
    if (ts.isCallExpression(node) && ts.isIdentifier(node.expression)) {
      const name = node.expression.text;
      if (wrappers.has(name) || direct.has(name)) {
        const key = node.arguments[0];
        const fn = ts.findAncestor(node, ts.isFunctionDeclaration);
        const forward = direct.has(name) && wrappers.has(fn?.name?.text) &&
          key && ts.isIdentifier(key) && fn.parameters[0]?.name.getText(source) === key.text;
        if (!forward) {
          const location = source.fileName + ':' + (source.getLineAndCharacterOfPosition(node.getStart(source)).line + 1);
          assert(key && ts.isStringLiteralLike(key), location + ' requires a literal command');
          assert(registered.has(key.text), location + ' command not registered: ' + key.text);
          invoked.add(key.text);
          count++;
        }
      }
    }
    ts.forEachChild(node, visit);
  }
  visit(source);
}

for (const file of sources) inspect(program.getSourceFile(file));
assert(invoked.size > 0, 'No IPC call sites found');
for (const name of names) {
  const back = dtos.get(name), front = tsDtos.get(name);
  assert(back && front, 'Missing DTO on one side: ' + name);
  assert.deepEqual([...back.keys()].sort(), manifest[name], name + ': Rust/JSON drift');
  assert.deepEqual([...front.keys()].sort(), manifest[name], name + ': TypeScript/JSON drift');
  for (const [key, type] of back)
    assert.deepEqual(front.get(key), type, name + '.' + key + ': type or nullability mismatch');
  totalFields += back.size;
}
console.log('PASS IPC commands and public DTOs', { registered: registered.size, calls: count,
  invoked: invoked.size, dtos: tsDtos.size, fields: totalFields });
