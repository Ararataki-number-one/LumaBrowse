// Resolve source modules, grouped use trees, re-exports, aliases and local paths.
// A declaration owns its child's namespace. It need not call the child: check
// ownership separately so a child can import a type declared in its parent.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { rustSource } from './source.mjs';

function identity(file) {
  if (file === 'src/lib.rs') return { id: 'crate', root: 'crate' };
  if (file === 'src/main.rs') return { id: 'main', root: 'main' };
  const parts = file.slice(4, -3).split('/');
  if (parts.at(-1) === 'mod') parts.pop();
  if (parts[0] === 'bin') {
    if (parts.at(-1) === 'main') parts.pop();
    return { id: parts.join('::'), root: parts.slice(0, 2).join('::') };
  }
  return { id: ['crate', ...parts].join('::'), root: 'crate' };
}

export function readRustFiles(base = 'src-tauri') {
  const dir = path.join(base, 'src');
  const files = new Map();
  for (const rel of fs.readdirSync(dir, { recursive: true }).sort()) {
    if (rel.endsWith('.rs')) files.set('src/' + rel.replaceAll('\\', '/'), fs.readFileSync(path.join(dir, rel), 'utf8'));
  }
  return files;
}

function imports(tokens, offset, emit, file) {
  let at = offset;
  const peek = () => tokens[at]?.text;
  function branch(prefix) {
    const parts = [...prefix];
    while (peek() !== '{') {
      assert(tokens[at]?.kind === 'id' || peek() === '*', file + ' unexpected use segment ' + peek());
      parts.push(peek());
      at++;
      if (peek() === '::') { at++; continue; }
      if (parts.at(-1) === 'self' && parts.length > 1) parts.pop();
      let alias = parts.at(-1);
      if (peek() === 'as') { at++; alias = peek(); at++; }
      emit(parts, alias);
      return;
    }
    at++;
    while (peek() !== '}') {
      branch(parts);
      if (peek() === ',') at++;
      else assert.equal(peek(), '}', file + ' unexpected use delimiter');
    }
    at++;
  }
  if (peek() === '::') at++;
  branch([]);
  assert.equal(peek(), ';', file + ' expected end of use declaration');
  return at;
}

function resolve(unit, parts, all) {
  let id = unit.id;
  for (const part of parts) {
    if (part === 'self') continue;
    if (part === 'crate') id = unit.root;
    else if (part === 'lumabrowse_lib' && unit.root !== 'crate') id = 'crate';
    else if (part === 'super') {
      if (id === unit.root) return null;
      id = id.slice(0, id.lastIndexOf('::'));
    } else if (all.has(id + '::' + part)) {
      id += '::' + part;
    } else break;
  }
  return id !== unit.id && all.has(id) ? id : null;
}

function collect(unit, all) {
  const { tokens, file } = unit;
  const uses = [], aliases = new Map(), refs = [];
  for (let i = 0; i < tokens.length; i++) {
    const t = tokens[i];
    // A visibility boundary such as pub(in crate::sync) does not import sync.
    if (t.text === 'pub' && tokens[i + 1]?.text === '(') {
      i = tokens[i + 1].mate;
      continue;
    }
    if (t.text === 'mod' && tokens[i + 1]?.kind === 'id' && tokens[i + 2]?.text === ';') {
      const child = unit.id + '::' + tokens[i + 1].text;
      unit.children.add(child);
      assert(all.has(child), file + ':' + t.line + ' missing ' + child);
    }
    if (t.text === 'use' && tokens[i + 1]?.text !== '<') {
      i = imports(tokens, i + 1, (parts, alias) => {
        uses.push(parts);
        if (alias && !['_', '*'].includes(alias)) aliases.set(alias, parts);
      }, file + ':' + t.line);
    } else if (t.kind === 'id' && tokens[i + 1]?.text === '::' && tokens[i - 1]?.text !== '::') {
      const parts = [t.text];
      let j = i;
      while (tokens[j + 1]?.text === '::' && tokens[j + 2]?.kind === 'id') {
        parts.push(tokens[j + 2].text);
        j += 2;
      }
      refs.push(parts);
    }
  }
  for (const parts of refs) {
    const prefix = aliases.get(parts[0]);
    uses.push(prefix ? [...prefix, ...parts.slice(1)] : parts);
  }
  for (const ref of uses) {
    const target = resolve(unit, ref, all);
    if (target) unit.dependencies.add(target);
  }
}

function checkCycles(units, property) {
  const path = [], visited = new Set();
  let count = 0;
  function visit(id) {
    if (visited.has(id)) return;
    const first = path.indexOf(id);
    if (first !== -1) throw Error(property + ' cycle: ' + [...path.slice(first), id].join(' -> '));
    path.push(id);
    for (const to of units.get(id)[property]) {
      assert(units.has(to), id + ' references test-only ' + to);
      count++;
      visit(to);
    }
    path.pop();
    visited.add(id);
  }
  for (const id of units.keys()) visit(id);
  return count;
}

export function rustGraph(files) {
  const all = new Map();
  for (const [file, text] of files) {
    const address = identity(file);
    assert(!all.has(address.id), 'Duplicate Rust module ' + address.id);
    all.set(address.id, { ...rustSource(text, file), ...address, children: new Set(), dependencies: new Set() });
  }
  const testRoots = new Set();
  for (const unit of all.values()) {
    if (unit.testFile) testRoots.add(unit.id);
    for (const name of unit.tests) testRoots.add(unit.id + '::' + name);
  }
  const units = new Map();
  for (const [id, unit] of all) {
    if ([...testRoots].some(test => id === test || id.startsWith(test + '::'))) continue;
    collect(unit, all);
    units.set(id, unit);
  }
  for (const unit of units.values()) {
    if (unit.id === unit.root) continue;
    const parent = unit.id.slice(0, unit.id.lastIndexOf('::'));
    assert(units.get(parent)?.children.has(unit.id), 'Unregistered Rust module ' + unit.file);
  }
  const declarations = checkCycles(units, 'children');
  const edges = checkCycles(units, 'dependencies');
  return { units, declarations, edges };
}
