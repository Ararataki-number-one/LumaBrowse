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
                else if (key === 'formFactors' && hints.formFactors) result[key] = win.Array.from(hints.formFactors);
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
        for (const key of [
            'DateTimeFormat', 'NumberFormat', 'Collator', 'RelativeTimeFormat',
            'PluralRules', 'ListFormat', 'Segmenter', 'DisplayNames',
        ]) {
            const ctor = win.Intl[key];
            if (typeof ctor !== 'function') continue;
            // DisplayNames requires a type even when reading the default locale.
            const probeOptions = key === 'DisplayNames' ? { type: 'language' } : undefined;
            const changeLocale = locale && new ctor(undefined, probeOptions).resolvedOptions().locale !== locale;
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
            let clock;
            try {
                clock = new dtf('en-US-u-ca-gregory-nu-latn', {
                    timeZone: zone, hourCycle: 'h23', year: 'numeric',
                    month: 'numeric', day: 'numeric', hour: 'numeric', minute: 'numeric', era: 'short',
                });
            } catch {}
            const offsets = new dtf('en-US', { timeZone: zone, timeZoneName: 'shortOffset' });
            const longNames = new dtf('en-US', { timeZone: zone, timeZoneName: 'long' });
            const timeOf = win.Date.prototype.getTime;
            const utcString = win.Date.prototype.toUTCString;
            const originalOffset = win.Date.prototype.getTimezoneOffset;
            function offsetAt(dateObj, time) {
                if (!Number.isFinite(time)) return NaN;
                if (clock) {
                    const parts = {};
                    for (const part of clock.formatToParts(time)) parts[part.type] = part.value;
                    const local = new win.Date(0);
                    const yr = parts.era === 'BC' ? 1 - Number(parts.year) : Number(parts.year);
                    local.setUTCFullYear(yr, Number(parts.month) - 1, Number(parts.day));
                    local.setUTCHours(Number(parts.hour), Number(parts.minute));
                    return (Math.floor(time / 60000) - local.getTime() / 60000) || 0;
                }
                const name = offsets.formatToParts(dateObj).find(p => p.type === 'timeZoneName')?.value;
                if (name === 'GMT' || name === 'UTC') return 0;
                const m = name?.match(/^GMT([+-])(\d{1,2})(?::?(\d{2}))?$/);
                return m ? (m[1] === '+' ? -1 : 1) * (Number(m[2]) * 60 + Number(m[3] || 0)) : originalOffset.call(dateObj);
            }
            defineMethod(win.Date.prototype, 'getTimezoneOffset', function () {
                return offsetAt(this, timeOf.call(this));
            });
            for (const key of ['FullYear', 'Month', 'Date', 'Day', 'Hours', 'Minutes', 'Seconds']) {
                const readUTC = win.Date.prototype['getUTC' + key];
                defineMethod(win.Date.prototype, 'get' + key, function () {
                    const time = timeOf.call(this);
                    if (!Number.isFinite(time)) return NaN;
                    return readUTC.call(new win.Date(time - offsetAt(this, time) * 60000));
                });
            }
            const two = n => String(n).padStart(2, '0');
            for (const key of ['toString', 'toDateString', 'toTimeString']) {
                defineMethod(win.Date.prototype, key, function () {
                    const time = timeOf.call(this);
                    if (!Number.isFinite(time)) return 'Invalid Date';
                    const offset = offsetAt(this, time);
                    const wallTime = new win.Date(time - offset * 60000);
                    const [weekday, day, month, year, hms] = utcString.call(wallTime).split(' ');
                    const dateStr = [weekday.slice(0, 3), month, day, year].join(' ');
                    const minutes = Math.abs(offset);
                    const gmt = (offset > 0 ? '-' : '+') + two(Math.floor(minutes / 60)) + two(minutes % 60);
                    const tzName = longNames.formatToParts(time).find(p => p.type === 'timeZoneName')?.value;
                    const timeStr = hms + ' GMT' + gmt + (tzName ? ' (' + tzName + ')' : '');
                    if (key === 'toDateString') return dateStr;
                    if (key === 'toTimeString') return timeStr;
                    return dateStr + ' ' + timeStr;
                });
            }
        }
        if (changeZone || (locale && new dtf().resolvedOptions().locale !== locale)) {
            for (const key of ['toLocaleString', 'toLocaleDateString', 'toLocaleTimeString']) {
                const orig = win.Date.prototype[key];
                defineMethod(win.Date.prototype, key, function (...args) {
                    const next = args.slice();
                    if (locale && next[0] === undefined) next[0] = locale;
                    if (changeZone && next[1] !== null) {
                        const options = next[1];
                        if (options === undefined) next[1] = { timeZone: zone };
                        else if (typeof options === 'object' || typeof options === 'function') {
                            next[1] = new win.Proxy({}, {
                                get(_, prop) {
                                    const value = Reflect.get(options, prop, options);
                                    return prop === 'timeZone' && value === undefined ? zone : value;
                                },
                            });
                        }
                    }
                    return Reflect.apply(orig, this, next);
                });
            }
        }
    }

    function installWebGL(win, proto, defineMethod) {
        const { getParameter, getSupportedExtensions, getExtension, getShaderPrecisionFormat } = proto;
        const mobile = policy.hints?.mobile ?? /Android|iPhone|iPad/i.test(policy.platform);
        const apple = /apple/i.test(policy.gpu.join(' '));
        // Conservative ceilings. Never advertise an allocation or a shader
        // feature the underlying context cannot actually provide.
        const size = mobile && !apple ? 8192 : 16384;
        const cube = mobile ? 8192 : size;
        const uniforms = mobile ? (apple ? 1024 : 256) : 4096;
        const hidden = mobile
            ? /^(?:webkit_)?(?:webgl_compressed_texture_(?:s3tc|s3tc_srgb)|ext_texture_compression_(?:bptc|rgtc))$/i
            : /^(?:webkit_)?webgl_compressed_texture_(?:etc\w*|astc|pvrtc|atc)$/i;
        const allowed = name => !hidden.test(name) && (apple || !/compressed_texture_pvrtc$/i.test(name));
        defineMethod(proto, 'getSupportedExtensions', function (...args) {
            const names = getSupportedExtensions.apply(this, args);
            return names === null ? null : names.filter(allowed);
        });
        defineMethod(proto, 'getExtension', function (...args) {
            if (args.length) {
                const name = String(args[0]);
                if (!allowed(name)) {
                    getSupportedExtensions?.call(this); // validate the native receiver
                    return null;
                }
                args[0] = name;
            }
            return getExtension.apply(this, args);
        });
        defineMethod(proto, 'getParameter', function (...args) {
            if (!args.length) return getParameter.call(this);
            const key = +args[0];
            const actual = getParameter.call(this, key);
            if (actual == null) return actual;
            switch (key) {
                case 0x1F00: case 0x9245: return policy.gpu[0];
                case 0x1F01: case 0x9246: return policy.gpu[1];
                case 0x0D33: case 0x84E8: return Math.min(actual, size);
                case 0x851C: return Math.min(actual, cube);
                case 0x0D3A: return actual.map(n => Math.min(n, size));
                case 0x8DFB: case 0x8DFD: return Math.min(actual, uniforms);
                // WebGL 2 expresses the same limits in scalar components.
                case 0x8B4A: case 0x8B49: return Math.min(actual, uniforms * 4);
                default: return actual;
            }
        });
        defineMethod(proto, 'getShaderPrecisionFormat', function (...args) {
            if (args.length < 2) return getShaderPrecisionFormat.apply(this, args);
            const shader = +args[0], type = +args[1];
            const format = getShaderPrecisionFormat.call(this, shader, type);
            if (!format || !win.Object.isExtensible(format)) return format;
            const integer = type >= 0x8DF3;
            const reduced = mobile && type !== 0x8DF2 && type !== 0x8DF5;
            const limits = integer ? (reduced ? [15, 14, 0] : [31, 30, 0])
                : (reduced ? [15, 15, 10] : [127, 127, 23]);
            for (const [index, key] of ['rangeMin', 'rangeMax', 'precision'].entries()) {
                if (format[key] > limits[index] && win.Object.getOwnPropertyDescriptor(format, key)?.configurable !== false)
                    win.Object.defineProperty(format, key, { value: limits[index], configurable: true });
            }
            return format;
        });
    }

    function installFonts(win, defineMethod) {
        if (!policy.fonts) return;
        // Snap once to a 1/128 px grid with a stable phase. Reinstalling a
        // document-start script in a blank child cannot accumulate drift.
        const phase = ((baseSeed >>> 0) / 4294967296 - 0.5) / 128;
        for (const context of [win.CanvasRenderingContext2D, win.OffscreenCanvasRenderingContext2D]) {
            const proto = context?.prototype;
            const measure = proto?.measureText;
            if (!measure) continue;
            defineMethod(proto, 'measureText', function (...args) {
                const metrics = measure.apply(this, args);
                const width = metrics.width;
                if (width >= 1 / 128 && Number.isFinite(width) && win.Object.isExtensible(metrics)
                    && win.Object.getOwnPropertyDescriptor(metrics, 'width')?.configurable !== false) {
                    win.Object.defineProperty(metrics, 'width', {
                        configurable: true, value: Math.round(width * 128) / 128 + phase,
                    });
                }
                return metrics;
            });
        }

        const set = win.document?.fonts || win.fonts;
        const proto = win.FontFaceSet?.prototype || set;
        const check = proto?.check;
        if (!check) return;
        const normalize = s => s.trim().replace(/^["']|["']$/g, '').toLowerCase();
        const allowed = new Set([...policy.fonts.map(normalize),
            'serif', 'sans-serif', 'monospace', 'system-ui', 'cursive', 'fantasy', 'emoji', 'math',
            'ui-serif', 'ui-sans-serif', 'ui-monospace', 'ui-rounded', 'fangsong']);
        const style = win.document?.createElementNS?.('http://www.w3.org/1999/xhtml', 'span').style;
        defineMethod(proto, 'check', function (font, ...args) {
            // Consume native parsing, unicode-range and loading state first.
            if (!check.call(this, font, ...args)) return false;
            if (typeof font !== 'string') return true;
            let families;
            if (style) {
                style.font = '';
                style.font = font;
                families = style.fontFamily;
            } else {
                families = font.match(/(?:^|\s)(?:[\d.]+(?:px|pt|em|rem|%|pc|in|cm|mm)|medium|small|large)(?:\s*\/\s*\S+)?\s+(.+)$/i)?.[1];
            }
            if (!families) return true;
            const names = (families.match(/(?:"[^"]*"|'[^']*'|[^,'"]+)+/g) || [])
                .map(normalize);
            if (names.every(name => allowed.has(name))) return true;
            // Only walk the current set on a miss. Added, removed and loading
            // @font-face rules must stay under the browser's control.
            if (this[Symbol.iterator]) {
                for (const face of this) {
                    // A registered primary face also works with local fallbacks
                    // outside the profile (for example a site font plus Arial).
                    if (names[0] === normalize(face.family)) return true;
                }
            }
            return false;
        });
    }

    function installGraphics(win, defineGetter, defineMethod) {
        // OffscreenCanvas returns the same WebGL interfaces in both kinds of realm.
        for (const GL of [win.WebGLRenderingContext, win.WebGL2RenderingContext]) {
            if (!GL) continue;
            const { getParameter, readPixels } = GL.prototype;
            if (policy.gpu) installWebGL(win, GL.prototype, defineMethod);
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
        if (policy.gpu) {
            const ident = gpuIdentity(policy.gpu);
            if (win.GPUAdapterInfo) {
                for (const [key, value] of Object.entries(ident))
                    defineGetter(win.GPUAdapterInfo.prototype, key, () => value);
            }
            if (win.GPUAdapter?.prototype?.requestAdapterInfo) {
                const reqInfo = win.GPUAdapter.prototype.requestAdapterInfo;
                defineMethod(win.GPUAdapter.prototype, 'requestAdapterInfo', function (...args) {
                    return reqInfo.apply(this, args).then(info =>
                        info && typeof info === 'object' ? win.Object.assign(win.Object.create(win.Object.getPrototypeOf(info)), info, ident) : ident
                    );
                });
            }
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
        installFonts(win, defineMethod);
        protectCanvas(win, defineMethod);
    }
