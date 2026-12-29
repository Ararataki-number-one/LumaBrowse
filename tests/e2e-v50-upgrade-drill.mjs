// Run after Build-Windows.ps1. Original v4.7.0 EXEs must be in the local Cargo
// cache or v50.tmp/legacy. Only execute the hash-pinned release artifacts.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { hash, isolated, name, release, root, seed, version } from './v50-fixture.mjs';

const old = '4.7.0';
// docs/releases/v4.7.0.md. The previous installer itself is NOT safe to run
// alongside an installed copy. Wrap the verified old binaries in the isolated ISS.
const previous = {
  'LumaBrowse.exe': '24d0bac0065918f2896df6cd1d099388433043e9df15d2a3140c3d9e39e844a0',
  'lumactl.exe': '56c938c72a22c1f1f44212209c08dc0d4df8e355dd1f8d255a8c79ce13f02f24',
};
const portable = path.join(release, name);
const latest = JSON.parse(fs.readFileSync(path.join(release, 'latest.json'), 'utf8'));
assert.equal(latest.version, version);
const zip = portable + '.zip', setup = portable + '-Setup.exe';
for (const [file, sha, size, url] of [
  [zip, latest.sha256, latest.sizeBytes, latest.downloadUrl],
  [setup, latest.installerSha256, latest.installerSizeBytes, latest.installerUrl],
]) {
  assert.equal(hash(file), sha);
  assert.equal(fs.statSync(file).size, size);
  assert.equal(url, 'https://github.com/Ararataki-number-one/LumaBrowse/releases/download/v' +
    version + '/' + path.basename(file));
}

const target = path.join(root, 'src-tauri/target/release');
const build = path.join(target, 'build/lumabrowse');
const cache = [path.join(root, 'v50.tmp/legacy'), path.join(target, 'deps'),
  ...fs.existsSync(build) ? fs.readdirSync(build).map(d => path.join(build, d, 'out')) : []]
  .filter(dir => fs.existsSync(dir) && fs.realpathSync(dir).startsWith(root + path.sep));
const fixtures = cache.flatMap(dir => fs.readdirSync(dir)
  .filter(file => /^backend_integration-[0-9a-f]+\.exe$/i.test(file)).map(file => path.join(dir, file)))
  .sort((a, b) => fs.statSync(b).mtimeMs - fs.statSync(a).mtimeMs);
assert(fixtures.length, 'Missing release Rust integration test binary');
const compiler = [process.env.ISCC_EXE,
  path.join(process.env.LOCALAPPDATA, 'Programs/Inno Setup 6/ISCC.exe'),
  path.join(process.env['ProgramFiles(x86)'], 'Inno Setup 6/ISCC.exe')].find(p => p && fs.existsSync(p));
assert(compiler, 'Inno Setup 6 compiler required for the isolated legacy fixture');

const files = fs.readdirSync(portable, { recursive: true })
  .filter(f => fs.statSync(path.join(portable, f)).isFile()).sort();
function legacyFiles(dir) {
  fs.cpSync(portable, dir, { recursive: true });
  for (const [file, sha] of Object.entries(previous)) {
    const src = cache.map(d => path.join(d, file))
      .find(f => fs.existsSync(f) && fs.statSync(f).size === (file === 'lumactl.exe' ? 1032192 : 31972864) && hash(f) === sha);
    assert(src, 'Provide the original v4.7.0 ' + file + ' in v50.tmp/legacy');
    fs.copyFileSync(src, path.join(dir, file));
  }
  const rows = files.filter(f => f !== 'SHA256SUMS.txt')
    .map(f => hash(path.join(dir, f)) + '  ' + f.replaceAll('\\', '/'));
  fs.writeFileSync(path.join(dir, 'SHA256SUMS.txt'), rows.join('\n') + '\n');
}
function comparePayload(dir) {
  for (const f of files) assert.equal(hash(path.join(dir, f)), hash(path.join(portable, f)), f);
}
function digest(value) {
  return createHash('sha256').update(JSON.stringify(value)).digest('hex');
}

async function inventory({ cmd, api, url, boot }) {
  const profiles = await cmd('list_profiles');
  const routes = await cmd('list_routes');
  const accounts = await cmd('list_accounts');
  const prefs = await cmd('get_prefs');
  const hibernated = await cmd('list_hibernated_profiles');
  const snapshots = [], bookmarks = [];
  for (const { id: profileId } of profiles) {
    snapshots.push(...await cmd('list_profile_snapshots', { profileId }));
    const items = await cmd('list_profile_bookmarks', { profileId });
    for (const item of items) bookmarks.push({ profileId, ...item });
  }
  const counts = { profiles: profiles.length, groups: new Set(profiles.map(p => p.config.group)).size,
    routes: routes.length, accounts: accounts.length, snapshots: snapshots.length,
    bookmarks: bookmarks.length, hibernated: hibernated.length };
  assert.deepEqual(counts, { profiles: 6, groups: 2, routes: 2, accounts: 2,
    snapshots: 2, bookmarks: 4, hibernated: 1 });
  assert.equal(profiles.filter(p => p.hasProxyAuth).length, 4);
  assert(routes.every(r => r.hasAuth));
  assert(hibernated[0].urls.includes(url));
  assert(snapshots.every(s => s.hasProxy && s.cookieCount === 1 && s.tabCount === 1));
  assert.equal(prefs.workspace, '青禾工作室');
  assert.equal(prefs.theme, 'warm');
  assert.equal(prefs.browserPerformanceMode, 'eco');
  const health = await api('system/integrity');
  assert(health.healthy && health.redbOk);
  assert.deepEqual(health.issues, []);
  for (const key of ['profiles', 'routes', 'accounts']) assert.equal(health[key + 'Count'], counts[key]);
  const { healthy, redbOk, dpapiChecked, dpapiHealthy, dpapiCorrupted } = health;
  // 4 profile proxies, 2 routes, 2 passwords, 2 TOTP seeds, and the API token.
  assert.equal(dpapiChecked, 11);
  assert.equal(dpapiHealthy, dpapiChecked);
  assert.equal(dpapiCorrupted, 0);
  const values = { profiles, routes, accounts, snapshots, bookmarks, hibernated, prefs };
  const checksums = Object.fromEntries(Object.entries(values).map(([k, v]) => [k, digest(v)]));
  return { version: boot.version, counts, integrity: { healthy, redbOk, dpapiChecked, dpapiHealthy,
    dpapiCorrupted }, checksums };
}

const result = await isolated('install-test', async ({ cwd, data, launch, tracked }) => {
  const dir = path.join(cwd, 'Test Install');
  const installed = path.join(dir, 'LumaBrowse.exe');
  const standalone = path.join(cwd, 'portable');
  const branch = path.join(cwd, 'zip-branch');
  const library = path.join(branch, 'data');
  const run = (exe, args, work = cwd, env = {}) => {
    const child = spawnSync(exe, args, { cwd: work, windowsHide: true, encoding: 'utf8', timeout: 200000,
      env: { ...process.env, TMP: work, TEMP: work, ...env } });
    tracked.add(child.pid);
    for (const [, pid] of (child.stdout || '').matchAll(/tracked=(\d+)/g)) tracked.add(Number(pid));
    if (child.error) throw child.error;
    assert.equal(child.status, 0, child.stderr + child.stdout);
    return child.stdout;
  };
  const rust = (operation, work = cwd) => {
    const stdout = run(fixtures[0], ['--exact', 'golden_upgrade_verifier', '--nocapture'], work,
      { LUMA_GOLDEN_CHECK: operation });
    assert.match(stdout, /1 passed/);
    return stdout;
  };
  const decoded = work => {
    const value = rust('data', work).match(/decoded=([0-9a-f]{64})/);
    assert(value, 'No decoded data digest');
    return value[1];
  };
  const inno = phase => {
    const stdout = run('powershell.exe', ['-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass',
      '-File', path.join(import.meta.dirname, 'v50-install.ps1'), '-Phase', phase]);
    if (phase === 'uninstall') return;
    assert.equal(stdout.match(/installed=([0-9.]+)/)?.[1], phase === 'legacy' ? old : version);
    for (const location of ['desktop', 'group']) {
      assert(fs.existsSync(path.join(dir, 'test-shell', location, 'lulu浏览器.lnk')));
    }
  };
  legacyFiles(standalone);
  run(compiler, ['/Q', '/O' + cwd, '/Flegacy', '/DAppVersion=' + old, '/DPayloadDir=' + standalone,
    path.join(root, 'installer/LumaBrowse.iss')]);
  fs.copyFileSync(setup, path.join(cwd, 'upgrade.exe'));
  assert.equal(hash(path.join(cwd, 'upgrade.exe')), latest.installerSha256);
  inno('legacy');
  assert.equal(hash(installed), previous['LumaBrowse.exe']);
  const sentinel = path.join(dir, 'unowned-user-data.txt');
  fs.writeFileSync(sentinel, 'keep');
  const before = await launch(installed, old, async ctx => {
    await seed(ctx);
    return inventory(ctx);
  });
  assert(fs.statSync(path.join(data, 'lumabrowse.redb')).size > 0);
  const baseline = decoded(cwd);
  console.log('PASS v4.7.0 redb, DPAPI and two restorable snapshots', before.counts);
  await delay(1000);
  // Fork the closed v4.7 library before either new executable opens it.
  fs.cpSync(data, library, { recursive: true });
  assert.equal(decoded(branch), baseline);
  const check = async (exe, work) => {
    const after = await launch(exe, version, inventory, path.join(work, 'data'));
    assert.deepEqual(after, { ...before, version });
    assert.equal(decoded(work), baseline, 'Unmasked library or restored snapshot changed');
    return { ...after, decryptedRecordsEqual: true };
  };
  fs.copyFileSync(zip, path.join(cwd, 'candidate.zip'));
  assert.equal(hash(path.join(cwd, 'candidate.zip')), latest.sha256);
  assert(rust('archive').includes('verified=' + version));
  assert.equal(hash(path.join(standalone, 'LumaBrowse.exe.old')), previous['LumaBrowse.exe']);
  comparePayload(standalone);
  const zipData = await check(path.join(standalone, 'LumaBrowse.exe'), branch);
  console.log('PASS POSIX ZIP, SHA256SUMS, atomic swap and portable upgrade');
  inno('upgrade');
  comparePayload(dir);
  assert.equal(fs.readFileSync(sentinel, 'utf8'), 'keep');
  const setupData = await check(installed, cwd);
  console.log('PASS silent installation and upgrade, isolated shortcuts, all fields preserved');
  inno('uninstall');
  assert.equal(fs.readFileSync(sentinel, 'utf8'), 'keep');
  assert(!fs.existsSync(installed));
  for (const location of ['desktop', 'group'])
    assert(!fs.existsSync(path.join(dir, 'test-shell', location, 'lulu浏览器.lnk')));
  assert.equal(decoded(cwd), baseline, 'Library changed during uninstall');
  console.log('PASS non-destructive uninstall');
  return {
    version, passed: true, checkedAt: new Date().toISOString(), legacySha256: previous['LumaBrowse.exe'],
    binarySha256: hash(path.join(portable, 'LumaBrowse.exe')), before,
    portable: { sha256: latest.sha256, strictPosixPaths: true, manifestVerified: true,
      filesMatched: files.length, atomicSwap: true, after: zipData },
    installer: { sha256: latest.installerSha256, filesMatched: files.length,
      legacyFixture: 'Hash-pinned v4.7.0 binaries repackaged with the isolated Inno Setup 6 script',
      currentUser: true, verySilent: true, registrationDisabled: true, isolatedShortcuts: true,
      after: setupData, uninstallPreservedUserData: true },
    verification: 'GET /api/v1/system/integrity, per-category IPC digests, full decrypted redb library, ' +
      'hibernation, both restored snapshots and pending cookies, same Windows user',
  };
});
fs.writeFileSync(path.join(root, 'artifacts/upgrade-v5.0.0.json'), JSON.stringify(result, null, 2) + '\n');
console.log('PASS v4.7.0 -> v5.0.0, zero fixture data loss');
