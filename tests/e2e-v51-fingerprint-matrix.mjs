// Real desktop package, ephemeral Control API and non-forwarding loopback proxy.
// withPrivacySession checks the build version, disables update checks and asserts
// Observed foreground activations: 0, including both browser process trees.
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { withPrivacySession } from './loopback-privacy.mjs';

const html = fs.readFileSync(new URL('./fixtures/v51-matrix.html', import.meta.url));
const received = [];
function serve(req, res, url) {
  if (!['/matrix', '/headers', '/frame', '/startup', '/added'].includes(url.pathname))
    return res.writeHead(403).end();
  received.push({ path: url.pathname, headers: req.headersDistinct });
  res.writeHead(200, {
    'Content-Type': 'text/html; charset=utf-8', 'Cache-Control': 'no-store',
    'Permissions-Policy': 'geolocation=()',
    'Accept-CH': 'Sec-CH-UA-Arch, Sec-CH-UA-Bitness, Sec-CH-UA-Platform-Version, Sec-CH-UA-Full-Version-List',
    'Content-Security-Policy': "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; " +
      "img-src data:; frame-src 'self' about:; worker-src blob:; connect-src 'self'",
  });
  res.end(url.pathname === '/matrix' ? html : '<p>Local</p>');
}

const windows = {
  os: 'windows', osVersion: '11', platform: 'Win32', languages: ['en-US', 'en'],
  timezone: 'America/New_York', seed: 424242, cpuCores: 12, deviceMemory: 4,
  geolocationMode: 'custom', geoLatitude: 40.7128, geoLongitude: -74.006,
  screenWidth: 1920, screenHeight: 1080, devicePixelRatio: 1.25, webrtc: 'proxy_only',
  webglVendor: 'Google Inc. (NVIDIA)',
  webglRenderer: 'ANGLE (NVIDIA, NVIDIA GeForce RTX 3060 Direct3D11 vs_5_0 ps_5_0, D3D11)',
  fonts: ['Arial', 'Segoe UI', 'Consolas', 'Microsoft YaHei'],
};
const mac = {
  os: 'macos', osVersion: '15.2', platform: 'MacIntel', languages: ['ja-JP', 'ja'],
  timezone: 'Asia/Tokyo', seed: 4295391538, cpuCores: 10, deviceMemory: 8,
  screenWidth: 1440, screenHeight: 900, devicePixelRatio: 2, webrtc: 'disabled',
  webglVendor: 'Google Inc. (Apple)',
  webglRenderer: 'ANGLE (Apple, ANGLE Metal Renderer: Apple M2 Pro, Unspecified Version)',
  fonts: ['Arial', 'SF Pro Text', 'Menlo', 'PingFang SC'],
};

const ch = (list) => list.map(({ brand, version }) =>
  JSON.stringify(brand) + ';v=' + JSON.stringify(version)).join(', ');

function verify(fp, result, requests) {
  const { main, dedicated, shared, children, offscreen, webgpu, screen, first } = result;
  const apple = fp.os === 'macos';
  const { hints } = main;
  const platform = apple ? 'macOS' : 'Windows';
  const version = fp.browserVersion;
  const language = fp.languages[0];
  const gpu = [fp.webglVendor, fp.webglRenderer, fp.webglVendor, fp.webglRenderer];
  assert.deepEqual(first, [fp.platform, language, fp.cpuCores, fp.timezone]);
  // 1–2. Check the first navigation, then opted-in high entropy request headers.
  assert.deepEqual(requests.map(r => r.path), ['/matrix', '/frame', '/headers']);
  for (const { headers } of requests) {
    assert.deepEqual(headers['user-agent'], [fp.userAgent]);
    assert.deepEqual(headers['accept-language'], [language + ',' + fp.languages[1] + ';q=0.9']);
    assert.deepEqual(headers['sec-ch-ua'], [ch(main.brands)]);
    assert.deepEqual(headers['sec-ch-ua-platform'], [JSON.stringify(platform)]);
    assert.deepEqual(headers['sec-ch-ua-mobile'], ['?0']);
  }
  const opted = requests.at(-1).headers;
  assert.equal(hints.platform, platform);
  assert.equal(hints.platformVersion, apple ? '15.2.0' : '15.0.0');
  assert.equal(hints.architecture, apple ? 'arm' : 'x86');
  assert.equal(hints.bitness, '64');
  assert.equal(hints.mobile, false);
  assert.equal(hints.uaFullVersion, version + '.0.0.0');
  assert.deepEqual(hints.brands, main.brands);
  assert.equal(main.brands.find(b => b.brand === 'Chromium')?.version, version);
  assert.deepEqual(hints.fullVersionList,
    main.brands.map(b => ({ brand: b.brand, version: b.version + '.0.0.0' })));
  assert.deepEqual(opted['sec-ch-ua-platform-version'], [JSON.stringify(hints.platformVersion)]);
  assert.deepEqual(opted['sec-ch-ua-arch'], [JSON.stringify(hints.architecture)]);
  assert.deepEqual(opted['sec-ch-ua-bitness'], [JSON.stringify(hints.bitness)]);
  assert.deepEqual(opted['sec-ch-ua-full-version-list'], [ch(hints.fullVersionList)]);
  // 3–5. Check actual values rather than only comparing realms to each other.
  assert.equal(main.ua, fp.userAgent);
  assert.match(main.ua, apple ? /Macintosh/ : /Windows NT/);
  assert(main.ua.includes('Chrome/' + version + '.'));
  assert.deepEqual([main.platform, main.language, main.languages, main.cores, main.memory],
    [fp.platform, language, fp.languages, fp.cpuCores, fp.deviceMemory]);
  assert.deepEqual(result.locationErrors, [1, 1], 'The site forbids location, including configured coordinates');
  assert.deepEqual(main.locales, [language, language, language, 'de-DE']);
  assert.deepEqual([main.zone, main.explicitZone], [fp.timezone, 'UTC']);
  assert.deepEqual(main.offsets, apple ? [-540, -540] : [300, 240]);
  assert.deepEqual(screen, [fp.screenWidth, fp.screenHeight,
    fp.screenHeight - (apple ? 25 : 40), fp.devicePixelRatio, 0]);
  // 6–8. Both versions of WebGL on regular and OffscreenCanvas plus WebGPU when available.
  assert.deepEqual(main.gpu, [gpu, gpu]);
  assert.deepEqual(offscreen, main.gpu);
  if (webgpu) assert.deepEqual(webgpu, [apple ? 'apple' : 'nvidia', apple ? 'metal-3' : 'ampere',
    fp.webglRenderer.slice(0, 80), fp.webglRenderer]);
  assert.deepEqual(dedicated, main, 'dedicated worker');
  assert.deepEqual(shared, main, 'shared worker');
  assert.equal(children.length, 3);
  children.forEach((frame, i) => assert.deepEqual(frame, main, ['about:blank', 'srcdoc', 'same origin'][i]));
  assert.deepEqual(result.fonts, apple ? [false, true] : [true, false]);
  assert.deepEqual(result.media.map(d => d.kind), ['audioinput', 'videoinput', 'audiooutput']);
  for (const device of result.media) assert.match(device.deviceId, /^[0-9a-f]{64}$/);
  // 9–12. The fixture fails on any altered solid canary, repeated read drift or ICE timeout.
  for (const digest of [...result.canvas, result.audio]) assert.match(digest, /^[0-9a-f]{64}$/);
  assert(Math.abs(result.rect.width - 110) < 1e-5 && result.rect.width !== 110, JSON.stringify(result.rect));
  assert.deepEqual(result.rtc, fp.webrtc === 'disabled' ? { policy: 'disabled', hosts: 0 }
    : { initial: 'relay', policy: 'relay', hosts: 0 });
}

function perfect(report) {
  assert.equal(report.liveVerified, true);
  assert.equal(report.score, 100, JSON.stringify(report.checks.filter(c => c.status !== 'pass')));
  assert.equal(report.grade, 'A+');
  assert.equal(report.fixableCount, 0);
  assert.equal(report.checks.reduce((total, c) => total + c.maxScore, 0), 100);
  assert(report.checks.every(c => c.status === 'pass' && c.score === c.maxScore));
}

await withPrivacySession('v510-matrix-', serve, async ({
  page, invoke, origin, boot, engine, api, get, open, waitForCondition,
}) => {
  console.log('System engine', engine.detectedName, engine.version);
  const create = async (name, settings) => {
    const config = structuredClone(boot.prefs.quick);
    Object.assign(config, { name, runtime: 'chromium', runtimeVersion: '', proxy: origin, bridgeAlways: true });
    Object.assign(config.fingerprint, {
      enabled: true, browserVersion: engine.version.split('.')[0], userAgentMode: 'auto',
      languageMode: 'custom', timezoneMode: 'custom', screenMode: 'custom', webglMetadata: 'custom',
      canvas: 'noise', webglImage: 'noise', clientRects: 'noise', audio: 'noise', fontsMode: 'custom',
      mediaDevices: 'noise', mediaMicrophones: 1, mediaSpeakers: 1, mediaCameras: 1,
      portScanProtection: true, hardwareAcceleration: true, ...settings,
    });
    const [id] = await invoke(page, 'save_profile', { id: 0, count: 1, config });
    const fp = (await get(id)).config.fingerprint;
    for (const [key, value] of Object.entries(settings)) assert.deepEqual(fp[key], value, key);
    return { id, fp };
  };
  const url = origin + '/matrix';
  const closeExtra = async (profileId, path, start) => {
    const tabs = () => invoke(page, 'list_profile_tabs', { profileId });
    const tab = await waitForCondition(async () => {
      if (!received.slice(start).some(r => r.path === path)) return false;
      return (await tabs()).find(t => t.url === origin + path);
    }, 12000, 80, path);
    await invoke(page, 'close_profile_tab', { profileId, targetId: tab.id });
    await waitForCondition(async () => !(await tabs()).some(t => t.id === tab.id), 5000, 80, 'tab close');
    const requests = received.slice(start);
    const extra = requests.filter(r => r.path === path);
    assert.equal(extra.length, 1);
    const main = requests.find(r => r.path === '/matrix');
    for (const field of ['user-agent', 'accept-language', 'sec-ch-ua', 'sec-ch-ua-platform'])
      assert.deepEqual(extra[0].headers[field], main.headers[field], path + ' ' + field);
  };
  const sample = async ({ id, fp }, reload = false) => {
    const start = received.length;
    if (reload) {
      await api(id, 'page/eval', {
        expression: "document.querySelector('#ready').id=''; setTimeout(() => location.reload(), 80); return true;",
      });
    } else await open(id, [url, origin + '/startup']);
    await waitForCondition(() => received.slice(start).some(r => r.path === '/matrix'), 12000, 80, 'first request');
    if (!reload) await closeExtra(id, '/startup', start);
    const ready = await api(id, 'page/wait', { selector: '#ready', timeoutMs: 15000 });
    assert(ready.matched && ready.url === url, JSON.stringify(ready));
    const { result } = await api(id, 'page/eval', { expression: 'window.sample' });
    assert(result && !result.error, result?.error);
    verify(fp, result, received.slice(start).filter(r => r.path !== '/startup'));
    if (!reload) {
      await invoke(page, 'create_profile_tab', { profileId: id, url: origin + '/added' });
      await closeExtra(id, '/added', start);
    }
    console.log('PASS', fp.os, reload ? 'reload' : 'startup', 'WebGL1+2, WebGPU',
      result.webgpu?.[0] || 'unavailable', 'Workers, frames, headers, Intl and privacy');
    return result;
  };
  const a = await create('Matrix A', windows);
  const b = await create('Matrix B', mac);
  const first = await sample(a);
  const again = await sample(a, true);
  const other = await sample(b);
  for (const key of ['canvas', 'audio', 'rect', 'media']) {
    assert.deepEqual(again[key], first[key], key + ' changed on reload');
    assert.notDeepEqual(other[key], first[key], key + ' identical across profiles');
  }
  // 13. Same origin, two concurrently open profiles, storage and cookies survive only in A.
  assert.deepEqual(first.storage, [null, '']);
  assert.deepEqual(again.storage, ['ok', 'matrix=ok']);
  assert.deepEqual(other.storage, [null, '']);
  console.log('PASS deterministic Canvas, audio, ClientRects and media, RTC, cookie and storage isolation');
  // 14. Live scores require all ten checks at full weight.
  for (const { id, fp } of [a, b]) {
    const report = await api(id, 'audit');
    perfect(report);
    console.log('PASS live', fp.os, report.score + '/100', report.grade, 'liveVerified', report.liveVerified);
  }
  // Negative control: a healthy saved profile with a divergent live hardware reading.
  await api(a.id, 'page/eval', {
    expression: "Object.defineProperty(navigator, 'hardwareConcurrency', {value: 1, configurable: true}); return true;",
  });
  try {
    const mismatch = await api(a.id, 'audit');
    assert(mismatch.liveVerified && mismatch.score < 100);
    assert(mismatch.checks.some(c => c.id === 'automation-stealth' && c.status === 'fail' && c.detail.includes('CPU')));
  } finally {
    await api(a.id, 'page/eval', { expression: 'return delete navigator.hardwareConcurrency;' });
  }
  perfect(await api(a.id, 'audit'));
  console.log('PASS live audit rejects hardware drift and recovers after restoration');
  // 15. A saved contradictory profile must fail first. A static repair cannot claim live verification.
  const bad = await create('Matrix repair', {
    ...mac, seed: 31337, platform: windows.platform, userAgentMode: 'custom', userAgent: a.fp.userAgent,
    webglVendor: windows.webglVendor, webglRenderer: windows.webglRenderer,
    fonts: ['Microsoft YaHei'], cpuCores: 0, deviceMemory: 16, screenWidth: 412,
  });
  const before = await api(bad.id, 'audit');
  const ids = ['ua-os-consistency', 'entropy-matrix', 'fonts-auth', 'ports-hw'];
  const clean = report => report.checks.filter(c => ids.includes(c.id) && c.status === 'pass');
  assert.equal(clean(before).length, 0);
  assert(before.fixableCount >= ids.length);
  const fixed = await api(bad.id, 'audit/fix', {});
  assert.equal(fixed.liveVerified, false);
  assert.equal(fixed.fixableCount, 0);
  assert.equal(clean(fixed).length, ids.length);
  const repaired = (await get(bad.id)).config.fingerprint;
  assert.equal(repaired.platform, 'MacIntel');
  assert.match(repaired.userAgent, /Macintosh/);
  assert.match(repaired.webglRenderer, /Apple M/);
  assert(repaired.fonts.includes('Menlo') && !repaired.fonts.includes('Microsoft YaHei'));
  assert.deepEqual([repaired.cpuCores, repaired.deviceMemory, repaired.screenWidth, repaired.seed], [8, 8, 1440, 31337]);
  assert.deepEqual(await invoke(page, 'generate_fingerprint', {
    scope: 'coherence', current: repaired, os: 'macos',
  }), repaired);
  await sample({ id: bad.id, fp: repaired });
  perfect(await api(bad.id, 'audit'));
  console.log('PASS contradictory configuration, automatic repair and live recheck 100/100 A+');
});
console.log('ALL PASS: 15/15 loopback fingerprint dimensions');
