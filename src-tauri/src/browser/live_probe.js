// Script body used by both CDP and WebDriver. Collect only on an explicit live audit.
return (async () => {
    function graphics(canvas) {
        let gl;
        try {
            gl = canvas.getContext('webgl') || canvas.getContext('webgl2');
            const info = gl?.getExtension('WEBGL_debug_renderer_info');
            // Compare capabilities locally. Keep the public audit payload
            // limited to the original vendor, renderer and consistency flags.
            let caps = null;
            if (info && gl.getSupportedExtensions && gl.getShaderPrecisionFormat) {
                const precision = gl.getShaderPrecisionFormat(gl.FRAGMENT_SHADER, gl.MEDIUM_FLOAT);
                caps = [
                    ...[gl.MAX_TEXTURE_SIZE, gl.MAX_RENDERBUFFER_SIZE, gl.MAX_CUBE_MAP_TEXTURE_SIZE,
                        gl.MAX_VERTEX_UNIFORM_VECTORS, gl.MAX_FRAGMENT_UNIFORM_VECTORS].map(k => gl.getParameter(k)),
                    Array.from(gl.getParameter(gl.MAX_VIEWPORT_DIMS) || []),
                    gl.getSupportedExtensions()?.filter(s => /compressed_texture/i.test(s)).sort(),
                    precision && [precision.rangeMin, precision.rangeMax, precision.precision],
                ];
            }
            if (info) return [
                String(gl.getParameter(info.UNMASKED_VENDOR_WEBGL) || ''),
                String(gl.getParameter(info.UNMASKED_RENDERER_WEBGL) || ''), caps,
            ];
        } catch {
            // WebGL may be unavailable by policy.
        } finally {
            try { gl?.getExtension('WEBGL_lose_context')?.loseContext(); } catch {}
        }
        return ['', ''];
    }

    function identity(nav, intlApi) {
        const intl = intlApi.DateTimeFormat().resolvedOptions();
        let uaData;
        try { uaData = nav.userAgentData; } catch {}
        return {
            userAgent: String(nav.userAgent || ''),
            platform: String(nav.platform || ''),
            userAgentDataPlatform: String(uaData?.platform || ''),
            brands: JSON.stringify(uaData?.brands || []),
            timezone: String(intl.timeZone || ''),
            intlLocale: String(intl.locale || ''),
            numberLocale: intlApi.NumberFormat().resolvedOptions().locale,
            collatorLocale: intlApi.Collator().resolvedOptions().locale,
            languages: Array.from(nav.languages || [], String),
            hardwareConcurrency: Number(nav.hardwareConcurrency || 0),
            deviceMemory: nav.deviceMemory ?? null,
        };
    }

    function dateStringOffsetOk() {
        try {
            // Use one instant even when the audit runs across a DST boundary.
            const date = new Date();
            const offset = date.getTimezoneOffset();
            const match = /\bGMT([+-])(\d{2})([0-5]\d)\b/.exec(date.toString());
            if (!match || !Number.isFinite(offset)) return null;
            const minutes = Number(match[2]) * 60 + Number(match[3]);
            return (match[1] === '-' ? -minutes : minutes) === -offset;
        } catch {
            return null;
        }
    }

    function stealthToStringOk() {
        try {
            const getter = Object.getOwnPropertyDescriptor(Navigator.prototype, 'userAgent')?.get;
            const stringify = Function.prototype.toString;
            if (typeof getter !== 'function') return null;
            return stringify.call(getter).includes('[native code]')
                && stringify.call(stringify).includes('[native code]');
        } catch {
            return null;
        }
    }

    async function optionalString(read) {
        let timer;
        try {
            const timeout = new Promise(resolve => { timer = setTimeout(() => resolve(null), 300); });
            const value = await Promise.race([read(), timeout]);
            return typeof value === 'string' && value ? value : null;
        } catch {
            return null;
        } finally {
            clearTimeout(timer);
        }
    }

    const mainGpu = graphics(document.createElement('canvas'));
    const [webglVendor, webglRenderer] = mainGpu;
    const main = identity(navigator, Intl);
    // Start both optional reads alongside the worker check.
    const optional = Promise.all([
        optionalString(async () => {
            const hints = await navigator.userAgentData?.getHighEntropyValues?.(['platformVersion']);
            return hints?.platformVersion;
        }),
        optionalString(async () => {
            const adapter = await navigator.gpu?.requestAdapter?.();
            const info = adapter?.info ?? await adapter?.requestAdapterInfo?.();
            return info?.vendor;
        }),
    ]);
    const result = {
        // WorkerNavigator has no webdriver member. Report this signal on
        // the document and compare it with the iframe independently.
        webdriver: Boolean(navigator.webdriver),
        ...main,
        dateStringOffsetOk: dateStringOffsetOk(),
        stealthToStringOk: stealthToStringOk(),
        devicePixelRatio: Number(window.devicePixelRatio || 1),
        screenWidth: screen.width, screenHeight: screen.height, availHeight: screen.availHeight,
        webglVendor, webglRenderer,
        iframeAvailable: false, iframeConsistent: false, workerConsistent: null,
    };

    const frame = document.createElement('iframe');
    try {
        frame.hidden = true;
        document.documentElement.appendChild(frame);
        const child = frame.contentWindow?.navigator;
        if (child) {
            const sample = identity(child, frame.contentWindow.Intl);
            const gpu = graphics(frame.contentDocument.createElement('canvas'));
            result.iframeConsistent = JSON.stringify(sample) === JSON.stringify(main)
                && Boolean(child.webdriver) === result.webdriver
                && JSON.stringify(gpu) === JSON.stringify(mainGpu);
            result.iframeAvailable = true;
        }
    } catch {
        // An inaccessible frame is unverified.
    } finally {
        frame.remove();
    }

    function sampleWorker() {
        const gpu = typeof OffscreenCanvas === 'function'
            ? graphics(new OffscreenCanvas(1, 1)) : ['', ''];
        postMessage({ identity: identity(navigator, Intl), gpu });
    }

    let worker, url, timer;
    try {
        const blob = new Blob([identity.toString(), '\n', graphics.toString(), '\n(', sampleWorker.toString(), ')();'],
            { type: 'text/javascript' });
        url = URL.createObjectURL(blob);
        worker = new Worker(url);
        const sample = await new Promise((resolve) => {
            timer = setTimeout(() => resolve(null), 1500);
            worker.onmessage = (event) => resolve(event.data);
            worker.onerror = (event) => { event.preventDefault(); resolve(null); };
            worker.onmessageerror = () => resolve(null);
        });
        if (sample) {
            const same = JSON.stringify(sample.identity) === JSON.stringify(main);
            result.workerConsistent = same && (!webglRenderer || !sample.gpu[1])
                ? null : same && JSON.stringify(sample.gpu) === JSON.stringify(mainGpu);
        }
    } catch {
        // CSP and engines without blob workers must leave this result unknown.
    } finally {
        clearTimeout(timer);
        worker?.terminate();
        if (url) URL.revokeObjectURL(url);
    }
    [result.uaChPlatformVersion, result.webgpuVendor] = await optional;
    return result;
})();
