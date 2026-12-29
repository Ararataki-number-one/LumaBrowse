// Usage: node tests/e2e-v51-snapshot-upgrade.mjs artifacts/<extracted-v5.0.0-directory>
// Both binaries are copied into the fixture. No installed app or profile is opened.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { hash, isolated, root, secret } from './v50-fixture.mjs';

const artifactRoot = fs.realpathSync(path.join(root, 'artifacts')) + path.sep;
const { version } = JSON.parse(fs.readFileSync(path.join(root, 'package.json')));
assert.match(version, /^\d+\.\d+\.\d+$/);
assert(process.argv[2], 'Expected an extracted v5.0.0 release under artifacts/');
const previous = path.resolve(process.argv[2]);
const candidate = path.join(artifactRoot, 'release-v' + version, 'LumaBrowse-v' + version + '-Windows-x64');
function copyPair(source, dest, expected) {
  assert(source.startsWith(artifactRoot));
  assert.equal(fs.realpathSync(source), source);
  fs.mkdirSync(dest);
  for (const file of ['LumaBrowse.exe', 'WebView2Loader.dll']) {
    const from = path.join(source, file);
    assert(fs.lstatSync(from).isFile());
    const target = path.join(dest, file);
    fs.copyFileSync(from, target);
    assert.equal(hash(target), expected[file]);
  }
  return path.join(dest, 'LumaBrowse.exe');
}

const result = await isolated('snapshot-upgrade', async ({ cwd, data, launch }) => {
  const oldApp = copyPair(previous, path.join(cwd, 'old'), {
    'LumaBrowse.exe': '53ec916f11528d0ed79c10540efdcd96374b8dce31c3f4334e3f70cfe70be359',
    'WebView2Loader.dll': '86545b66cdb0603bc26b626fb9ad610cb6e71f28d468f5ea66df23b03dda96d5',
  });
  const manifest = fs.readFileSync(path.join(candidate, 'SHA256SUMS.txt'), 'utf8').trim().split(/\r?\n/);
  const newApp = copyPair(candidate, path.join(cwd, 'new'), Object.fromEntries(manifest.map(l => l.split('  ').reverse())));
  const marker = secret();
  const saved = await launch(oldApp, '5.0.0', async ({ cmd, boot }) => {
    const { id, config } = boot.profiles[0];
    const snapshots = [];
    config.pages = ['https://example.org/legacy'];
    await cmd('import_profile_cookies', { profileId: id, rawText: 'fixture=' + marker, defaultDomain: 'example.org' });
    for (const memory of [4, 8, 16, 32]) {
      config.fingerprint.deviceMemory = memory;
      config.fingerprint.seed = 10000 + memory;
      await cmd('save_profile', { id, config, count: 1 });
      const meta = await cmd('create_profile_snapshot', { profileId: id, label: 'Before upgrade ' + memory });
      assert.equal(meta.cookieCount, 1);
      assert.match(meta.sha256, /^[a-f0-9]{64}$/);
      const file = path.join(data, 'snapshots', String(id), meta.id + '.json');
      const raw = fs.readFileSync(file, 'utf8');
      assert.equal(JSON.parse(raw).payload.config.fingerprint.deviceMemory, memory);
      assert(!raw.includes(marker), 'Plaintext cookie in legacy snapshot');
      snapshots.push({ profileId: id, snapId: meta.id, file, digest: hash(file), memory });
    }
    return snapshots;
  });
  await launch(newApp, version, async ({ cmd, boot }) => {
    assert.equal(boot.profiles[0].config.fingerprint.deviceMemory, 32);
    for (const { profileId, snapId, file, memory, digest } of saved) {
      assert.equal(hash(file), digest, 'Upgrade altered a legacy snapshot');
      await cmd('import_profile_cookies', { profileId, rawText: 'fixture=changed', defaultDomain: 'example.org' });
      const { config } = await cmd('restore_profile_snapshot', { profileId, snapId });
      assert.equal(config.fingerprint.deviceMemory, memory);
      assert.equal(config.fingerprint.seed, 10000 + memory);
      assert.deepEqual(config.pages, ['https://example.org/legacy']);
      const destPath = path.join(cwd, 'fixture.json');
      assert.equal(await cmd('export_profile_cookies', { profileId, destPath, format: 'json' }), 1);
      assert(fs.readFileSync(destPath, 'utf8').includes(marker), 'Encrypted synthetic cookie was not restored');
      fs.unlinkSync(destPath);
      assert.equal(hash(file), digest);
    }
    const { file, profileId, snapId } = saved[0];
    const invalid = JSON.parse(fs.readFileSync(file, 'utf8'));
    invalid.payload.config.fingerprint.deviceMemory = 8;
    fs.writeFileSync(file, JSON.stringify(invalid));
    await assert.rejects(cmd('restore_profile_snapshot', { profileId, snapId }), /SHA-256/);
    assert.equal((await cmd('list_profiles'))[0].config.fingerprint.deviceMemory, 32);
  });
  return { version, source: hash(oldApp), binary: hash(newApp), restored: saved.length, tamperRejected: true };
});
console.log('ALL PASS: original 5.0.0 integer snapshots, encrypted data and tamper rejection', JSON.stringify(result));
