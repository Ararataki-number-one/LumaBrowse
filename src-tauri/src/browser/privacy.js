    const patchedWindows = new WeakSet();

    function mulberry32(state) {
        return () => {
            state = (state + 0x6D2B79F5) | 0;
            let t = Math.imul(state ^ (state >>> 15), 1 | state);
            t ^= t + Math.imul(t ^ (t >>> 7), 61 | t);
            return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
        };
    }

    // CDP installs the policy in the original worker target before execution.
    // Servo userscripts have no CDP, so serialize only the common realm functions.
    function buildWorkerPrelude() {
        const { platform, ua, languages, cores, memory, hints, timezone, gpu, canvas, glNoise, fonts, seed } = policy;
        const params = JSON.stringify({ platform, ua, languages, cores, memory, hints, timezone, gpu, canvas, glNoise, fonts, seed });
        const code = [seedOf, coordHash, pixels, protectCanvas, gpuIdentity, bindings,
            installHints, installIntl, installWebGL, installGraphics, installFonts, installShared].join('\n');
        return "((policy) => { 'use strict';\n" + code +
            "\nconst baseSeed = seedOf(policy.seed); installShared(self); })(" + params + ");";
    }

    function installWorkers(win) {
        if (!win.Blob || !win.URL?.createObjectURL) return;
        let prelude;
        const shared = new Map();
        for (const key of ['Worker', 'SharedWorker']) {
            if (!win[key]) continue;
            win[key] = new win.Proxy(win[key], {
                construct(target, args, next) {
                    const [script, options] = args;
                    const url = new win.URL(script, win.document.baseURI);
                    if (url.origin !== win.location.origin || !['blob:', 'https:', 'http:'].includes(url.protocol))
                        return Reflect.construct(target, args, next);
                    prelude ??= buildWorkerPrelude();
                    const module = options?.type === 'module';
                    const cacheKey = module + url.href;
                    const cached = key === 'SharedWorker' && shared.get(cacheKey);
                    const load = (module ? 'await import(' : 'importScripts(') + JSON.stringify(url.href) + ');';
                    const loader = cached || win.URL.createObjectURL(
                        new win.Blob([prelude, '\n', load], { type: 'text/javascript' }));
                    try {
                        const worker = Reflect.construct(target, [loader, options], next);
                        if (key === 'SharedWorker') shared.set(cacheKey, loader);
                        return worker;
                    } finally {
                        if (!shared.has(cacheKey) || key === 'Worker') win.URL.revokeObjectURL(loader);
                    }
                },
            });
        }
    }

    function installDevices(win, defineMethod, value) {
        if (policy.media === 'real' || win.isSecureContext === false) return;
        const proto = win.MediaDevices?.prototype || win.navigator.mediaDevices;
        const enumerate = proto?.enumerateDevices;
        if (!enumerate) return;
        const granted = async name => {
            try { return (await win.navigator.permissions?.query({ name }))?.state === 'granted'; }
            catch { return false; }
        };
        defineMethod(proto, 'enumerateDevices', function (...args) {
            if (policy.media === 'block') return win.Promise.resolve(new win.Array());
            // Never request capture. Keep real IDs and the native objects when
            // permission is available, including permission gained after load.
            return enumerate.apply(this, args).then(async devices => {
                if (devices.some(d => d.label) ||
                    (await Promise.all([granted('camera'), granted('microphone')])).some(Boolean))
                    return devices;
                const rand = mulberry32(seedOf(policy.seed + ':' + (policy.hints?.platform || policy.platform)));
                const id = () => Array.from({ length: 8 }, () =>
                    Math.floor(rand() * 4294967296).toString(16).padStart(8, '0')).join('');
                const result = new win.Array();
                // On phones the built-in microphone and speaker share a group.
                const audioGroup = policy.hints?.mobile ? id() : null;
                for (const kind of ['audioinput', 'videoinput', 'audiooutput']) {
                    const count = policy.devices?.[kind] ?? 1;
                    for (let i = 0; i < count; ++i) {
                        const groupId = audioGroup && !i && kind.startsWith('audio') ? audioGroup : id();
                        const info = { kind, label: '', deviceId: id(), groupId };
                        const device = win.Object.create(win.MediaDeviceInfo?.prototype || win.Object.prototype);
                        for (const [key, val] of Object.entries(info)) value(device, key, val);
                        value(device, 'toJSON', () => win.Object.assign(new win.Object(), info));
                        result.push(device);
                    }
                }
                return result;
            });
        });
    }

    function installVoices(win, defineMethod, value) {
        if (!policy.voices || !win.speechSynthesis) return;
        const proto = win.SpeechSynthesis?.prototype || win.speechSynthesis;
        const getVoices = proto.getVoices;
        if (!getVoices) return;
        const lang = policy.languages?.[0] || win.navigator.language || 'en-US';
        const os = policy.hints?.platform || policy.platform;
        const name = /mac|ios|iphone/i.test(os)
            ? ({ 'en-US': 'Samantha', 'zh-CN': 'Ting-Ting', 'ja-JP': 'Kyoko', 'fr-FR': 'Thomas' }[lang] || 'Apple ' + lang)
            : /android/i.test(os) ? 'Google ' + lang
            : /linux/i.test(os) ? 'eSpeak ' + lang : 'Microsoft ' + lang;
        const voice = win.Object.create(win.SpeechSynthesisVoice?.prototype || win.Object.prototype);
        for (const [key, val] of Object.entries({ name, voiceURI: name, lang, localService: true, default: true }))
            value(voice, key, val);
        let native;
        defineMethod(proto, 'getVoices', function (...args) {
            const list = getVoices.apply(this, args);
            native = list.find(v => v.lang.toLowerCase().replace('_', '-') === lang.toLowerCase()) || null;
            return win.Array.of(voice);
        });

        // Web IDL only accepts native voice objects. Resolve the profile entry
        // at assignment, falling back to the engine's language selection.
        const utterance = win.SpeechSynthesisUtterance?.prototype;
        const descriptor = utterance && win.Object.getOwnPropertyDescriptor(utterance, 'voice');
        if (!descriptor?.configurable || !descriptor.get || !descriptor.set) return;
        const selected = new WeakSet();
        win.Object.defineProperty(utterance, 'voice', {
            ...descriptor,
            get() {
                const original = descriptor.get.call(this);
                return selected.has(this) ? voice : original;
            },
            set(next) {
                descriptor.set.call(this, next === voice ? native : next);
                if (next === voice) {
                    selected.add(this);
                    if (!this.lang) this.lang = lang;
                } else selected.delete(this);
            },
        });
    }

    function install(win) {
        if (!win || patchedWindows.has(win.document)) return;
        patchedWindows.add(win.document);
        const seed = baseSeed;
        const { defineGetter, defineMethod } = bindings(win);
        const navProto = win.Navigator?.prototype;
        protectConnections(win, defineMethod);
        installShared(win);
        const value = (object, key, data) =>
            win.Object.defineProperty(object, key, { value: data, configurable: true });
        const denied = () => {
            throw new win.DOMException('Blocked by profile', 'SecurityError');
        };

        if (policy.dnt !== null) defineGetter(navProto, 'doNotTrack', () => policy.dnt);
        defineGetter(navProto, 'maxTouchPoints', () => policy.touchPoints);
        if (policy.screen) {
            const { width, height, availHeight, depth, dpr } = policy.screen;
            for (const [key, n] of Object.entries({
                width, height, availWidth: width, availHeight, colorDepth: depth, pixelDepth: depth,
            })) defineGetter(win.Screen?.prototype, key, () => n);
            defineGetter(win, 'devicePixelRatio', () => dpr);
            if (win.ScreenOrientation?.prototype) {
                const orient = width >= height ? 'landscape-primary' : 'portrait-primary';
                defineGetter(win.ScreenOrientation.prototype, 'type', () => orient);
                defineGetter(win.ScreenOrientation.prototype, 'angle', () => 0);
            }
            if (typeof win.matchMedia === 'function') {
                const desktop = policy.touchPoints === 0;
                const mqMap = {
                    '(pointer:fine)': desktop,
                    '(any-pointer:fine)': desktop,
                    '(pointer:coarse)': !desktop,
                    '(any-pointer:coarse)': !desktop,
                    '(hover:hover)': desktop,
                    '(any-hover:hover)': desktop,
                    '(hover:none)': !desktop,
                    '(any-hover:none)': !desktop,
                };
                const origMM = win.matchMedia;
                defineMethod(win, 'matchMedia', function matchMediaWrapped(query) {
                    const mql = origMM.apply(this, arguments);
                    if (!mql || typeof query !== 'string') return mql;
                    const norm = query.toLowerCase().replace(/\s+/g, '');
                    if (Object.hasOwn(mqMap, norm)) {
                        const forced = mqMap[norm];
                        const md = win.Object.getOwnPropertyDescriptor(win.MediaQueryList?.prototype || mql, 'matches');
                        if (!md || md.configurable !== false) {
                            win.Object.defineProperty(mql, 'matches', { get: () => forced, enumerable: true, configurable: true });
                        }
                    }
                    return mql;
                });
            }
        }

        // The engine applies configured coordinates after checking site permission.
        // A restricted profile can further deny access, never grant it.
        if (policy.denyLocation) {
            const geo = win.Geolocation?.prototype;
            const pending = new Set();
            let serial = 0;
            function refuse(error) {
                if (typeof error === 'function') error({ code: 1, PERMISSION_DENIED: 1, message: 'Blocked by profile' });
            }
            defineMethod(geo, 'getCurrentPosition', function getCurrentPosition(success, error) {
                queueMicrotask(() => refuse(error));
            });
            defineMethod(geo, 'watchPosition', function watchPosition(success, error) {
                const id = ++serial;
                pending.add(id);
                queueMicrotask(() => { if (pending.delete(id)) refuse(error); });
                return id;
            });
            defineMethod(geo, 'clearWatch', function clearWatch(id) { pending.delete(id); });
        }

        // AudioContext & ClientRects
        if (policy.audio && win.AudioBuffer) {
            const seen = new WeakSet();
            function perturbAudio(data, channel) {
                const rand = mulberry32(seed ^ channel);
                for (let i = 0; i < data.length; i++) data[i] += (rand() * 2 - 1) * 1e-7;
            }
            const { getChannelData, copyFromChannel } = win.AudioBuffer.prototype;
            defineMethod(win.AudioBuffer.prototype, 'getChannelData', function getChannelDataWrapped(...args) {
                const data = getChannelData.apply(this, args);
                if (!seen.has(data)) {
                    perturbAudio(data, args[0]);
                    seen.add(data);
                }
                return data;
            });
            defineMethod(win.AudioBuffer.prototype, 'copyFromChannel', function copyFromChannelWrapped(dest, channel, ...rest) {
                this.getChannelData(channel);
                return copyFromChannel.call(this, dest, channel, ...rest);
            });
            if (win.AnalyserNode?.prototype) {
                const ap = win.AnalyserNode.prototype;
                if (ap.getFloatFrequencyData) {
                    const orig = ap.getFloatFrequencyData;
                    defineMethod(ap, 'getFloatFrequencyData', function getFloatFrequencyDataWrapped(dest) {
                        orig.call(this, dest);
                        perturbAudio(dest.subarray(0, this.frequencyBinCount), 0);
                    });
                }
                if (ap.getFloatTimeDomainData) {
                    const orig = ap.getFloatTimeDomainData;
                    defineMethod(ap, 'getFloatTimeDomainData', function getFloatTimeDomainDataWrapped(dest) {
                        orig.call(this, dest);
                        perturbAudio(dest.subarray(0, this.fftSize), 1);
                    });
                }
                for (const key of ['getByteFrequencyData', 'getByteTimeDomainData']) {
                    if (!ap[key]) continue;
                    const orig = ap[key];
                    const saltKey = key === 'getByteFrequencyData' ? 2 : 3;
                    defineMethod(ap, key, function (dest) {
                        orig.call(this, dest);
                        if (dest instanceof win.Uint8Array && dest.length > 0) {
                            const idx = ((seed ^ saltKey ^ dest.length) >>> 0) % dest.length;
                            if (dest[idx] > 0) dest[idx] ^= 1;
                        }
                    });
                }
            }
        }
        if (policy.rects) {
            const rand = mulberry32(seed);
            const dx = (rand() - 0.5) * 2e-5, dy = (rand() - 0.5) * 2e-5;
            function shift(rect) {
                if (!rect.width && !rect.height) return;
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
                });
                defineMethod(proto, 'getClientRects', function getClientRectsWrapped() {
                    const list = getClientRects.call(this);
                    for (const rect of list) shift(rect);
                    return list;
                });
            }
        }

        installDevices(win, defineMethod, value);
        installVoices(win, defineMethod, value);

        if (policy.rtc && win.RTCPeerConnection) {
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
            });
            for (const key of ['createOffer', 'createAnswer']) {
                const create = peer[key];
                defineMethod(peer, key, function (first, ...args) {
                    if (typeof first === 'function') return create.call(this, raw => first(description(raw)), ...args);
                    return create.call(this, first, ...args).then(description);
                });
            }
            for (const key of ['localDescription', 'pendingLocalDescription', 'currentLocalDescription'])
                defineGetter(peer, key, description);
            if (win.RTCPeerConnectionIceEvent) {
                defineGetter(win.RTCPeerConnectionIceEvent.prototype, 'candidate', ice =>
                    ice && new win.RTCIceCandidate({ ...ice.toJSON(), candidate: candidate(ice.candidate) }));
            }
            if (win.RTCIceTransport?.prototype?.getLocalCandidates) {
                const get = win.RTCIceTransport.prototype.getLocalCandidates;
                defineMethod(win.RTCIceTransport.prototype, 'getLocalCandidates', function getLocalCandidatesWrapped() {
                    return get.call(this).map(ice => new win.RTCIceCandidate({ ...ice.toJSON(), candidate: candidate(ice.candidate) }));
                });
            }
        }

        // Ensure synchronous same-origin blank/srcdoc iframes inherit the active profile
        // immediately before asynchronous frame target hooks settle.
        for (const key of ['contentWindow', 'contentDocument']) {
            defineGetter(win.HTMLIFrameElement?.prototype, key, function (result) {
                try {
                    const child = key === 'contentWindow' ? result : result?.defaultView;
                    if (child?.Navigator) install(child);
                } catch {} // Cross-origin WindowProxy.
                return result;
            });
        }
        if (policy.workerFallback) {
            installWorkers(win);
        }

        // Local port-scan protection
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
            defineMethod(win, 'fetch', async function fetch(input, ...rest) {
                const request = input instanceof win.Request ? input : String(input);
                guard(typeof request === 'string' ? request : request.url);
                return origFetch.call(this, request, ...rest);
            });
        }
        if (win.XMLHttpRequest?.prototype?.open) {
            const open = win.XMLHttpRequest.prototype.open;
            defineMethod(win.XMLHttpRequest.prototype, 'open', function openWrapped(method, input, ...rest) {
                const url = String(input);
                guard(url);
                return open.call(this, method, url, ...rest);
            });
        }
        for (const name of ['WebSocket', 'EventSource']) {
            const Api = win[name];
            if (!Api) continue;
            win[name] = new win.Proxy(Api, {
                construct(target, [input, ...rest], next) {
                    const url = String(input);
                    guard(url);
                    return Reflect.construct(target, [url, ...rest], next);
                },
            });
        }
    }

    install(window);
