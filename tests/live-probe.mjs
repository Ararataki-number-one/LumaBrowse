// Exercise the CDP script body without opening a browser or contacting a site.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import vm from 'node:vm';

const browserScript = file => readFileSync(new URL('../src-tauri/src/browser/' + file, import.meta.url), 'utf8');
const body = browserScript('live_probe.js');
const probe = new vm.Script(`(() => { ${body} })()`);

function sample(overrides = {}) {
  return probe.runInNewContext({
    navigator: { userAgent: 'Test', platform: 'Test', languages: ['en-US'] },
    Navigator: class { get userAgent() { return 'Test'; } },
    window: { devicePixelRatio: 1 },
    screen: { width: 800, height: 600, availHeight: 560 },
    document: {
      createElement: () => ({ getContext: () => null, remove() {} }),
      documentElement: { appendChild() {} },
    },
    setTimeout, clearTimeout,
    ...overrides,
  });
}

test('native Date agrees with its offset and existing keys survive missing APIs', async () => {
  const data = await sample();
  assert.equal(data.dateStringOffsetOk, true);
  assert.equal(data.stealthToStringOk, false);
  assert.equal(data.uaChPlatformVersion, null);
  assert.equal(data.webgpuVendor, null);
  for (const key of [
    'webdriver', 'userAgent', 'platform', 'userAgentDataPlatform', 'brands', 'timezone',
    'intlLocale', 'numberLocale', 'collatorLocale', 'languages', 'hardwareConcurrency',
    'deviceMemory', 'devicePixelRatio', 'screenWidth', 'screenHeight', 'availHeight',
    'webglVendor', 'webglRenderer', 'iframeAvailable', 'iframeConsistent', 'workerConsistent',
  ]) assert.ok(Object.hasOwn(data, key), key);
});

test('signed offsets include fractional hours and detect inconsistent date strings', async () => {
  for (const [text, offset, expected] of [
    ['GMT+0545', -345, true], ['GMT-0330', 210, true], ['GMT-0030', 30, true],
    ['GMT+0000', 0, true], ['GMT+0800', 300, false], ['Invalid Date', NaN, null],
  ]) {
    let instances = 0;
    class SampleDate {
      constructor() { instances++; }
      toString() { return text; }
      getTimezoneOffset() { return offset; }
    }
    const data = await sample({ Date: SampleDate });
    assert.equal(data.dateStringOffsetOk, expected, text);
    assert.equal(instances, 1);
  }
});

test('reads the requested hint, native getter marker and current or legacy adapter info', async () => {
  class Navigator {}
  Object.defineProperty(Navigator.prototype, 'userAgent', Object.getOwnPropertyDescriptor(Map.prototype, 'size'));
  const userAgentData = {
    getHighEntropyValues: async keys => ({ [keys[0]]: '15.2.0' }),
  };
  for (const adapter of [{ info: { vendor: 'intel' } }, { requestAdapterInfo: async () => ({ vendor: 'intel' }) }]) {
    const navigator = { userAgentData, gpu: { requestAdapter: async () => adapter } };
    const data = await sample({ Navigator, navigator });
    assert.equal(data.stealthToStringOk, true);
    assert.equal(data.uaChPlatformVersion, '15.2.0');
    assert.equal(data.webgpuVendor, 'intel');
  }
});

test('denied and unreadable capabilities remain unknown', async () => {
  const data = await sample({
    Navigator: class {},
    navigator: {
      get userAgentData() { throw new Error('blocked'); },
      gpu: { requestAdapter: async () => { throw new Error('blocked'); } },
    },
  });
  assert.equal(data.stealthToStringOk, null);
  assert.equal(data.uaChPlatformVersion, null);
  assert.equal(data.webgpuVendor, null);
});

test('a stalled API cannot delay the other reading or leave timers behind', async () => {
  const pending = new Map();
  const stall = () => new Promise(() => {});
  const result = sample({
    navigator: {
      userAgentData: { getHighEntropyValues: stall },
      gpu: { requestAdapter: async () => ({ info: { vendor: 'amd' } }) },
    },
    setTimeout(callback, delay) { pending.set(callback, delay); return callback; },
    clearTimeout(callback) { pending.delete(callback); },
  });
  assert.deepEqual([...pending.values()], [300, 300]);
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(pending.size, 1);
  for (const callback of pending.keys()) callback();
  const data = await result;
  assert.equal(data.uaChPlatformVersion, null);
  assert.equal(data.webgpuVendor, 'amd');
  assert.equal(pending.size, 0);
});

test('shared Intl defaults respect explicit locales and form factors are returned by value', async () => {
  const language = Intl.NumberFormat().resolvedOptions().locale.startsWith('fr') ? 'ja-JP' : 'fr-FR';
  const context = vm.createContext({
    policy: {
      seed: '1', languages: [language],
      hints: { brands: [], mobile: false, platform: 'Windows', formFactors: ['Desktop'] },
    },
  });
  vm.runInContext(`
    'use strict';
    class WorkerNavigator {}
    globalThis.WorkerNavigator = WorkerNavigator;
    globalThis.navigator = new WorkerNavigator();
    ${browserScript('content_privacy.js')}
    ${browserScript('privacy_shared.js')}
    installShared(globalThis);
  `, context);
  const intl = vm.runInContext('Intl', context);
  for (const key of ['DateTimeFormat', 'NumberFormat', 'Collator', 'RelativeTimeFormat',
    'PluralRules', 'ListFormat', 'Segmenter', 'DisplayNames']) {
    const options = key === 'DisplayNames' ? { type: 'language' } : undefined;
    for (const locale of [undefined, 'de-DE']) {
      const expected = new Intl[key](locale ?? language, options).resolvedOptions().locale;
      assert.equal(new intl[key](locale, options).resolvedOptions().locale, expected, key);
    }
  }
  assert.throws(() => new intl.DisplayNames(), { name: 'TypeError' });
  const read = () => context.navigator.userAgentData.getHighEntropyValues(['formFactors']);
  (await read()).formFactors[0] = 'Mobile';
  assert.equal((await read()).formFactors[0], 'Desktop');
});

test('cross-timezone Date strings, local getters and offset agree across DST and fractional zones', () => {
  for (const tz of ['America/New_York', 'Asia/Kathmandu', 'Asia/Tokyo', 'Europe/London']) {
    const context = vm.createContext({
      policy: { seed: '42', languages: ['en-US', 'en'], timezone: tz },
    });
    vm.runInContext(`
      'use strict';
      class WorkerNavigator {}
      globalThis.WorkerNavigator = WorkerNavigator;
      globalThis.navigator = new WorkerNavigator();
      ${browserScript('content_privacy.js')}
      ${browserScript('privacy_shared.js')}
      installShared(globalThis);
    `, context);
    for (const iso of ['2026-01-15T12:00:00Z', '2026-07-15T12:00:00Z']) {
      const check = vm.runInContext(`(() => {
        const d = new Date(${JSON.stringify(iso)});
        const off = d.getTimezoneOffset();
        const s = d.toString();
        const m = /\\bGMT([+-])(\\d{2})([0-5]\\d)\\b/.exec(s);
        const signed = m ? (m[1] === '-' ? -1 : 1) * (Number(m[2]) * 60 + Number(m[3])) : null;
        return { off, s, signed, dateStr: d.toDateString(), timeStr: d.toTimeString(), inv: new Date(NaN).toString() };
      })()`, context);
      assert.equal(check.signed, -check.off || 0, `${tz} ${iso}: ${check.s} vs ${check.off}`);
      assert.equal(check.inv, 'Invalid Date');
      assert.ok(check.s.startsWith(check.dateStr));
      assert.ok(check.s.endsWith(check.timeStr));
    }
  }
});
