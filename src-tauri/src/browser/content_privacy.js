// Rendered in a private closure by fingerprint_script.rs. Canvas readback
// and RTC transport controls are independent of browser identity settings.
    // Mix all decimal digits, including the high bits of imported u64 seeds.
    let baseSeed = 2166136261;
    for (const digit of policy.seed) baseSeed = Math.imul(baseSeed ^ digit.charCodeAt(0), 16777619);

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

    function protectConnections(win) {
        if (policy.denyRtc) {
            for (const key of ['RTCPeerConnection', 'webkitRTCPeerConnection', 'RTCDataChannel']) {
                if (key in win) win[key] = undefined;
            }
            return;
        }
        const Peer = win.RTCPeerConnection || win.webkitRTCPeerConnection;
        if (!policy.relayOnly || !Peer) return;
        const relay = config => ({ ...config, iceTransportPolicy: 'relay' });
        const set = Peer.prototype.setConfiguration;
        if (set) Peer.prototype.setConfiguration = function setConfiguration(config) {
            return set.call(this, relay(config));
        };
        class RelayPeer extends Peer {
            constructor(config, ...args) { super(relay(config), ...args); }
        }
        if (win.RTCPeerConnection) win.RTCPeerConnection = RelayPeer;
        if (win.webkitRTCPeerConnection) win.webkitRTCPeerConnection = RelayPeer;
    }

    function protectCanvas(win) {
        const defineMethod = (proto, key, method) => {
            if (typeof proto[key] === 'function') proto[key] = method;
        };
        const denied = () => {
            throw new win.DOMException('Blocked by profile', 'SecurityError');
        };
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
                });
                function perturb(image) {
                    if (image?.data instanceof win.Uint8ClampedArray)
                        pixels(image.data, 0, image.height, image.width, image.width * 4, 4);
                    return image;
                }
                if (policy.canvas === 'noise') {
                    defineMethod(ctx, 'getImageData', function getImageDataWrapped(...args) {
                        return perturb(getImageData.apply(this, args));
                    });
                    const offGet = win.OffscreenCanvasRenderingContext2D?.prototype?.getImageData;
                    if (offGet) {
                        defineMethod(win.OffscreenCanvasRenderingContext2D.prototype, 'getImageData', function (...args) {
                            return perturb(offGet.apply(this, args));
                        });
                    }
                    if (offGet && win.OffscreenCanvas?.prototype?.convertToBlob) {
                        const offBlob = win.OffscreenCanvas.prototype.convertToBlob;
                        defineMethod(win.OffscreenCanvas.prototype, 'convertToBlob', function (...args) {
                            try {
                                const w = this.width, h = this.height;
                                if (w > 0 && h > 0) {
                                    const copy = new win.OffscreenCanvas(w, h);
                                    const t = copy.getContext('2d');
                                    if (t) {
                                        t.drawImage(this, 0, 0);
                                        t.putImageData(perturb(offGet.call(t, 0, 0, w, h)), 0, 0);
                                        return offBlob.apply(copy, args);
                                    }
                                }
                            } catch {}
                            return offBlob.apply(this, args);
                        });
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
                    });
                }
            }
        }
    }
