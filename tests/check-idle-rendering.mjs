// Cheap build-time checks in addition to the Windows process-tree CPU gate.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';

const source = dir => fs.readdirSync(dir, { recursive: true })
  .filter(file => /\.(tsx?|css|rs)$/.test(file) && !/(^|[/\\])(tests?\.rs|tests?[/\\])/.test(file))
  .map(file => [path.join(dir, file), fs.readFileSync(path.join(dir, file), 'utf8')]);
const rust = source('src-tauri/src');
const frontend = source('src');
const managers = rust.filter(([, code]) => code.includes('lean_webview_args'));
assert(managers.length > 0, 'Manager policy must be checked');
for (const [file, code] of managers) {
  const args = code.match(/let lean_webview_args\s*=\s*"([^"]+)"/)?.[1];
  assert(args, 'Expected manager flags in ' + file);
  assert.match(args, /--use-angle=d3d11/);
  assert.doesNotMatch(args, /--(?:force[_-]low[_-]power[_-]gpu|disable-gpu(?:-compositing)?)\b/);
}
for (const [file, code] of rust) {
  assert.doesNotMatch(code, /["']--force[_-]low[_-]power[_-]gpu/, file);
}
for (const [file, code] of frontend) {
  if (file.endsWith('.css')) {
    assert.doesNotMatch(code, /lumaWaveFlow/, file);
    for (const rule of code.matchAll(/\.luma-wave[-\w]*\s*\{([^}]*)\}/g))
      assert.doesNotMatch(rule[1], /animation[^;]*infinite/, file);
  }
  if (/topbar-(running|transfers)-pill|PhoneSyncPage|phone-sync-status/.test(code))
    assert.doesNotMatch(code, /\banimate-pulse\b/, file);
}
console.log('PASS hardware compositing and static persistent indicators');
