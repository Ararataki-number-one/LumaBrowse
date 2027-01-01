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

// Exercise the actual document and worker installers with independent realm
// prototypes. The blank child is installed only by its parent's iframe getter.
function profileRealm(os, mode = 'window', overrides = {}) {
  const mobile = os === 'Android' || os === 'iOS';
  const policy = {
    seed: '18446744073709551615', platform: os, languages: ['en-US', 'en'],
    hints: { platform: os, mobile, brands: [] }, touchPoints: mobile ? 5 : 0,
    gpu: os === 'Android' ? ['ARM', 'Mali'] : os === 'macOS' || os === 'iOS'
      ? ['Apple', 'Apple GPU'] : ['Intel', 'Intel Iris'],
    fonts: [mobile ? 'Roboto' : 'Menlo'], media: 'noise', voices: true,
    devices: { audioinput: 1, videoinput: 1, audiooutput: 1 }, ...overrides,
  };
  const realm = vm.createContext({ policy });
  vm.runInContext(`
    globalThis.window = globalThis.self = globalThis;
    globalThis.Navigator = class {};
    globalThis.navigator = new Navigator();
    globalThis.HTMLIFrameElement = class {
      get contentWindow() { return this.child; }
      get contentDocument() { return this.child.document; }
    };
    globalThis.MediaDeviceInfo = class {};
    globalThis.MediaDevices = class {
      enumerateDevices() {
        if (!(this instanceof MediaDevices)) throw TypeError();
        return this.failed ? Promise.reject(Error('insecure')) : Promise.resolve(this.actual);
      }
    };
    navigator.mediaDevices = new MediaDevices();
    navigator.mediaDevices.actual = [{kind: 'audioinput', label: '', deviceId: 'host'}];
    navigator.permissions = { query: async ({name}) => ({state: navigator.grant === name ? 'granted' : 'prompt'}) };
    globalThis.SpeechSynthesisVoice = class {};
    globalThis.SpeechSynthesis = class {
      getVoices() { return this.host; }
    };
    globalThis.speechSynthesis = new SpeechSynthesis();
    speechSynthesis.host = [{name: 'Microsoft Xiaoxiao', lang: 'zh-CN'}, {name: 'Microsoft David', lang: 'en-US'}];
    globalThis.SpeechSynthesisUtterance = class {
      get voice() { return this.applied; }
      set voice(v) {
        if (v && !speechSynthesis.host.includes(v)) throw TypeError('native voice required');
        this.applied = v;
      }
    };
    globalThis.FontFaceSet = class extends Set {
      check(font) {
        if (font === 'invalid') throw SyntaxError();
        return !this.loading;
      }
    };
    globalThis.fonts = new FontFaceSet();
    globalThis.document = { fonts, defaultView: globalThis };
    globalThis.TextMetrics = class {
      constructor(text) {
        this.width = text ? 12.345 : 0;
        this.actualBoundingBoxRight = 12;
        this.fontBoundingBoxAscent = 9;
      }
    };
    for (const type of ['CanvasRenderingContext2D', 'OffscreenCanvasRenderingContext2D'])
      globalThis[type] = class { measureText(text) { return new TextMetrics(text); } };
    globalThis.WebGLShaderPrecisionFormat = class {
      constructor() { Object.assign(this, {rangeMin: 127, rangeMax: 127, precision: 23}); }
    };
    for (const type of ['WebGLRenderingContext', 'WebGL2RenderingContext']) {
      globalThis[type] = class {
        getParameter(key) {
          if (this.lost) return null;
          if (key === 0x0D3A) return new Int32Array([32768, 32768]);
          return this.limit ?? 32768;
        }
        getSupportedExtensions() {
          return this.lost ? null : ['WEBGL_compressed_texture_etc', 'WEBGL_compressed_texture_etc1',
            'WEBGL_compressed_texture_astc', 'WEBGL_compressed_texture_s3tc', 'EXT_color_buffer_float'];
        }
        getExtension(name) { return this.lost ? null : {name}; }
        getShaderPrecisionFormat() { return this.lost ? null : new WebGLShaderPrecisionFormat(); }
      };
    }
  `, realm);
  if (mode === 'worker') vm.runInContext(`
    globalThis.WorkerNavigator = Navigator;
    delete globalThis.Navigator;
    delete globalThis.window;
    delete globalThis.document;
  `, realm);
  const install = () => vm.runInContext(`((policy) => {
    'use strict';
    ${browserScript('content_privacy.js')}
    ${browserScript('privacy_shared.js')}
    ${mode === 'worker' ? 'installShared(self);' : browserScript('privacy.js')}
  })(policy)`, realm);
  if (mode !== 'child') install();
  return { win: vm.runInContext('globalThis', realm), install };
}

function realms(os) {
  const { win } = profileRealm(os);
  const frame = new win.HTMLIFrameElement();
  frame.child = profileRealm(os, 'child').win;
  assert.equal(frame.contentWindow.document, frame.contentDocument);
  return [win, frame.contentWindow, profileRealm(os, 'worker').win];
}

test('desktop and mobile GL ceilings, extensions and precision match in every realm', () => {
  for (const [os, size, cube, uniform, medium] of [
    ['macOS', 16384, 16384, 4096, 23], ['Linux', 16384, 16384, 4096, 23],
    ['Android', 8192, 8192, 256, 10], ['iOS', 16384, 8192, 1024, 10],
  ]) {
    for (const win of realms(os)) {
      for (const type of ['WebGLRenderingContext', 'WebGL2RenderingContext']) {
        const gl = new win[type]();
        const mobile = medium === 10;
        assert.deepEqual([0x0D33, 0x84E8, 0x851C, 0x8DFB, 0x8DFD].map(k => gl.getParameter(k)),
          [size, size, cube, uniform, uniform]);
        const dims = gl.getParameter(0x0D3A);
        assert.ok(dims instanceof win.Int32Array);
        assert.deepEqual([...dims], [size, size]);
        dims[0] = 1;
        assert.equal(gl.getParameter(0x0D3A)[0], size);
        const names = gl.getSupportedExtensions();
        assert.ok(names.includes('EXT_color_buffer_float'));
        for (const suffix of ['etc', 'etc1', 'astc', 's3tc']) {
          const name = 'WEBGL_compressed_texture_' + suffix;
          assert.equal(names.includes(name), suffix === 's3tc' ? !mobile : mobile);
          assert.equal(Boolean(gl.getExtension(name.toUpperCase())), names.includes(name));
        }
        const fmt = gl.getShaderPrecisionFormat(0x8B30, 0x8DF1);
        assert.ok(fmt instanceof win.WebGLShaderPrecisionFormat);
        assert.equal(fmt.precision, medium);
        assert.equal(gl.getShaderPrecisionFormat(0x8B31, 0x8DF2).precision, 23);
        gl.limit = 2048;
        assert.equal(gl.getParameter(0x0D33), 2048);
        gl.lost = true;
        assert.equal(gl.getParameter(0x0D33), null);
        assert.equal(gl.getSupportedExtensions(), null);
        assert.equal(gl.getShaderPrecisionFormat(0x8B30, 0x8DF1), null);
      }
    }
  }
});

test('media noise is stable until grant, preserves native objects and propagates denial', async () => {
  for (const os of ['Linux', 'Android']) {
    const [win, child] = realms(os);
    const devices = win.navigator.mediaDevices;
    const list = await devices.enumerateDevices();
    assert.deepEqual(Array.from(list, d => d.kind), ['audioinput', 'videoinput', 'audiooutput']);
    for (const d of list) {
      assert.ok(d instanceof win.MediaDeviceInfo);
      assert.equal(d.label, '');
      assert.match(d.deviceId, /^[a-f0-9]{64}$/);
      assert.equal(d.toJSON().deviceId, d.deviceId);
    }
    assert.equal(new Set(list.map(d => d.deviceId)).size, 3);
    assert.equal(list[0].groupId === list[2].groupId, os === 'Android');
    assert.equal(JSON.stringify(list), JSON.stringify(await child.navigator.mediaDevices.enumerateDevices()));
    assert.equal(JSON.stringify(list), JSON.stringify(await devices.enumerateDevices()));
    win.navigator.grant = 'camera';
    assert.equal(await devices.enumerateDevices(), devices.actual);
    win.navigator.grant = null;
    devices.actual[0].label = 'Granted mic';
    assert.equal(await devices.enumerateDevices(), devices.actual);
    devices.failed = true;
    await assert.rejects(devices.enumerateDevices(), /insecure/);
  }
  const { win } = profileRealm('Android', 'window', {
    devices: { audioinput: 0, videoinput: 2, audiooutput: 0 }, seed: '5',
  });
  const list = await win.navigator.mediaDevices.enumerateDevices();
  assert.deepEqual(Array.from(list, d => d.kind), ['videoinput', 'videoinput']);
  const blocked = profileRealm('Linux', 'window', { media: 'block' }).win;
  assert.equal((await blocked.navigator.mediaDevices.enumerateDevices()).length, 0);
});

test('speech aliases match the profile locale and remain assignable to native utterances', () => {
  for (const [os, name] of [['macOS', 'Samantha'], ['Linux', 'eSpeak en-US'], ['Android', 'Google en-US']]) {
    const [win, child] = realms(os);
    for (const w of [win, child]) {
      const synth = w.speechSynthesis;
      const [voice] = synth.getVoices();
      assert.equal(voice, synth.getVoices()[0]);
      assert.equal(voice.lang, 'en-US');
      assert.equal(voice.name, name);
      assert.ok(voice.default && voice instanceof w.SpeechSynthesisVoice);
      const utterance = new w.SpeechSynthesisUtterance();
      utterance.voice = voice;
      assert.equal(utterance.applied, synth.host[1]);
      assert.equal(utterance.voice, voice);
      utterance.voice = null;
      assert.equal(utterance.voice, null);
      synth.host = [];
      utterance.voice = synth.getVoices()[0];
      assert.equal(utterance.applied, null);
      assert.equal(utterance.lang, 'en-US');
    }
  }
});

test('font policy follows dynamic webfonts and stabilizes subpixel metrics without touching bounds', () => {
  for (const os of ['macOS', 'Android']) {
    const widths = [];
    for (const win of realms(os)) {
      const fonts = win.fonts;
      assert.equal(fonts.check('12px Segoe UI'), false);
      assert.equal(fonts.check(os === 'Android' ? '12px Roboto' : '12px Menlo'), true);
      const webfont = { family: 'Site, Regular' };
      const css = 'italic 12px "Site, Regular", sans-serif';
      assert.equal(fonts.check(css), false);
      fonts.add(webfont);
      assert.equal(fonts.check(css), true);
      assert.equal(fonts.check('12px "Site, Regular", Arial, serif'), true);
      fonts.loading = true;
      assert.equal(fonts.check(css), false);
      fonts.loading = false;
      fonts.delete(webfont);
      assert.equal(fonts.check(css), false);
      assert.throws(() => fonts.check('invalid'), { name: 'SyntaxError' });
      for (const type of ['CanvasRenderingContext2D', 'OffscreenCanvasRenderingContext2D']) {
        const ctx = new win[type]();
        const m = ctx.measureText('hello');
        assert.ok(m instanceof win.TextMetrics);
        assert.ok(Math.abs(m.width - 12.345) < 1 / 128);
        assert.equal(m.actualBoundingBoxRight, 12);
        assert.equal(m.fontBoundingBoxAscent, 9);
        assert.equal(ctx.measureText('').width, 0);
        assert.equal(ctx.measureText('hello').width, m.width);
        widths.push(m.width);
      }
    }
    assert.equal(new Set(widths).size, 1);
    const other = profileRealm(os, 'window', { seed: '1' });
    const measure = () => new other.win.CanvasRenderingContext2D().measureText('hello').width;
    const before = measure();
    assert.notEqual(before, widths[0]);
    other.install();
    assert.equal(measure(), before);
  }
});

test('real profile settings leave the native APIs intact', async () => {
  const { win } = profileRealm('Linux', 'window', { gpu: null, fonts: null, media: 'real', voices: false });
  assert.equal(win.speechSynthesis.getVoices(), win.speechSynthesis.host);
  assert.equal(await win.navigator.mediaDevices.enumerateDevices(), win.navigator.mediaDevices.actual);
  assert.equal(new win.WebGLRenderingContext().getParameter(0x0D33), 32768);
  assert.equal(new win.CanvasRenderingContext2D().measureText('hello').width, 12.345);
});

test('live audit distinguishes GPU drift from a document-only WebDriver signal', async () => {
  const run = (frameLimit, workerLimit) => {
    const nav = { userAgent: 'Example', languages: ['en-US'], platform: 'Device' };
    const canvas = limit => ({
      getContext: () => ({
        MAX_TEXTURE_SIZE: 1,
        getExtension: name => name === 'WEBGL_debug_renderer_info'
          ? { UNMASKED_VENDOR_WEBGL: 2, UNMASKED_RENDERER_WEBGL: 3 } : null,
        getParameter: key => ({1: limit, 2: 'Vendor', 3: 'Renderer'})[key] ?? null,
        getSupportedExtensions: () => [],
        getShaderPrecisionFormat: () => null,
      }),
    });
    const frame = {
      contentWindow: { navigator: { ...nav, webdriver: true }, Intl },
      contentDocument: { createElement: () => canvas(frameLimit) }, remove() {},
    };
    return sample({
      navigator: { ...nav, webdriver: true },
      document: {
        createElement: tag => tag === 'iframe' ? frame : canvas(8192),
        documentElement: { appendChild() {} },
      },
      Blob: class { constructor(parts) { this.script = parts.join(''); } },
      URL: { createObjectURL: blob => blob.script, revokeObjectURL() {} },
      Worker: class {
        constructor(script) {
          queueMicrotask(() => vm.runInNewContext(script, {
            navigator: nav, OffscreenCanvas: class { constructor() { return canvas(workerLimit); } },
            postMessage: data => this.onmessage({ data }),
          }));
        }
        terminate() {}
      },
    });
  };
  const consistent = await run(8192, 8192);
  assert.equal(consistent.webdriver, true);
  assert.equal(consistent.workerConsistent, true);
  assert.equal(consistent.iframeConsistent, true);
  const changed = await run(16384, 4096);
  assert.equal(changed.workerConsistent, false);
  assert.equal(changed.iframeConsistent, false);
});
