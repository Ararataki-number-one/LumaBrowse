import fs from 'node:fs';
import path from 'node:path';
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';

// Exercise the contract gate itself. Only mutate a disposable source copy.
const root = path.resolve(import.meta.dirname, '..');
process.chdir(root);
const artifacts = path.join(root, 'artifacts');
fs.mkdirSync(artifacts, { recursive: true });
assert.equal(fs.realpathSync(artifacts), artifacts);
const temp = fs.mkdtempSync(path.join(artifacts, 'contracts-'));
assert.equal(fs.realpathSync(temp), temp);
try {
  for (const file of [
    'src/api', 'src-tauri/src', 'tsconfig.json', 'tests/check-ipc-contracts.mjs',
    'tests/rust', 'tests/fixtures/ipc-public-keys.json',
  ]) {
    const target = path.join(temp, file);
    fs.mkdirSync(path.dirname(target), { recursive: true });
    fs.cpSync(path.resolve(file), target, {
      recursive: true,
      filter: origin => !fs.lstatSync(origin).isSymbolicLink(),
    });
  }
  function check(why, needle, negative) {
    const result = spawnSync(process.execPath, ['tests/check-ipc-contracts.mjs'], {
      cwd: temp, encoding: 'utf8', windowsHide: true, timeout: 90000,
    });
    if (result.error) throw result.error;
    const all = result.stdout + result.stderr;
    assert.equal(result.status, negative ? 1 : 0, why + ' failed: ' + all.slice(0, 1300));
    assert(all.includes(needle), why + ' stopped at an unexpected check: ' + all.slice(0, 1300));
    console.log(why, negative ? 'rejected as expected' : 'passed', result.status);
  }
  check('reference', 'PASS IPC commands', false);
  for (const [why, source, from, to, expect] of [
    ['typo','src/api/client.ts',"'get_prefs'","'missing_prefs'","command not registered: missing_prefs"],
    ['second API wrapper','src/api/flagshipClient.ts',"'hibernate_profile'","'unknown_hibernate'","command not registered: unknown_hibernate"],
    ['dynamic call','src/api/client.ts',"'get_prefs'","someUnknownVariable","requires a literal command"],
    ['registration','src-tauri/src/lib.rs','commands::system::get_prefs,','','unregistered command get_prefs'],
    ['camel case','src-tauri/src/browser/env_audit/types.rs','rename_all = "camelCase"','rename_all = "snake_case"','Missing camelCase serde annotation on GeoAlignReport'],
    ['private key','src-tauri/src/core/model/preferences.rs','obj.remove("apiToken")','obj.remove("notToken")','Review Preferences masking'],
    ['optional field renamed','src/api/types/memory.ts','managerPrivateWorkingSetBytes?:','managerNewWorkingSetBytes?:','MemoryTelemetrySnapshot: TypeScript/JSON drift'],
    ['scalar drift','src/api/types/quota.ts','updatedAtMs: number;','updatedAtMs: string;','RadarView.updatedAtMs: type or nullability mismatch'],
    ['nullable drift','src/api/types/memory.ts','keptTargetId: string | null;','keptTargetId: string;','FreezeTabsReport.keptTargetId: type or nullability mismatch'],
  ]) {
    const file = path.join(temp, source);
    assert.equal(fs.realpathSync(file), file);
    const old = fs.readFileSync(file, 'utf8');
    assert(old.includes(from), why);
    try {
      fs.writeFileSync(file, old.replace(from, to));
      check(why, expect, true);
    } finally {
      fs.writeFileSync(file, old);
    }
  }
  check('restored snapshot', 'PASS IPC commands', false);
} finally {
  assert.equal(path.dirname(fs.realpathSync(temp)), artifacts);
  assert.match(path.basename(temp), /^contracts-[\w-]{6}$/);
  fs.rmSync(temp, { recursive: true, maxRetries: 5, retryDelay: 100 });
}
