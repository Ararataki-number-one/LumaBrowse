// Packaged, loopback-only privacy and regional settings regression suite.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { withPrivacySession } from './loopback-privacy.mjs';

const received = [];
const html = fs.readFileSync(path.join(import.meta.dirname, 'fixtures/v45-local.html'));
function serve(req, res, url) {
  if (url.pathname !== '/arena') {
    res.writeHead(403).end();
    return;
  }
  const fields = new Map();
  for (let i = 0; i < req.rawHeaders.length; i += 2) {
    const key = req.rawHeaders[i].toLowerCase();
    if (['user-agent', 'accept-language', 'sec-ch-ua', 'sec-ch-ua-platform'].includes(key)) {
      fields.set(key, [...(fields.get(key) || []), req.rawHeaders[i + 1]]);
    }
  }
  received.push({ url: url.href, fields });
  const workers = url.searchParams.has('blocked') ? "'none'" : 'blob:';
  res.writeHead(200, {
    'Content-Type': 'text/html; charset=utf-8', 'Cache-Control': 'no-store',
    'Content-Security-Policy': "default-src 'none'; script-src 'unsafe-inline'; img-src data:; " +
      "frame-src 'self' about:; worker-src " + workers,
  });
  res.end(html);
}

await withPrivacySession('v450-arena-', serve, async ({
  page, invoke, origin, boot, engine, api, get, ctl, open, waitForCondition,
}) => {
  function mcp(id) {
    const params = { name: 'align_profile_geo', arguments: { id } };
    const msg = { jsonrpc: '2.0', id: 1, method: id ? 'tools/call' : 'tools/list', params };
    const { result, error } = ctl(['mcp'], JSON.stringify(msg) + '\n');
    assert(!error, JSON.stringify(error));
    if (!id) return result.tools;
    const text = result.content[0].text;
    return result.isError ? { error: text } : JSON.parse(text);
  }

  const geo = boot.profiles[0].id;
  const before = await get(geo);
  assert(mcp().some((t) => t.name === 'align_profile_geo' && !t.annotations.readOnlyHint));
  await api(geo, 'align-geo', { probeIfMissing: 'yes' }, 400);
  const report = await api(geo, 'align-geo', {});
  assert.equal(report.source, 'cached_route');
  assert.equal(report.profileId, geo);
  assert.equal(report.countryCode, 'JP');
  assert.equal(report.exitIp, '203.0.113.42');
  assert.equal(report.timezone, 'Asia/Tokyo');
  assert.equal(report.languages[0], 'ja-JP');
  assert.equal(report.webrtcMode, 'proxy_only');
  assert.deepEqual([report.latitude, report.longitude], [35.6762, 139.6503]);
  assert(report.changedFields.includes('webrtc') && report.changedFields.includes('timezone'));
  const aligned = (await get(geo)).config.fingerprint;
  assert.deepEqual([aligned.timezoneMode, aligned.languageMode, aligned.geolocationMode],
    ['custom', 'custom', 'custom']);
  assert.deepEqual([aligned.geoLatitude, aligned.geoLongitude], [report.latitude, report.longitude]);
  assert.deepEqual(aligned.languages, report.languages);
  assert.equal(aligned.webrtc, report.webrtcMode);
  assert.equal((await api(geo, 'snapshots')).snapshots[0].id, report.snapshotId);
  assert.deepEqual(ctl(['align-geo', String(geo)]).changedFields, []);
  assert.equal(mcp(geo).snapshotId, null);
  assert.equal((await api(geo, 'snapshots')).count, 1);
  const restored = await invoke(page, 'restore_profile_snapshot', { profileId: geo, snapId: report.snapshotId });
  assert.deepEqual(restored.config.fingerprint, before.config.fingerprint);
  await page.getByTestId('inspect-profile-btn-' + geo).click();
  const audit = page.getByTestId('drawer-antidetect-audit');
  await audit.getByRole('button', { name: '按代理校准地理' }).click();
  await audit.getByText(/Asia\/Tokyo/).first().waitFor();
  await page.getByTestId('drawer-snapshots-strip').getByText('按代理校准地理前自动保护').first().waitFor();
  assert.equal((await api(geo, 'snapshots')).count, 3);
  await page.keyboard.press('Escape');
  console.log('PASS cached region, rollback, idempotency, CLI, MCP and lazy drawer');

  const create = async (name, seed, webrtc, proxy = origin) => {
    const cfg = structuredClone(boot.prefs.quick);
    Object.assign(cfg, { name, runtime: 'chromium', runtimeVersion: '', proxy, bridgeAlways: true });
    Object.assign(cfg.fingerprint, {
      enabled: true, seed, webrtc, canvas: 'noise', userAgentMode: 'auto',
      browserVersion: engine.version.split('.')[0], languageMode: 'custom', languages: ['en-US', 'en'],
      timezoneMode: 'custom', timezone: 'America/New_York', screenMode: 'custom',
      screenWidth: 1920, screenHeight: 1080,
    });
    const [id] = await invoke(page, 'save_profile', { id: 0, count: 1, config: cfg });
    return id;
  };
  const direct = await create('Direct', 17, 'disabled', '');
  assert.match((await api(direct, 'align-geo', { probeIfMissing: true }, 409)).error, /未绑定代理/);
  const a = await create('Local A', 1234567, 'proxy_only');
  const b = await create('Local B', 7654321, 'disabled');
  assert.match((await api(a, 'align-geo', {}, 409)).error, /测速/);
  assert.equal((await api(a, 'snapshots')).count, 0);
  const visit = async (id, route, action) => {
    const url = origin + route;
    const prior = received.length;
    if (action === 'open') {
      await open(id, ['about:blank']);
      await waitForCondition(async () =>
        (await invoke(page, 'list_profile_tabs', { profileId: id })).some((t) => t.url === 'about:blank'),
        15000, 100, 'initial tab');
    }
    if (action === 'reload') {
      await api(id, 'page/eval', {
        expression: "document.getElementById('ready').removeAttribute('id'); setTimeout(() => location.reload(), 50); return true;",
      });
    } else {
      await api(id, 'page/open-url', { url });
    }
    await waitForCondition(() => received.slice(prior).some((r) => r.url === url), 15000, 100, 'HTTP');
    const ready = await api(id, 'page/wait', { selector: '#ready', timeoutMs: 12000 });
    assert(ready.matched && ready.url === url, JSON.stringify(ready));
    const { result } = await api(id, 'page/eval', { expression: 'window.result' });
    assert(result && !result.error, result?.error);
    return result;
  };
  const first = await visit(a, '/arena', 'open');
  const headers = received.find((r) => r.url === origin + '/arena').fields;
  console.log('Loopback request', Object.fromEntries(headers), 'JS brands', first.brands);
  assert.deepEqual(headers.get('user-agent'), [first.userAgent]);
  assert.match(first.userAgent, /Windows NT .*Chrome\//);
  assert.equal(headers.get('accept-language')[0].split(',')[0], 'en-US');
  assert.deepEqual(headers.get('sec-ch-ua-platform'), [JSON.stringify(first.platform)]);
  assert.equal(first.platform, 'Windows');
  assert.deepEqual(headers.get('sec-ch-ua'), [
    first.brands.map(b => JSON.stringify(b.brand) + ';v=' + JSON.stringify(b.version)).join(', '),
  ]);
  const major = (await get(a)).config.fingerprint.browserVersion;
  assert.equal(first.brands.find(({ brand }) => brand === 'Chromium')?.version, major);
  assert(headers.get('sec-ch-ua')[0].includes('"Chromium";v="' + major + '"'));
  assert(first.userAgent.includes('Chrome/' + major + '.'));
  assert.equal(first.language, 'en-US');
  assert.deepEqual(first.languages, ['en-US', 'en']);
  assert.deepEqual(first.defaultLocales, ['en-US', 'en-US', 'en-US']);
  assert.equal(first.explicitLocale, 'de-DE');
  assert.equal(first.timezone, 'America/New_York');
  assert.deepEqual(first.locales, ['en-US', 'en-US']);
  assert.deepEqual([first.width, first.height, first.availWidth], [1920, 1080, 1920]);
  assert.equal(first.availHeight, first.height - 40);
  console.log('WebRTC proxy_only', first.rtc);
  assert.equal(first.rtc.leaked, false);
  assert.equal(first.rtc.initial, 'relay');
  assert.equal(first.rtc.policy, 'relay');
  console.log('PASS loopback headers, Intl defaults and explicit locale, frame locales, screen bounds and no raw host ICE address');

  const score = await api(a, 'audit');
  assert.equal(score.liveVerified, true);
  assert.equal(score.checks.reduce((n, c) => n + c.maxScore, 0), 100);
  assert.equal(score.score, score.checks.reduce((n, c) => n + c.score, 0));
  assert.equal(score.score, 100, JSON.stringify(score));
  assert.equal(score.grade, 'A+');
  assert(score.checks.every((item) => item.status === 'pass'), JSON.stringify(score));
  const detail = (report) => report.checks.find((c) => c.id === 'automation-stealth').detail;
  assert.doesNotMatch(detail(score), /未验证.*Worker/);
  console.log('PASS live audit ' + score.score + '/100, ' + detail(score));
  await invoke(page, 'set_profile_human_takeover', { profileId: a, active: true });
  assert.match((await api(a, 'align-geo', {}, 423)).error, /人工接管/);
  assert.match(mcp(a).error, /423/);
  await invoke(page, 'set_profile_human_takeover', { profileId: a, active: false });
  const second = await visit(a, '/arena', 'reload');
  assert.match(first.canvas, /^[0-9a-f]{64}$/);
  assert.equal(second.canvas, first.canvas);
  assert.equal(first.existing, null);
  assert.equal(second.existing, 'local');
  await visit(a, '/arena?blocked', 'navigate');
  const restricted = await api(a, 'audit');
  assert(restricted.liveVerified);
  assert(restricted.score < 100);
  assert.match(detail(restricted), /未验证.*Worker/);
  console.log('PASS HTTP and MCP 423, CSP-blocked Worker reported as unavailable');
  const other = await visit(b, '/arena?b', 'open');
  console.log('WebRTC disabled', other.rtc, 'canvas isolation', other.canvas !== first.canvas);
  assert.equal(other.rtc.leaked, false);
  assert.equal(other.rtc.policy, 'disabled');
  assert.equal(other.existing, null);
  assert.match(other.canvas, /^[0-9a-f]{64}$/);
  assert.notEqual(other.canvas, first.canvas);
  console.log('PASS deterministic canvas after reload, independent storage and canvas, disabled WebRTC');
});
console.log('ALL PASS: local privacy regression suite');
