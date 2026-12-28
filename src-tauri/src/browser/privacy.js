((policy) => {
    'use strict';
    const patchedWindows = new WeakSet();

    // Mix all decimal digits, including the high bits of imported u64 seeds.
    let baseSeed = 2166136261;
    for (const digit of policy.seed) baseSeed = Math.imul(baseSeed ^ digit.charCodeAt(0), 16777619);

    function mulberry32(state) {
        return () => {
            state = (state + 0x6D2B79F5) | 0;
            let t = Math.imul(state ^ (state >>> 15), 1 | state);
            t ^= t + Math.imul(t ^ (t >>> 7), 61 | t);
            return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
        };
    }

    function coordHash(s, x, y) {
        let h = (s ^ Math.imul(x + 1, 374761393) ^ Math.imul(y + 1, 668265263)) | 0;
        h = Math.imul(h ^ (h >>> 13), 1274126177);
        return (h ^ (h >>> 16)) >>> 0;
    }

    // Sparse deterministic perturbation: skips pure transparent, pure black, and pure white pixels
    // so blank/solid-B&W anti-noise canaries stay clean while colored/rendered images vary by seed.
    function pixels(bytes, start, rows, width, stride, channels) {
        let touched = 0;
        let firstEligible = -1;
        for (let y = 0; y < rows; y++) {
            const base = start + y * stride;
            for (let x = 0; x < width; x++) {
                const i = base + x * channels;
                const r = bytes[i], g = bytes[i + 1], b = bytes[i + 2];
                const a = channels === 4 ? bytes[i + 3] : 255;
                if (a === 0) continue;
                if ((r === 0 && g === 0 && b === 0) || (r === 255 && g === 255 && b === 255)) continue;
                if (firstEligible < 0) firstEligible = i;
                const h = coordHash(baseSeed, x, y);
                if ((h & 7) === 0) {
                    const ch = h % 3;
                    const delta = (h & 8) ? 1 : -1;
                    bytes[i + ch] = Math.min(254, Math.max(1, bytes[i + ch] + delta));
                    touched++;
                }
            }
        }
        if (touched === 0 && firstEligible >= 0) {
            const ch = (baseSeed >>> 0) % 3;
            const delta = (baseSeed & 1) ? 1 : -1;
            bytes[firstEligible + ch] = Math.min(254, Math.max(1, bytes[firstEligible + ch] + delta));
        }
    }

    function gpuIdentity(gpu) {
        const rawVendor = String(gpu[0] || '');
        const rawRenderer = String(gpu[1] || '');
        const lower = (rawVendor + ' ' + rawRenderer).toLowerCase();
        let vendor = 'unknown', architecture = '';
        if (lower.includes('nvidia')) { vendor = 'nvidia'; architecture = 'ampere'; }
        else if (lower.includes('apple')) { vendor = 'apple'; architecture = 'metal-3'; }
        else if (lower.includes('intel')) { vendor = 'intel'; architecture = 'gen-12lp'; }
        else if (lower.includes('amd') || lower.includes('radeon')) { vendor = 'amd'; architecture = 'rdna-2'; }
        else if (lower.includes('qualcomm') || lower.includes('adreno')) { vendor = 'qualcomm'; architecture = 'adreno'; }
        else if (lower.includes('arm') || lower.includes('mali')) { vendor = 'arm'; architecture = 'valhall'; }
        return Object.freeze({ vendor, architecture, device: rawRenderer.slice(0, 80), description: rawRenderer });
    }

    function buildWorkerPrelude() {
        const p = JSON.stringify({
            platform: policy.platform,
            languages: policy.languages,
            cores: policy.cores,
            memory: policy.memory,
            hints: policy.hints,
            seed: baseSeed,
            canvas: policy.canvas,
            gpu: policy.gpu,
        });
        return `((p)=>{try{
const wm=new WeakMap(),oTS=Function.prototype.toString;
const mn=(fn,n)=>{try{Object.defineProperty(fn,'name',{value:n,configurable:true});}catch{}wm.set(fn,'function '+n+'() { [native code] }');return fn;};
const ts=mn(function toString(){return wm.has(this)?wm.get(this):oTS.call(this);},'toString');
Object.defineProperty(Function.prototype,'toString',{value:ts,writable:true,configurable:true});
const gp=(proto,k,fn)=>{if(!proto)return;const g=mn(fn,'get '+k);Object.defineProperty(proto,k,{get:g,enumerable:true,configurable:true});};
const np=self.WorkerNavigator&&self.WorkerNavigator.prototype;
if(np){
gp(np,'platform',()=>p.platform);
gp(np,'webdriver',()=>false);
if(p.languages){const ls=Object.freeze(p.languages.slice());gp(np,'language',()=>ls[0]);gp(np,'languages',()=>ls);}
if(p.cores)gp(np,'hardwareConcurrency',()=>p.cores);
if(p.memory)gp(np,'deviceMemory',()=>p.memory);
if(!self.navigator.userAgentData?.brands?.length&&p.hints){
const h=p.hints,base=()=>({brands:h.brands,mobile:h.mobile,platform:h.platform});
const uad={...base(),toJSON:mn(base,'toJSON'),getHighEntropyValues:mn(async function getHighEntropyValues(keys){
const r=base();for(const k of keys){if(k==='uaFullVersion')r[k]=h.fullVersion;else if(Object.hasOwn(h,k))r[k]=h[k];}return r;},'getHighEntropyValues')};
gp(np,'userAgentData',()=>uad);
}}
}catch{}})(${p});`;
    }

    function install(win) {
        if (!win || patchedWindows.has(win)) return;
        patchedWindows.add(win);

        const seed = baseSeed;
        const nativeStrings = new WeakMap();
        const origToString = win.Function.prototype.toString;
        const maskNative = (fn, name) => {
            if (typeof fn !== 'function') return fn;
            try {
                win.Object.defineProperty(fn, 'name', { value: name, configurable: true });
            } catch {}
            nativeStrings.set(fn, `function ${name}() { [native code] }`);
            return fn;
        };
        const maskedToString = maskNative(function toString() {
            return nativeStrings.has(this) ? nativeStrings.get(this) : origToString.call(this);
        }, 'toString');
        win.Object.defineProperty(win.Function.prototype, 'toString', {
            value: maskedToString,
            writable: true,
            configurable: true,
        });

        const defineGetter = (proto, key, fn) => {
            if (!proto) return;
            const getter = maskNative(fn, 'get ' + key);
            try {
                win.Object.defineProperty(proto, key, {
                    get: getter,
                    enumerable: true,
                    configurable: true,
                });
            } catch {}
        };
        const defineMethod = (proto, key, fn, name = key) => {
            if (!proto) return;
            const wrapped = maskNative(fn, name);
            try {
                win.Object.defineProperty(proto, key, {
                    value: wrapped,
                    writable: true,
                    enumerable: true,
                    configurable: true,
                });
            } catch {
                proto[key] = wrapped;
            }
            return wrapped;
        };
        const value = (object, key, data) =>
            win.Object.defineProperty(object, key, { value: data, configurable: true });
        const denied = () => {
            throw new win.DOMException('Blocked by profile', 'SecurityError');
        };

        // 1. Prototype-chain navigator & screen overrides (zero own-property pollution)
        const navProto = win.Navigator && win.Navigator.prototype;
        if (navProto) {
            defineGetter(navProto, 'platform', () => policy.platform);
            defineGetter(navProto, 'doNotTrack', () => policy.dnt);
            defineGetter(navProto, 'webdriver', () => false);
            if (policy.languages) {
                const frozenLangs = win.Object.freeze(policy.languages.slice());
                defineGetter(navProto, 'language', () => frozenLangs[0]);
                defineGetter(navProto, 'languages', () => frozenLangs);
            }
            if (policy.cores) defineGetter(navProto, 'hardwareConcurrency', () => policy.cores);
            if (policy.memory) defineGetter(navProto, 'deviceMemory', () => policy.memory);
            if (!win.navigator.userAgentData?.brands?.length) {
                const hints = policy.hints;
                const { brands, mobile, platform } = hints;
                const toJSON = maskNative(() => ({ brands, mobile, platform }), 'toJSON');
                const getHighEntropyValues = maskNative(async function getHighEntropyValues(keys) {
                    const result = toJSON();
                    for (const key of keys) {
                        if (key === 'uaFullVersion') result[key] = hints.fullVersion;
                        else if (Object.hasOwn(hints, key)) result[key] = hints[key];
                    }
                    return result;
                }, 'getHighEntropyValues');
                const uaData = { brands, mobile, platform, toJSON, getHighEntropyValues };
                defineGetter(navProto, 'userAgentData', () => uaData);
            }
        }
        if (policy.screen) {
            const { width, height, depth, dpr } = policy.screen;
            const scrProto = win.Screen && win.Screen.prototype;
            if (scrProto) {
                for (const [key, n] of Object.entries({
                    width, height, availWidth: width, availHeight: height, colorDepth: depth, pixelDepth: depth,
                })) defineGetter(scrProto, key, () => n);
            }
            defineGetter(win, 'devicePixelRatio', () => dpr);
        }

        // 1.5 Timezone alignment for engines without CDP Emulation.setTimezoneOverride (e.g. Servo Rust)
        if (policy.timezone && win.Intl?.DateTimeFormat?.prototype?.resolvedOptions) {
            try {
                const origResolved = win.Intl.DateTimeFormat.prototype.resolvedOptions;
                const currentTz = origResolved.call(new win.Intl.DateTimeFormat()).timeZone;
                if (currentTz !== policy.timezone) {
                    const targetTz = policy.timezone;
                    defineMethod(win.Intl.DateTimeFormat.prototype, 'resolvedOptions', function resolvedOptions() {
                        const res = origResolved.call(this);
                        if (res && res.timeZone === currentTz) res.timeZone = targetTz;
                        return res;
                    }, 'resolvedOptions');
                    if (win.Date?.prototype?.getTimezoneOffset) {
                        const origOffset = win.Date.prototype.getTimezoneOffset;
                        defineMethod(win.Date.prototype, 'getTimezoneOffset', function getTimezoneOffset() {
                            try {
                                const parts = new win.Intl.DateTimeFormat('en-US', {
                                    timeZone: targetTz,
                                    timeZoneName: 'shortOffset',
                                }).formatToParts(this);
                                const tzPart = parts.find(p => p.type === 'timeZoneName')?.value || '';
                                const m = tzPart.match(/GMT([+-])(\d{1,2})(?::?(\d{2}))?/);
                                if (m) {
                                    const sign = m[1] === '+' ? -1 : 1;
                                    const mins = Number(m[2]) * 60 + Number(m[3] || 0);
                                    return sign * mins;
                                }
                                if (tzPart === 'GMT' || tzPart === 'UTC') return 0;
                            } catch {}
                            return origOffset.call(this);
                        }, 'getTimezoneOffset');
                    }
                }
            } catch {}
        }

        // 2. Geolocation (native-masked)
        if (policy.denyLocation || policy.location) {
            const geo = win.Geolocation?.prototype || {};
            const watches = new Set();
            let serial = 0;
            function notify(success, error) {
                if (policy.denyLocation) {
                    if (typeof error === 'function') error({ code: 1, PERMISSION_DENIED: 1, message: 'Blocked by profile' });
                    return;
                }
                const coords = { ...policy.location, altitude: null, altitudeAccuracy: null, heading: null, speed: null };
                success({ coords, timestamp: Date.now() });
            }
            defineMethod(geo, 'getCurrentPosition', function getCurrentPosition(success, error) {
                queueMicrotask(() => notify(success, error));
            });
            defineMethod(geo, 'watchPosition', function watchPosition(success, error) {
                const id = ++serial;
                watches.add(id);
                queueMicrotask(() => { if (watches.has(id)) notify(success, error); });
                return id;
            });
            defineMethod(geo, 'clearWatch', function clearWatch(id) { watches.delete(id); });
            if (!win.navigator.geolocation && navProto) defineGetter(navProto, 'geolocation', () => geo);
        }

        // 3. Canvas 2D & OffscreenCanvas (pure-color-safe sparse deterministic perturbation)
        const canvas = win.HTMLCanvasElement?.prototype;
        const ctx = win.CanvasRenderingContext2D?.prototype;
        const getImageData = ctx?.getImageData;
        if (canvas && ctx) {
            if (policy.canvas === 'block') {
                defineMethod(canvas, 'toDataURL', denied);
                defineMethod(canvas, 'toBlob', denied);
                defineMethod(ctx, 'getImageData', denied);
                if (win.OffscreenCanvas) defineMethod(win.OffscreenCanvas.prototype, 'convertToBlob', denied);
                if (win.OffscreenCanvasRenderingContext2D)
                    defineMethod(win.OffscreenCanvasRenderingContext2D.prototype, 'getImageData', denied);
            } else if (policy.canvas === 'noise' || policy.glNoise) {
                const glCanvases = new WeakSet();
                const getContext = canvas.getContext;
                defineMethod(canvas, 'getContext', function getContextWrapped(...args) {
                    const result = getContext.apply(this, args);
                    if (result && /webgl/.test(args[0])) glCanvases.add(this);
                    return result;
                }, 'getContext');
                function perturb(image) {
                    if (image?.data instanceof Uint8ClampedArray)
                        pixels(image.data, 0, image.height, image.width, image.width * 4, 4);
                    return image;
                }
                if (policy.canvas === 'noise') {
                    defineMethod(ctx, 'getImageData', function getImageDataWrapped(...args) {
                        return perturb(getImageData.apply(this, args));
                    }, 'getImageData');
                    if (win.OffscreenCanvasRenderingContext2D?.prototype?.getImageData) {
                        const offGet = win.OffscreenCanvasRenderingContext2D.prototype.getImageData;
                        defineMethod(win.OffscreenCanvasRenderingContext2D.prototype, 'getImageData', function (...args) {
                            return perturb(offGet.apply(this, args));
                        }, 'getImageData');
                    }
                    if (win.OffscreenCanvas?.prototype?.convertToBlob) {
                        const offBlob = win.OffscreenCanvas.prototype.convertToBlob;
                        defineMethod(win.OffscreenCanvas.prototype, 'convertToBlob', function (...args) {
                            try {
                                const w = this.width, h = this.height;
                                if (w > 0 && h > 0) {
                                    const copy = new win.OffscreenCanvas(w, h);
                                    const t = copy.getContext('2d');
                                    if (t) {
                                        t.drawImage(this, 0, 0);
                                        t.putImageData(perturb(win.OffscreenCanvasRenderingContext2D.prototype.getImageData.call(t, 0, 0, w, h)), 0, 0);
                                        return offBlob.apply(copy, args);
                                    }
                                }
                            } catch {}
                            return offBlob.apply(this, args);
                        }, 'convertToBlob');
                    }
                }
                for (const method of ['toDataURL', 'toBlob']) {
                    const exportImage = canvas[method];
                    defineMethod(canvas, method, function (...args) {
                        const { width, height } = this;
                        const noise = glCanvases.has(this) ? policy.glNoise : policy.canvas === 'noise';
                        if (!noise || !width || !height) return exportImage.apply(this, args);
                        const copy = win.document.createElement('canvas');
                        copy.width = width;
                        copy.height = height;
                        const target = getContext.call(copy, '2d');
                        target.drawImage(this, 0, 0);
                        target.putImageData(perturb(getImageData.call(target, 0, 0, width, height)), 0, 0);
                        return exportImage.apply(copy, args);
                    }, method);
                }
            }
        }

        // 4. WebGL & WebGPU consistency
        for (const GL of [win.WebGLRenderingContext, win.WebGL2RenderingContext]) {
            if (!GL) continue;
            const { getParameter, readPixels } = GL.prototype;
            if (policy.gpu) {
                defineMethod(GL.prototype, 'getParameter', function getParameterWrapped(key) {
                    if (key === 37445 || key === 37446) return policy.gpu[key - 37445];
                    return getParameter.call(this, key);
                }, 'getParameter');
            }
            if (policy.glNoise) {
                defineMethod(GL.prototype, 'readPixels', function readPixelsWrapped(...args) {
                    readPixels.apply(this, args);
                    const [, , w, h, format, type, data, offset = 0] = args;
                    if (!(data instanceof Uint8Array) || type !== this.UNSIGNED_BYTE ||
                        (format !== this.RGBA && format !== this.RGB) || !(w > 0 && h > 0)) return;
                    const channels = format === this.RGBA ? 4 : 3;
                    const pack = key => key ? getParameter.call(this, key) : 0;
                    const alignment = pack(this.PACK_ALIGNMENT);
                    const stride = Math.ceil((pack(this.PACK_ROW_LENGTH) || w) * channels / alignment) * alignment;
                    const start = Number(offset) + pack(this.PACK_SKIP_ROWS) * stride + pack(this.PACK_SKIP_PIXELS) * channels;
                    if (start >= 0 && start + (h - 1) * stride + w * channels <= data.length)
                        pixels(data, start, h, w, stride, channels);
                }, 'readPixels');
            }
        }
        if (policy.gpu && win.GPU?.prototype?.requestAdapter) {
            const spoofInfo = gpuIdentity(policy.gpu);
            const origRequestAdapter = win.GPU.prototype.requestAdapter;
            defineMethod(win.GPU.prototype, 'requestAdapter', async function requestAdapter(...args) {
                const adapter = await origRequestAdapter.apply(this, args);
                if (!adapter) return adapter;
                const reqInfo = maskNative(async () => spoofInfo, 'requestAdapterInfo');
                return new Proxy(adapter, {
                    get(target, prop, receiver) {
                        if (prop === 'info') return spoofInfo;
                        if (prop === 'requestAdapterInfo') return reqInfo;
                        const val = Reflect.get(target, prop, target);
                        return typeof val === 'function' ? val.bind(target) : val;
                    },
                });
            }, 'requestAdapter');
        }

        // 5. AudioContext & ClientRects (native-masked)
        if (policy.audio && win.AudioBuffer) {
            const seen = new WeakSet();
            function perturbAudio(data, channel) {
                const rand = mulberry32(seed ^ channel);
                for (let i = 0; i < data.length; i++) data[i] += (rand() * 2 - 1) * 1e-7;
            }
            const { getChannelData, copyFromChannel } = win.AudioBuffer.prototype;
            defineMethod(win.AudioBuffer.prototype, 'getChannelData', function getChannelDataWrapped(channel) {
                const data = getChannelData.call(this, channel);
                if (!seen.has(data)) {
                    perturbAudio(data, channel);
                    seen.add(data);
                }
                return data;
            }, 'getChannelData');
            defineMethod(win.AudioBuffer.prototype, 'copyFromChannel', function copyFromChannelWrapped(dest, channel, ...rest) {
                this.getChannelData(channel);
                return copyFromChannel.call(this, dest, channel, ...rest);
            }, 'copyFromChannel');
            if (win.AnalyserNode?.prototype?.getFloatFrequencyData) {
                const frequency = win.AnalyserNode.prototype.getFloatFrequencyData;
                defineMethod(win.AnalyserNode.prototype, 'getFloatFrequencyData', function getFloatFrequencyDataWrapped(dest) {
                    frequency.call(this, dest);
                    perturbAudio(dest.subarray(0, this.frequencyBinCount), 0);
                }, 'getFloatFrequencyData');
            }
        }
        if (policy.rects) {
            const rand = mulberry32(seed);
            const dx = (rand() - 0.5) * 2e-5, dy = (rand() - 0.5) * 2e-5;
            function shift(rect) {
                rect.x += dx;
                rect.y += dy;
                if (rect.width) rect.width += dx;
                if (rect.height) rect.height += dy;
            }
            for (const proto of [win.Element?.prototype, win.Range?.prototype]) {
                if (!proto) continue;
                const { getBoundingClientRect, getClientRects } = proto;
                defineMethod(proto, 'getBoundingClientRect', function getBoundingClientRectWrapped() {
                    const rect = getBoundingClientRect.call(this);
                    shift(rect);
                    return rect;
                }, 'getBoundingClientRect');
                defineMethod(proto, 'getClientRects', function getClientRectsWrapped() {
                    const list = getClientRects.call(this);
                    for (const rect of list) shift(rect);
                    return list;
                }, 'getClientRects');
            }
        }

        // 6. Fonts allowlist & measurement normalization (native-masked)
        if (policy.fonts && win.document?.fonts) {
            const allowedFonts = new Set([
                ...policy.fonts.map(s => s.toLowerCase()),
                'serif', 'sans-serif', 'monospace', 'system-ui', 'cursive', 'fantasy', 'emoji', 'math',
            ]);
            const style = win.document.createElementNS('http://www.w3.org/1999/xhtml', 'span').style;
            function permitted(font) {
                style.font = '';
                style.font = font;
                return style.fontFamily.split(',').every(s => allowedFonts.has(s.trim().replace(/^["']|["']$/g, '').toLowerCase()));
            }
            const fontSetProto = win.FontFaceSet?.prototype || win.document.fonts;
            const check = fontSetProto.check;
            if (check) {
                defineMethod(fontSetProto, 'check', function checkWrapped(font, ...args) {
                    return check.call(this, font, ...args) && permitted(font);
                }, 'check');
            }
            if (ctx?.measureText) {
                const measure = ctx.measureText;
                defineMethod(ctx, 'measureText', function measureTextWrapped(...args) {
                    const metrics = measure.apply(this, args);
                    if (!permitted(this.font)) value(metrics, 'width', Math.round(metrics.width * 4) / 4);
                    return metrics;
                }, 'measureText');
            }
        }

        // 7. Media devices & speech voices (native-masked)
        if (policy.media !== 'real') {
            const fakeEnumerate = async function enumerateDevices() {
                if (policy.media === 'block') return [];
                const rand = mulberry32(seed);
                const id = () => Array.from({ length: 8 }, () =>
                    Math.floor(rand() * 4294967296).toString(16).padStart(8, '0')).join('');
                return Object.entries(policy.devices).flatMap(([kind, count]) =>
                    Array.from({ length: count }, () => ({ kind, label: '', deviceId: id(), groupId: id() })));
            };
            if (win.MediaDevices?.prototype) {
                defineMethod(win.MediaDevices.prototype, 'enumerateDevices', fakeEnumerate, 'enumerateDevices');
            }
            if (win.navigator.mediaDevices) {
                if (!win.MediaDevices?.prototype)
                    defineMethod(win.navigator.mediaDevices, 'enumerateDevices', fakeEnumerate, 'enumerateDevices');
            } else if (navProto) {
                const devices = {};
                defineMethod(devices, 'enumerateDevices', fakeEnumerate, 'enumerateDevices');
                defineGetter(navProto, 'mediaDevices', () => devices);
            }
        }
        if (policy.voices && win.speechSynthesis) {
            const synthProto = win.SpeechSynthesis?.prototype || win.speechSynthesis;
            const getVoices = synthProto.getVoices;
            if (getVoices) {
                defineMethod(synthProto, 'getVoices', function getVoicesWrapped() {
                    const voices = getVoices.call(this).slice().sort((a, b) => a.voiceURI.localeCompare(b.voiceURI));
                    const rand = mulberry32(seed);
                    for (let i = voices.length - 1; i > 0; i--) {
                        const j = Math.floor(rand() * (i + 1));
                        [voices[i], voices[j]] = [voices[j], voices[i]];
                    }
                    return voices.slice(0, Math.ceil(voices.length * 0.75));
                }, 'getVoices');
            }
        }

        // 8. WebRTC protection
        if (policy.denyRtc) {
            for (const name of ['RTCPeerConnection', 'webkitRTCPeerConnection', 'RTCDataChannel']) {
                if (name in win) win[name] = undefined;
            }
        } else if (policy.relayOnly && win.RTCPeerConnection) {
            const Peer = win.RTCPeerConnection;
            const setConfiguration = Peer.prototype.setConfiguration;
            const relay = config => ({ ...config, iceTransportPolicy: 'relay' });
            defineMethod(Peer.prototype, 'setConfiguration', function setConfigurationWrapped(config) {
                return setConfiguration.call(this, relay(config));
            }, 'setConfiguration');
            class RelayPeer extends Peer {
                constructor(config, ...args) { super(relay(config), ...args); }
            }
            maskNative(RelayPeer, 'RTCPeerConnection');
            win.RTCPeerConnection = RelayPeer;
            if (win.webkitRTCPeerConnection) win.webkitRTCPeerConnection = RelayPeer;
        } else if (policy.rtc && win.RTCPeerConnection) {
            const local = policy.rtc.local || policy.rtc.public;
            const remote = policy.rtc.public || local;
            const address = ip => /^(?:10\.|127\.|192\.168\.|172\.(?:1[6-9]|2\d|3[01])\.|169\.254\.|f[cd]|fe80:|::1$)|\.local$/i.test(ip) ? local : remote;
            const candidate = text => text.replace(/^(candidate:\S+ \d+ \S+ \d+ )(\S+)/, (_, prefix, ip) => prefix + address(ip))
                .replace(/ raddr \S+/g, ' raddr ' + local);
            const redact = text => text.replace(/^a=candidate:.*$/gm, line => 'a=' + candidate(line.slice(2)))
                .replace(/IN IP[46] (\S+)/g, (_, ip) => {
                    if (ip === '0.0.0.0' || ip === '::') return _;
                    const next = address(ip);
                    return 'IN IP' + (next.includes(':') ? '6 ' : '4 ') + next;
                });
            const peer = win.RTCPeerConnection.prototype;
            const originals = new WeakMap();
            function description(raw) {
                if (!raw) return raw;
                const result = new win.RTCSessionDescription({ type: raw.type, sdp: redact(raw.sdp) });
                originals.set(result, raw);
                return result;
            }
            const setLocal = peer.setLocalDescription;
            defineMethod(peer, 'setLocalDescription', function setLocalDescriptionWrapped(desc, ...args) {
                return setLocal.call(this, originals.get(desc) || desc, ...args);
            }, 'setLocalDescription');
            for (const key of ['createOffer', 'createAnswer']) {
                const create = peer[key];
                defineMethod(peer, key, function (first, ...args) {
                    if (typeof first === 'function') return create.call(this, raw => first(description(raw)), ...args);
                    return create.call(this, first, ...args).then(description);
                }, key);
            }
            function mapGetter(proto, key, map) {
                const prop = win.Object.getOwnPropertyDescriptor(proto, key);
                if (prop?.get) {
                    const g = maskNative(function () { return map(prop.get.call(this)); }, 'get ' + key);
                    win.Object.defineProperty(proto, key, { ...prop, get: g });
                }
            }
            for (const key of ['localDescription', 'pendingLocalDescription', 'currentLocalDescription'])
                mapGetter(peer, key, description);
            if (win.RTCPeerConnectionIceEvent) {
                mapGetter(win.RTCPeerConnectionIceEvent.prototype, 'candidate', ice =>
                    ice && new win.RTCIceCandidate({ ...ice.toJSON(), candidate: candidate(ice.candidate) }));
            }
            if (win.RTCIceTransport?.prototype?.getLocalCandidates) {
                const get = win.RTCIceTransport.prototype.getLocalCandidates;
                defineMethod(win.RTCIceTransport.prototype, 'getLocalCandidates', function getLocalCandidatesWrapped() {
                    return get.call(this).map(ice => new win.RTCIceCandidate({ ...ice.toJSON(), candidate: candidate(ice.candidate) }));
                }, 'getLocalCandidates');
            }
        }

        // 9. Same-origin dynamic iframe (about:blank / srcdoc) auto-patching
        if (win.HTMLIFrameElement?.prototype) {
            const cwDesc = win.Object.getOwnPropertyDescriptor(win.HTMLIFrameElement.prototype, 'contentWindow');
            if (cwDesc?.get) {
                defineGetter(win.HTMLIFrameElement.prototype, 'contentWindow', function () {
                    const child = cwDesc.get.call(this);
                    if (child) {
                        try { if (child.Object && child.Navigator) install(child); } catch {}
                    }
                    return child;
                });
            }
            const cdDesc = win.Object.getOwnPropertyDescriptor(win.HTMLIFrameElement.prototype, 'contentDocument');
            if (cdDesc?.get) {
                defineGetter(win.HTMLIFrameElement.prototype, 'contentDocument', function () {
                    const doc = cdDesc.get.call(this);
                    try {
                        const child = doc?.defaultView;
                        if (child && child.Object && child.Navigator) install(child);
                    } catch {}
                    return doc;
                });
            }
        }

        // 10. Dedicated Worker stealth prelude interception
        if (win.Worker && win.Blob && win.URL?.createObjectURL) {
            const OrigWorker = win.Worker;
            const prelude = buildWorkerPrelude();
            const WrappedWorker = new Proxy(OrigWorker, {
                construct(target, args, newTarget) {
                    const [scriptURL, options] = args;
                    try {
                        const raw = String(scriptURL);
                        const abs = new win.URL(raw, win.location.href).href;
                        const canWrap = abs.startsWith('blob:') ||
                            (abs.startsWith('http') && new win.URL(abs).origin === win.location.origin);
                        if (canWrap) {
                            const loader = options?.type === 'module'
                                ? `${prelude}\nimport ${JSON.stringify(abs)};`
                                : `${prelude}\nimportScripts(${JSON.stringify(abs)});`;
                            const blobUrl = win.URL.createObjectURL(new win.Blob([loader], { type: 'application/javascript' }));
                            return Reflect.construct(target, [blobUrl, options], newTarget);
                        }
                    } catch {}
                    return Reflect.construct(target, args, newTarget);
                },
            });
            maskNative(WrappedWorker, 'Worker');
            win.Worker = WrappedWorker;
        }

        // 11. Local port-scan protection (native-masked)
        if (!policy.protectLocal) return;
        const allowedPorts = new Set(policy.ports);
        const host = name => name.replace(/\.$/, '').replace(/^\[::ffff:([a-f0-9]+):([a-f0-9]+)\]$/,
            (_, a, b) => [a, b].flatMap(word => {
                const val = parseInt(word, 16);
                return [val >> 8, val & 255];
            }).join('.'));
        const loopback = h => h === 'localhost' || h.endsWith('.localhost') || h === '[::1]' || /^127\.\d+\.\d+\.\d+$/.test(h);
        function guard(input) {
            const url = new win.URL(input, win.document.baseURI);
            if (!['http:', 'https:', 'ws:', 'wss:'].includes(url.protocol)) return;
            if (url.origin === win.location.origin ||
                (url.host === win.location.host && url.protocol === win.location.protocol.replace(/^http/, 'ws'))) return;
            const h = host(url.hostname);
            const port = Number(url.port || (['https:', 'wss:'].includes(url.protocol) ? 443 : 80));
            if (allowedPorts.has(port)) return;
            if (loopback(h) || h === '0.0.0.0' ||
                /^(?:10\.\d+|172\.(?:1[6-9]|2\d|3[01])|192\.168)\.\d+\.\d+$/.test(h)) denied();
        }

        if (win.fetch) {
            const origFetch = win.fetch;
            win.fetch = maskNative(async function fetch(input, ...rest) {
                const request = input instanceof win.Request ? input : String(input);
                guard(typeof request === 'string' ? request : request.url);
                return origFetch.call(this, request, ...rest);
            }, 'fetch');
        }
        if (win.XMLHttpRequest?.prototype?.open) {
            const open = win.XMLHttpRequest.prototype.open;
            defineMethod(win.XMLHttpRequest.prototype, 'open', function openWrapped(method, input, ...rest) {
                const url = String(input);
                guard(url);
                return open.call(this, method, url, ...rest);
            }, 'open');
        }
        for (const name of ['WebSocket', 'EventSource']) {
            const Api = win[name];
            if (!Api) continue;
            const Guarded = class extends Api {
                constructor(input, ...rest) {
                    const url = String(input);
                    guard(url);
                    super(url, ...rest);
                }
            };
            maskNative(Guarded, name);
            win[name] = Guarded;
        }
    }

    install(window);
})(__POLICY__);
