// Rendered in a private closure by fingerprint_script.rs. Canvas readback
// and RTC transport controls are independent of browser identity settings.
    // Mix all decimal digits, including the high bits of imported u64 seeds.
    function seedOf(digits) {
        let seed = 2166136261;
        for (const digit of digits) seed = Math.imul(seed ^ digit.charCodeAt(0), 16777619);
        return seed;
    }
    const baseSeed = seedOf(policy.seed);

    function coordHash(s, x, y) {
        let h = (s ^ Math.imul(x + 1, 374761393) ^ Math.imul(y + 1, 668265263)) | 0;
        h = Math.imul(h ^ (h >>> 13), 1274126177);
        return (h ^ (h >>> 16)) >>> 0;
    }

    // Keep transparent, black and white backgrounds unchanged.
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

    function protectConnections(win, defineMethod) {
        if (policy.denyRtc) {
            for (const key of ['RTCPeerConnection', 'webkitRTCPeerConnection', 'RTCDataChannel']) {
                if (key in win && !Reflect.deleteProperty(win, key)) win[key] = undefined;
            }
            return;
        }
        const Peer = win.RTCPeerConnection || win.webkitRTCPeerConnection;
        if (!policy.relayOnly || !Peer) return;
        const relay = config => ({ ...config, iceTransportPolicy: 'relay' });
        const set = Peer.prototype.setConfiguration;
        if (set) defineMethod(Peer.prototype, 'setConfiguration', function (config) {
            return set.call(this, relay(config));
        });
        const RelayPeer = new win.Proxy(Peer, {
            construct(target, [config, ...args], newTarget) {
                return Reflect.construct(target, [relay(config), ...args], newTarget);
            },
        });
        if (win.RTCPeerConnection) win.RTCPeerConnection = RelayPeer;
        if (win.webkitRTCPeerConnection) win.webkitRTCPeerConnection = RelayPeer;
    }

    function protectCanvas(win, defineMethod) {
        const denied = () => {
            throw new win.DOMException('Blocked by profile', 'SecurityError');
        };
        const canvas = win.HTMLCanvasElement?.prototype;
        const ctx = win.CanvasRenderingContext2D?.prototype;
        const getImageData = ctx?.getImageData;
        const off = win.OffscreenCanvas?.prototype;
        const offCtx = win.OffscreenCanvasRenderingContext2D?.prototype;
        const offGet = offCtx?.getImageData;
        if (policy.canvas === 'block') {
            defineMethod(canvas, 'toDataURL', denied);
            defineMethod(canvas, 'toBlob', denied);
            defineMethod(ctx, 'getImageData', denied);
            defineMethod(off, 'convertToBlob', () => win.Promise.reject(
                new win.DOMException('Blocked by profile', 'SecurityError')));
            defineMethod(offCtx, 'getImageData', denied);
            return;
        }
        if (policy.canvas !== 'noise' && !policy.glNoise) return;
        const glCanvases = new WeakSet();
        for (const proto of [canvas, off]) {
            const original = proto?.getContext;
            defineMethod(proto, 'getContext', function (...args) {
                const result = original.apply(this, args);
                if (result && /webgl/.test(args[0])) glCanvases.add(this);
                return result;
            });
        }
        function perturb(image) {
            if (image?.data instanceof win.Uint8ClampedArray)
                pixels(image.data, 0, image.height, image.width, image.width * 4, 4);
            return image;
        }
        if (policy.canvas === 'noise') {
            for (const proto of [ctx, offCtx]) {
                const read = proto?.getImageData;
                defineMethod(proto, 'getImageData', function (...args) {
                    return perturb(read.apply(this, args));
                });
            }
        }
        function noisy(target) {
            return target.width && target.height &&
                (glCanvases.has(target) ? policy.glNoise : policy.canvas === 'noise');
        }
        function copyImage(source, copy, read) {
            const target = copy.getContext('2d');
            if (!target) return source;
            target.drawImage(source, 0, 0);
            target.putImageData(perturb(read.call(target, 0, 0, source.width, source.height)), 0, 0);
            return copy;
        }
        const offBlob = off?.convertToBlob;
        defineMethod(off, 'convertToBlob', function (...args) {
            if (!noisy(this) || !offGet) return offBlob.apply(this, args);
            try {
                const copy = new win.OffscreenCanvas(this.width, this.height);
                return offBlob.apply(copyImage(this, copy, offGet), args);
            } catch (error) {
                return win.Promise.reject(error);
            }
        });
        for (const method of ['toDataURL', 'toBlob']) {
            const exportImage = canvas?.[method];
            defineMethod(canvas, method, function (...args) {
                if (!noisy(this) || !getImageData) return exportImage.apply(this, args);
                const copy = win.document.createElement('canvas');
                copy.width = this.width;
                copy.height = this.height;
                return exportImage.apply(copyImage(this, copy, getImageData), args);
            });
        }
    }
