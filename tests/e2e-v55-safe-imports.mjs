// Real packaged desktop with fresh isolated data and local fixtures only.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import fs from 'node:fs';
import path from 'node:path';
import { hash, isolated, name, release, root, secret, version } from './v50-fixture.mjs';

const source = path.resolve(process.argv[2] ?? path.join(release, name, 'LumaBrowse.exe'));
assert(source.startsWith(path.join(root, 'artifacts') + path.sep));
assert.equal(path.basename(source), 'LumaBrowse.exe');
const manifest = fs.readFileSync(path.join(release, name, 'SHA256SUMS.txt'), 'utf8');
const digest = new Map(manifest.trim().split(/\r?\n/).map(line => line.split('  ').reverse()));
async function mcpFrames(cwd, data, tracked) {
  const cli = spawn(path.join(cwd, 'lumactl.exe'), ['--data-dir', data, 'mcp'], {
    cwd, windowsHide: true, timeout: 15000, stdio: ['pipe', 'pipe', 'pipe'],
  });
  tracked.add(cli.pid);
  const exit = once(cli, 'close');
  let out = '', err = '';
  cli.stdout.setEncoding('utf8').on('data', s => { out += s; });
  cli.stderr.setEncoding('utf8').on('data', s => { err += s; });
  const ping = JSON.stringify({ jsonrpc: '2.0', id: 7, method: 'ping' });
  cli.stdin.end(Buffer.concat([
    Buffer.from(' '.repeat(1024 * 1024 + 8) + ping + '\r\n'), Buffer.from([255, 10]),
    Buffer.from(ping + '\n'),
  ]));
  const [code] = await exit;
  assert.equal(code, 0);
  assert.equal(err, '');
  const rows = out.trim().split(/\r?\n/).map(x => JSON.parse(x));
  assert.equal(rows.length, 3);
  assert.equal(rows[0].error.code, -32600);
  assert.equal(rows[1].error.code, -32700);
  assert.deepEqual(rows[2], { jsonrpc: '2.0', id: 7, result: {} });
  console.log('PASS one oversized MCP frame drained, malformed bytes rejected, next ping succeeded');
}

async function presetEditor(page) {
  const ui = key => page.getByTestId(key);
  await ui('sidebar-create-btn').click();
  await ui('quick-create-advanced-link').click();
  await ui('fp-preset-export-btn').click();
  const dump = JSON.parse(await ui('fp-preset-textarea').inputValue());
  assert.equal(dump.format, 'lumabrowse-fingerprint-preset-v1');
  for (const field of ['deviceName', 'macAddress', 'webrtcPublicIp', 'webrtcLocalIp'])
    assert.equal(dump.fingerprint[field], '');
  await page.keyboard.press('Escape');
  await ui('fp-preset-modal').waitFor({ state: 'hidden' });
  await ui('fp-preset-import-btn').click();
  await ui('fp-preset-textarea').fill('{"os":"windows","seed":9007199254740992}');
  await ui('fp-preset-apply-btn').click();
  await page.getByText('预设种子超出安全整数范围', { exact: false }).first().waitFor();
  assert(await ui('fp-preset-modal').isVisible());
  dump.fingerprint.seed = 777888999;
  await ui('fp-preset-textarea').fill(JSON.stringify(dump));
  await ui('fp-preset-apply-btn').click();
  await ui('fp-preset-modal').waitFor({ state: 'hidden' });
  assert((await ui('fp-advanced-collapse').innerText()).includes('777888999'));
  console.log('PASS real preset editor export redaction, invalid seed stays open, valid import applied');
}

async function settingsExportCount(cmd, cwd, config) {
  const ids = await cmd('save_profile', { id: 0, count: 101, config: { ...config, name: 'Local batch' } });
  assert.equal(ids.length, 101);
  const destPath = path.join(cwd, 'batch.json');
  const count = await cmd('export_settings_json', { destPath });
  const rawText = fs.readFileSync(destPath, 'utf8');
  const rows = JSON.parse(rawText).profiles;
  assert.equal(count, 100);
  assert.equal(rows.length, count);
  assert(rows.every(row => !row.proxy && !row.fingerprint.deviceName && !row.fingerprint.macAddress));
  assert.equal((await cmd('import_settings_preview', {rawText})).length, count);
  console.log('PASS settings export reports actual size and the whole exported batch can be previewed');
}

await isolated('safe-imports', async ({ cwd, data, launch, tracked }) => {
  const app = path.join(cwd, 'LumaBrowse.exe');
  for (const file of ['LumaBrowse.exe', 'lumactl.exe', 'WebView2Loader.dll']) {
    const origin = path.join(path.dirname(source), file);
    assert.equal(fs.realpathSync(origin), origin);
    const copy = path.join(cwd, file);
    fs.copyFileSync(origin, copy, fs.constants.COPYFILE_EXCL);
    assert.equal(hash(copy), digest.get(file));
  }
  await mcpFrames(cwd, data, tracked);
  const marker = secret(), passphrase = secret();
  const cookies = profileId => ({ profileId, rawText: 'fixture=' + marker, defaultDomain: 'example.org' });
  const backup = path.join(cwd, 'profile.json');
  const bundle = path.join(cwd, 'environment.lpenv');
  const credentials = { inputPath: bundle, passphrase, identityX25519: null };
  const profileId = await launch(app, version, async ({ api, boot, cmd, origin, page }) => {
    const id = boot.profiles[0].id;
    const status = await cmd('get_control_api_status');
    const occupied = Number(new URL(origin).port);
    await assert.rejects(cmd('set_control_api_enabled', { enabled: true, port: occupied }));
    assert.deepEqual(await cmd('get_control_api_status'), status);
    assert.equal((await api('health')).version, version);
    for (const body of [{ profileId: 0 }, { id }, { profileId: null }])
      await api('memory/optimize', body, 400);
    await cmd('save_prefs', { prefs: { ...boot.prefs, apiEnabled: false, apiPort: occupied } });
    const prefs = await cmd('get_prefs');
    assert(prefs.apiEnabled && prefs.apiPort === status.port);
    assert.equal((await api('health')).version, version);
    console.log('PASS failed port change and stale settings preserve original authenticated listener');

    await assert.rejects(cmd('preview_import_cookies', { ...cookies(id), rawText: 'a=b;'.repeat(2001) }));
    assert.equal(await cmd('import_profile_cookies', cookies(id)), 1);
    const staged = path.join(data, 'pending_cookies', id + '.dpapi');
    const raw = fs.readFileSync(staged);
    assert(raw.toString('utf8').startsWith('dpapi:v1:') && !raw.includes(marker));
    const list = await cmd('list_profile_cookies', { profileId: id });
    assert.equal(list.count, 1);
    assert(!JSON.stringify(list).includes(marker));
    const destPath = path.join(cwd, 'preserved.json');
    fs.writeFileSync(destPath, 'existing');
    fs.writeFileSync(staged, 'invalid');
    try {
      await assert.rejects(cmd('export_profile_cookies', { profileId: id, format: 'json', destPath }));
      assert.equal(fs.readFileSync(destPath, 'utf8'), 'existing');
    } finally {
      fs.writeFileSync(staged, raw);
    }
    console.log('PASS staged cookies encrypted and masked, failed export preserves destination');

    await cmd('export_profile_backup', { profileId: id, destPath: backup, encrypt: true });
    const args = { profileId: id, sourcePath: backup };
    assert((await cmd('preview_profile_backup', args)).encrypted);
    const original = fs.readFileSync(backup);
    fs.appendFileSync(backup, ' ');
    await assert.rejects(cmd('restore_profile_backup', args), /重新预览/);
    fs.writeFileSync(backup, original);
    await assert.rejects(cmd('restore_profile_backup', args), /预览/);
    await cmd('preview_profile_backup', args);
    assert.equal((await cmd('restore_profile_backup', args)).id, id);
    console.log('PASS DPAPI profile restore binds the preview to file bytes, single use');

    const exported = await cmd('sync_export_lpenv', { profileIds: [id], outputPath: bundle,
      passphrase, recipientX25519: null, armored: false });
    assert.equal(exported.environmentCount, 1);
    const bytes = fs.readFileSync(bundle);
    assert(!bytes.includes(marker) && !bytes.includes(passphrase));
    const preview = await cmd('sync_preview_lpenv', credentials);
    assert.equal(preview.environments.length, 1);
    const commit = { ...credentials, selectedUuids: [preview.environments[0].syncUuid] };
    fs.appendFileSync(bundle, ' ');
    await assert.rejects(cmd('sync_import_lpenv', commit), /预览/);
    fs.writeFileSync(bundle, bytes);
    await assert.rejects(cmd('sync_import_lpenv', commit), /预览/);
    await cmd('sync_preview_lpenv', credentials);
    const report = await cmd('sync_import_lpenv', commit);
    assert.deepEqual(report.profileIds, [id]);
    assert.equal(report.updatedProfiles, 1);
    await assert.rejects(cmd('sync_import_lpenv', commit), /预览/);
    console.log('PASS offline envelope roundtrip, replaced file and repeated import rejected');
    await presetEditor(page);
    return id;
  });

  await launch(app, version, async ({ cmd, boot, api }) => {
    assert((await api('health')).ok);
    assert(boot.prefs.apiEnabled);
    assert(boot.profiles.some(row => row.id === profileId));
    const output = path.join(cwd, 'verified.json');
    assert.equal(await cmd('export_profile_cookies', { profileId, format: 'json', destPath: output }), 1);
    assert(JSON.parse(fs.readFileSync(output))[0].value === marker, 'pending cookie mismatch');
    console.log('PASS successful profile, pending queue and API state survive restart');
    await settingsExportCount(cmd, cwd, boot.profiles[0].config);
  });
});
console.log('ALL PASS: e2e-v55-safe-imports.mjs');
