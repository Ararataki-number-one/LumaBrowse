// Source gate for the desktop host and CLI. Build-Windows also runs Clippy
// and the independent syn visitor in src-tauri/src/core/architecture.rs.
import assert from 'node:assert/strict';
import { readRustFiles, rustGraph } from './rust/dependencies.mjs';

const compact = [
  'automation/control_api', 'bin/lumactl', 'browser/cdp', 'browser/env_audit',
  'browser/win32_layout', 'commands/sync', 'commands/system', 'plugins/media_engine',
  'plugins/transfers', 'sync/blob', 'sync/cloud_sync',
];
const budget = file => compact.some(dir => file.startsWith('src/' + dir + '/')) ? 500 : 950;

function check(files) {
  const { units, edges, declarations } = rustGraph(files);
  const problems = [];
  let safetySites = 0, largest = 0, compactLargest = 0;
  for (const { tokens, safety, file, lines } of units.values()) {
    const limit = budget(file);
    largest = Math.max(largest, lines);
    if (limit === 500) compactLargest = Math.max(compactLargest, lines);
    // Count all physical lines in production files, including embedded tests.
    if (lines > limit) problems.push(file + ' has ' + lines + ' lines (limit ' + limit + ')');
    for (let i = 0; i < tokens.length; i++) {
      const { text, line } = tokens[i];
      const next = tokens[i + 1]?.text;
      if ((text === 'unbounded_channel' && ['(', '::'].includes(next)) ||
          (text === 'channel' && tokens[i - 2]?.text === 'mpsc' && tokens[i - 1]?.text === '::'
            && next === '(' && tokens[i + 2]?.text === ')')) {
        problems.push(file + ':' + line + ' unbounded message queue');
      }
      if (['.', '::'].includes(tokens[i - 1]?.text) && ['unwrap', 'expect'].includes(text)
          && ['(', '::'].includes(next)) {
        problems.push(file + ':' + line + ' unchecked ' + text);
      }
      // Include extern declarations, impls and unsafe function pointers too.
      if (text === 'unsafe') {
        safetySites++;
        if (![1, 2, 3].some(d => safety.has(line - d)))
          problems.push(file + ':' + line + ' requires // SAFETY: within the preceding three lines');
      }
    }
  }
  assert(!problems.length, problems.join('\n'));
  return { modules: units.size, declarations, edges, largest, compactLargest, safetySites };
}

// Guard against quiet scanner regressions. Each failure must have the expected
// reason, even if it was caused by multiline syntax, grouped imports or cfg.
function selfTest() {
  const single = src => new Map([['src/lib.rs', src]]);
  assert.throws(() => check(single('fn f(){ let _ = std::sync::mpsc::channel(); }')), /unbounded message/);
  assert.throws(() => check(single('fn f(){ let _ = unbounded_channel::<u8>(); }')), /unbounded message/);
  check(single('fn f(){ let _ = mpsc::channel(1); let _ = oneshot::channel(); }'));
  assert.throws(() => check(single('fn main(){ value\n . unwrap /* why */ (); }')), /unchecked unwrap/);
  assert.throws(() => check(single('fn f(){ value.expect("x"); }')), /unchecked expect/);
  assert.throws(() => check(single('#[cfg(not(test))] fn bad(){ Option::unwrap(x); }')), /unchecked unwrap/);
  assert.throws(() => check(single('#[cfg(any(test, windows))] fn f(){ x.unwrap(); }')), /unchecked unwrap/);
  assert.throws(() => check(single('unsafe extern "system" { fn foo(); }')), /requires \/\/ SAFETY/);
  assert.throws(() => check(single('fn f(){\n// SAFETY: too far\n\n\n\nunsafe { x(); }\n}')), /requires \/\/ SAFETY/);
  assert.throws(() => check(single('fn f(){let x=r#"\n// SAFETY: fake\n"#;\nunsafe { x(); }}')), /requires \/\/ SAFETY/);
  assert.throws(() => check(single('\n'.repeat(951))), /limit 950/);
  assert.throws(() => check(new Map([['src/bin/lumactl/main.rs', '\n'.repeat(501)]])), /limit 500/);
  const production = [
    '#[cfg(all(windows, test))] mod unit { fn f(){ x.unwrap(); }}',
    '#[cfg(test)] mod tests;',
    'pub fn f() { /* nested /* x.unwrap() */ unsafe { } */ let _a = b\'}\';',
    '  let _b = r##"unsafe fn example() { a.expect("fake"); }"##;',
    '  let _c = "unsafe { x.unwrap() }";',
    '  // SAFETY: the test pointer points to local storage.',
    '  unsafe { use_pointer(); }',
    '}',
    '#[cfg(test)] fn test_only(){ z.expect("ok"); }',
  ].join('\n');
  const ok = new Map([['src/lib.rs', production], ['src/tests.rs', 'fn test(){ x.unwrap(); }']]);
  assert.equal(check(ok).safetySites, 1);
  assert.throws(() => check(single(production + '\nfn prod(){ a.unwrap(); }')), /unchecked unwrap/);
  const cycle = new Map([
    ['src/lib.rs', 'pub mod a; pub mod b;'],
    ['src/a.rs', 'use crate::{b::{self as module_b, Run}};'],
    ['src/b.rs', 'fn g(){ super::a::f(); }'],
  ]);
  assert.throws(() => check(cycle), /dependencies cycle/);
  cycle.set('src/b.rs', 'pub(in crate) struct Run;');
  assert.equal(check(cycle).edges, 1);
  cycle.set('src/lib.rs', 'mod a;');
  assert.throws(() => check(cycle), /Unregistered Rust module/);
}

selfTest();
const files = readRustFiles();
for (const dir of compact) {
  const entry = 'src/' + dir + (dir.startsWith('bin/') ? '/main.rs' : '/mod.rs');
  assert(files.has(entry), 'Missing modular entry point: ' + entry);
}
const stats = check(files);
console.log('PASS Rust module ownership, acyclic imports, documented unsafe and zero unwrap/expect', stats);
