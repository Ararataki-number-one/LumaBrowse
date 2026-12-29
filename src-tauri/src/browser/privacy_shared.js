    function gpuIdentity(gpu) {
        const rawVendor = String(gpu[0] || '');
        const rawRenderer = String(gpu[1] || '');
        const lower = (rawVendor + ' ' + rawRenderer).toLowerCase();
        let vendor = 'unknown', architecture = '';
        if (lower.includes('nvidia')) { vendor = 'nvidia'; architecture = lower.includes('rtx 40') ? 'ada' : lower.includes('gtx 16') ? 'turing' : 'ampere'; }
        else if (lower.includes('apple')) { vendor = 'apple'; architecture = 'metal-3'; }
        else if (lower.includes('intel')) { vendor = 'intel'; architecture = 'gen-12lp'; }
        else if (lower.includes('amd') || lower.includes('radeon')) { vendor = 'amd'; architecture = 'rdna-2'; }
        else if (lower.includes('qualcomm') || lower.includes('adreno')) { vendor = 'qualcomm'; architecture = 'adreno'; }
        else if (lower.includes('arm') || lower.includes('mali')) { vendor = 'arm'; architecture = 'valhall'; }
        return Object.freeze({ vendor, architecture, device: rawRenderer.slice(0, 80), description: rawRenderer });
    }

    // Use the realm's existing descriptors and built-ins. Keep Function.prototype
    // untouched and let the original Web IDL getters validate their receiver.
    function bindings(win) {
        function defineMethod(proto, key, fn) {
            if (!proto) return;
            const d = win.Object.getOwnPropertyDescriptor(proto, key);
            if (typeof d?.value !== 'function' || (!d.writable && !d.configurable)) return;
            const value = new win.Proxy(d.value, {
                apply: (_, receiver, args) => Reflect.apply(fn, receiver, args),
            });
            win.Object.defineProperty(proto, key, { ...d, value });
        }
        function defineGetter(proto, key, map) {
            if (!proto) return;
            const d = win.Object.getOwnPropertyDescriptor(proto, key);
            if (d && (!d.configurable || !d.get)) return;
            const get = d ? new win.Proxy(d.get, {
                apply: (original, receiver, args) => map.call(receiver, Reflect.apply(original, receiver, args)),
            }) : map;
            win.Object.defineProperty(proto, key, { configurable: true, enumerable: true, ...d, get });
        }
        return { defineMethod, defineGetter };
    }

    function installHints(win, proto, defineGetter, defineMethod) {
        const hints = policy.hints;
        if (!hints || !proto || win.isSecureContext === false) return;
        const cloneBrands = list => win.Array.from(list, row => win.Object.assign(new win.Object(), row));
        const brands = win.Object.freeze(cloneBrands(hints.brands));
        const low = () => win.Object.assign(new win.Object(), {
            brands: cloneBrands(hints.brands), mobile: hints.mobile, platform: hints.platform,
        });
        const align = (result, keys) => {
            for (const key of keys) {
                if (key === 'uaFullVersion') result[key] = hints.fullVersion;
                else if (key === 'fullVersionList') result[key] = cloneBrands(hints.fullVersionList);
                else if (key === 'brands') result[key] = cloneBrands(hints.brands);
                else if (Object.hasOwn(hints, key) && key !== 'fullVersion') result[key] = hints[key];
            }
            return result;
        };
        const data = win.NavigatorUAData?.prototype;
        if (data && win.navigator.userAgentData) {
            defineGetter(data, 'brands', () => brands);
            defineGetter(data, 'mobile', () => hints.mobile);
            defineGetter(data, 'platform', () => hints.platform);
            const { toJSON, getHighEntropyValues } = data;
            defineMethod(data, 'toJSON', function () {
                return win.Object.assign(toJSON.call(this), low());
            });
            defineMethod(data, 'getHighEntropyValues', function (...args) {
                // Retain UA-CH permissions policy, argument conversion and promise errors.
                return getHighEntropyValues.apply(this, args).then(result => align(result, Object.keys(result)));
            });
        } else {
            const fallback = {
                ...low(), brands, toJSON: low,
                async getHighEntropyValues(keys) { return align(low(), keys); },
            };
            defineGetter(proto, 'userAgentData', () => fallback);
        }
    }

    function installIntl(win, defineMethod) {
        const locale = policy.languages?.[0];
        const zone = policy.timezone;
        const dtf = win.Intl?.DateTimeFormat;
        if (!dtf) return;
        const changeZone = zone && new dtf().resolvedOptions().timeZone !== zone;
        for (const key of ['DateTimeFormat', 'NumberFormat', 'Collator']) {
            const ctor = win.Intl[key];
            if (!ctor) continue;
            const changeLocale = locale && new ctor().resolvedOptions().locale !== locale;
            const setZone = key === 'DateTimeFormat' && changeZone;
            if (!changeLocale && !setZone) continue;
            function defaults(args) {
                if (changeLocale && args[0] === undefined) args[0] = locale;
                if (setZone && args[1] !== null) {
                    const options = args[1];
                    if (options === undefined) args[1] = { timeZone: zone };
                    else if (typeof options === 'object' || typeof options === 'function') {
                        // Do not mutate the caller's options or enumerate unrelated properties.
                        args[1] = new win.Proxy({}, {
                            get(_, key) {
                                const value = Reflect.get(options, key, options);
                                return key === 'timeZone' && value === undefined ? zone : value;
                            },
                        });
                    }
                }
                return args;
            }
            const wrapped = new win.Proxy(ctor, {
                apply: (target, receiver, args) => Reflect.apply(target, receiver, defaults(args)),
                construct: (target, args, next) => Reflect.construct(target, defaults(args), next),
            });
            win.Intl[key] = wrapped;
            ctor.prototype.constructor = wrapped;
        }
        if (changeZone) {
            const offsets = new dtf('en-US', { timeZone: zone, timeZoneName: 'shortOffset' });
            const original = win.Date.prototype.getTimezoneOffset;
            defineMethod(win.Date.prototype, 'getTimezoneOffset', function () {
                const native = original.call(this);
                if (!Number.isFinite(native)) return native;
                const name = offsets.formatToParts(this).find(p => p.type === 'timeZoneName')?.value;
                if (name === 'GMT' || name === 'UTC') return 0;
                const m = name?.match(/^GMT([+-])(\d{1,2})(?::?(\d{2}))?$/);
                return m ? (m[1] === '+' ? -1 : 1) * (Number(m[2]) * 60 + Number(m[3] || 0)) : native;
            });
        }
    }

    function installGraphics(win, defineGetter, defineMethod) {
        // OffscreenCanvas returns the same WebGL interfaces in both kinds of realm.
        for (const GL of [win.WebGLRenderingContext, win.WebGL2RenderingContext]) {
            if (!GL) continue;
            const { getParameter, readPixels } = GL.prototype;
            if (policy.gpu) {
                defineMethod(GL.prototype, 'getParameter', function (...args) {
                    if (!args.length) return getParameter.call(this);
                    const key = +args[0];
                    const actual = getParameter.call(this, key);
                    if (actual == null) return actual; // lost context or extension not enabled
                    switch (key) {
                        case 0x1F00: case 0x9245: return policy.gpu[0];
                        case 0x1F01: case 0x9246: return policy.gpu[1];
                        default: return actual;
                    }
                });
            }
            if (policy.glNoise) {
                defineMethod(GL.prototype, 'readPixels', function (...args) {
                    readPixels.apply(this, args);
                    const [, , w, h, format, type, data, offset = 0] = args;
                    if (!(data instanceof win.Uint8Array) || type !== this.UNSIGNED_BYTE ||
                        (format !== this.RGBA && format !== this.RGB) || !(w > 0 && h > 0)) return;
                    const channels = format === this.RGBA ? 4 : 3;
                    const pack = key => key ? getParameter.call(this, key) : 0;
                    const alignment = pack(this.PACK_ALIGNMENT);
                    const stride = Math.ceil((pack(this.PACK_ROW_LENGTH) || w) * channels / alignment) * alignment;
                    const start = Number(offset) + pack(this.PACK_SKIP_ROWS) * stride + pack(this.PACK_SKIP_PIXELS) * channels;
                    if (start >= 0 && start + (h - 1) * stride + w * channels <= data.length)
                        pixels(data, start, h, w, stride, channels);
                });
            }
        }
        // Keep the native adapter, its methods and the other GPUAdapterInfo fields.
        if (policy.gpu && win.GPUAdapterInfo) {
            for (const [key, value] of Object.entries(gpuIdentity(policy.gpu)))
                defineGetter(win.GPUAdapterInfo.prototype, key, () => value);
        }
    }

    function installShared(win) {
        const { defineGetter, defineMethod } = bindings(win);
        const proto = (win.Navigator || win.WorkerNavigator)?.prototype;
        defineGetter(proto, 'platform', () => policy.platform);
        if (policy.ua) defineGetter(proto, 'userAgent', () => policy.ua);
        if (policy.languages?.length) {
            const langs = win.Object.freeze(win.Array.from(policy.languages));
            defineGetter(proto, 'language', () => langs[0]);
            defineGetter(proto, 'languages', () => langs);
        }
        if (policy.cores) defineGetter(proto, 'hardwareConcurrency', () => policy.cores);
        if (policy.memory && win.isSecureContext !== false)
            defineGetter(proto, 'deviceMemory', () => policy.memory);
        installHints(win, proto, defineGetter, defineMethod);
        installIntl(win, defineMethod);
        installGraphics(win, defineGetter, defineMethod);
        protectCanvas(win, defineMethod);
    }
