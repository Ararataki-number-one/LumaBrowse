// Lexical checks need source positions, including the original comment lines.
// The independent syn AST tests and compiler lints run on every release too.
import assert from 'node:assert/strict';

const ident = /(?:r#)?[\p{ID_Start}_][\p{ID_Continue}_]*/uy;
const char = /b?'(?:\\(?:u\{[\da-fA-F_]+\}|x[\da-fA-F]{2}|.)|[^\\'\r\n])'/uy;
const rawStart = /(?:br|cr|r)(#*)"/y;
const whitespace = /\s+/y;
const open = new Map([['(', ')'], ['[', ']'], ['{', '}']]);
const close = new Set(open.values());

function expectPairs(tokens, file) {
  const stack = [];
  for (let i = 0; i < tokens.length; i++) {
    const here = tokens[i];
    if (open.has(here.text)) stack.push(i);
    if (!close.has(here.text)) continue;
    const left = stack.pop();
    assert.equal(open.get(tokens[left]?.text), here.text, file + ':' + here.line + ' unmatched ' + here.text);
    tokens[left].mate = i;
    here.mate = left;
  }
  assert.equal(stack.length, 0, file + ': unmatched opening delimiter');
}

function scan(source, file) {
  let cursor = 0, line = 1, lastBreak = -1;
  const tokens = [], safety = new Set();
  function advance(end, kind) {
    if (kind) {
      const raw = source.slice(cursor, end);
      tokens.push({ text: kind === 'id' ? raw.replace(/^r#/, '') : raw, kind, line, start: cursor, end });
    }
    for (; cursor < end; ++cursor) {
      if (source[cursor] === '\n') {
        line++;
        lastBreak = cursor;
      }
    }
  }
  function match(re) {
    re.lastIndex = cursor;
    return re.exec(source);
  }
  while (cursor < source.length) {
    const space = match(whitespace);
    if (space) {
      advance(cursor + space[0].length);
      continue;
    }
    if (source.startsWith('//', cursor)) {
      const br = source.indexOf('\n', cursor);
      const end = br < 0 ? source.length : br;
      if (/^\/\/ SAFETY:\s*\S/.test(source.slice(cursor, end))
          && !source.slice(lastBreak + 1, cursor).trim()) safety.add(line);
      advance(end);
      continue;
    }
    if (source.startsWith('/*', cursor)) {
      let depth = 1, end = cursor + 2;
      while (end < source.length && depth) {
        if (source.startsWith('/*', end)) { depth++; end += 2; }
        else if (source.startsWith('*/', end)) { depth--; end += 2; }
        else end++;
      }
      assert.equal(depth, 0, file + ':' + line + ' unterminated block comment');
      advance(end);
      continue;
    }
    const raw = match(rawStart);
    if (raw) {
      const suffix = '"' + raw[1];
      const index = source.indexOf(suffix, cursor + raw[0].length);
      assert(index >= 0, file + ':' + line + ' unterminated raw literal');
      advance(index + suffix.length, 'literal');
      continue;
    }
    const ch = match(char);
    if (ch) {
      advance(cursor + ch[0].length, 'literal');
      continue;
    }
    if (source[cursor] === '"' || source.startsWith('b"', cursor) || source.startsWith('c"', cursor)) {
      let end = cursor + (source[cursor] === '"' ? 1 : 2);
      while (end < source.length && source[end] !== '"') end += source[end] === '\\' ? 2 : 1;
      assert(end < source.length, file + ':' + line + ' unterminated string');
      advance(end + 1, 'literal');
      continue;
    }
    const word = match(ident);
    if (word) {
      advance(cursor + word[0].length, 'id');
      continue;
    }
    advance(cursor + (source.startsWith('::', cursor) ? 2 : 1), 'punct');
  }
  expectPairs(tokens, file);
  return { tokens, safety };
}

// An item is test-only if disabling cfg(test) makes its entire predicate false.
// Unknown platform/feature selectors are deliberately treated as indeterminate.
function predicate(tokens, start, end) {
  const head = tokens[start]?.text;
  if (start + 1 === end && head === 'test') return false;
  if (tokens[start + 1]?.text !== '(' || tokens[start + 1].mate !== end - 1) return null;
  const nested = [];
  let first = start + 2;
  for (let i = first; i < end; i++) {
    if (tokens[i].text === ',' || i === end - 1) {
      if (i > first) nested.push(predicate(tokens, first, i));
      first = i + 1;
    } else if (open.has(tokens[i].text)) i = tokens[i].mate;
  }
  if (head === 'not' && nested.length === 1 && nested[0] !== null) return !nested[0];
  if (head === 'all') return nested.includes(false) ? false : nested.includes(null) ? null : true;
  if (head === 'any') return nested.includes(true) ? true : nested.includes(null) ? null : false;
  return null;
}

function testAttribute(tokens, start, end) {
  if (tokens[start]?.text === 'cfg' && tokens[start + 1]?.text === '(')
    return predicate(tokens, start + 2, end - 1) === false;
  return (tokens[start]?.text === 'test' && start + 1 === end)
    || (tokens[start]?.text === 'tokio' && tokens[start + 1]?.text === '::' && tokens[start + 2]?.text === 'test');
}

function skipTestItem(tokens, begin, modules, file) {
  let groupUse = false;
  for (let j = begin; j < tokens.length; j++) {
    const t = tokens[j];
    if (t.text === 'use') groupUse = true;
    if (t.text === 'mod' && tokens[j + 2]?.text === ';') modules.add(tokens[j + 1].text);
    if (t.text === ';' || t.text === ',') return j + 1;
    if (t.text === '{' && !groupUse) return t.mate + 1;
    if (open.has(t.text)) j = t.mate;
    else if (close.has(t.text)) return j;
  }
  assert.fail(file + ': unterminated test item near line ' + tokens[begin]?.line);
}

export function rustSource(raw, file = 'source.rs') {
  const source = raw.replace(/^\uFEFF/, '').replace(/\r\n/g, '\n');
  const { tokens: all, safety } = scan(source, file);
  const tokens = [], tests = new Set();
  let testFile = false;
  for (let i = 0; i < all.length;) {
    if (all[i].text !== '#' || (all[i + 1]?.text !== '[' && all[i + 1]?.text !== '!')) {
      tokens.push(all[i++]);
      continue;
    }
    const start = i;
    let isTest = false;
    while (all[i]?.text === '#') {
      const inner = all[i + 1]?.text === '!';
      const left = i + (inner ? 2 : 1);
      if (all[left]?.text !== '[') break;
      const end = all[left].mate;
      if (testAttribute(all, left + 1, end)) {
        if (inner) testFile = true;
        else isTest = true;
      }
      i = end + 1;
    }
    if (isTest) i = skipTestItem(all, i, tests, file);
    else tokens.push(...all.slice(start, Math.max(i, start + 1)));
    if (i === start) i++;
  }
  expectPairs(tokens, file);
  const lines = source.length ? source.split('\n').length - Number(source.endsWith('\n')) : 0;
  return { source, file, tokens, lines, safety, tests, testFile };
}
