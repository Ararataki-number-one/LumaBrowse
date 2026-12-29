// Script body used by both CDP and WebDriver. Collect only on an explicit live audit.
return (async () => {
    function graphics(canvas) {
        let gl;
        try {
            gl = canvas.getContext('webgl') || canvas.getContext('webgl2');
            const info = gl?.getExtension('WEBGL_debug_renderer_info');
            if (info) return [
                String(gl.getParameter(info.UNMASKED_VENDOR_WEBGL) || ''),
                String(gl.getParameter(info.UNMASKED_RENDERER_WEBGL) || ''),
            ];
        } catch {
            // WebGL may be unavailable by policy.
        } finally {
            try { gl?.getExtension('WEBGL_lose_context')?.loseContext(); } catch {}
        }
        return ['', ''];
    }

    const [webglVendor, webglRenderer] = graphics(document.createElement('canvas'));
    const intl = globalThis.Intl?.DateTimeFormat?.().resolvedOptions() || {};
    const result = {
        webdriver: Boolean(navigator.webdriver),
        userAgent: String(navigator.userAgent || ''),
        platform: String(navigator.platform || ''),
        userAgentDataPlatform: String(navigator.userAgentData?.platform || ''),
        timezone: String(intl.timeZone || ''),
        intlLocale: String(intl.locale || ''),
        languages: Array.from(navigator.languages || [], String),
        hardwareConcurrency: Number(navigator.hardwareConcurrency || 0),
        devicePixelRatio: Number(window.devicePixelRatio || 1),
        screenWidth: screen.width, screenHeight: screen.height, availHeight: screen.availHeight,
        webglVendor, webglRenderer,
        iframeAvailable: false, iframeWebdriverClean: false, workerConsistent: null,
    };

    const frame = document.createElement('iframe');
    try {
        frame.hidden = true;
        document.documentElement.appendChild(frame);
        const child = frame.contentWindow?.navigator;
        if (child) {
            result.iframeWebdriverClean = child.webdriver === false;
            result.iframeAvailable = true;
        }
    } catch {
        // An inaccessible frame is unverified.
    } finally {
        frame.remove();
    }

    function sampleWorker() {
        const renderer = typeof OffscreenCanvas === 'function'
            ? graphics(new OffscreenCanvas(1, 1))[1] : '';
        postMessage({
            webdriver: Boolean(navigator.webdriver),
            platform: navigator.platform,
            cores: navigator.hardwareConcurrency,
            renderer,
        });
    }

    let worker, url, timer;
    try {
        const blob = new Blob([graphics.toString(), '\n(', sampleWorker.toString(), ')();'],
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
            const same = sample.platform === result.platform
                && sample.cores === result.hardwareConcurrency && sample.webdriver === result.webdriver;
            result.workerConsistent = same && (!webglRenderer || !sample.renderer)
                ? null : same && sample.renderer === webglRenderer;
        }
    } catch {
        // CSP and engines without blob workers must leave this result unknown.
    } finally {
        clearTimeout(timer);
        worker?.terminate();
        if (url) URL.revokeObjectURL(url);
    }
    return result;
})();
