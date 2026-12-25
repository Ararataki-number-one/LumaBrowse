import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { execFileSync, spawn } from 'node:child_process';
import { chromium } from 'playwright';

const ROOT = path.resolve(import.meta.dirname, '..');
const OUT_DIR = path.join(ROOT, 'artifacts', 'v2.3.0-ecosystem');
fs.mkdirSync(OUT_DIR, { recursive: true });

function parseArgs() {
  const args = process.argv.slice(2);
  let exePath = path.join(os.tmpdir(), 'LumaBrowse-v23-qa', 'LumaBrowse.exe');
  for (let i = 0; i < args.length; i++) {
    if (args[i] === '--exe' && args[i + 1]) exePath = args[++i];
  }
  return { exePath };
}

function getFreePort() {
  return new Promise((resolve, reject) => {
    const srv = net.createServer();
    srv.listen(0, '127.0.0.1', () => {
      const addr = srv.address();
      srv.close(() => resolve(addr.port));
    });
    srv.on('error', reject);
  });
}

function httpGetText(url) {
  return new Promise((resolve, reject) => {
    const req = http.get(url, (res) => {
      let data = '';
      res.on('data', (chunk) => (data += chunk));
      res.on('end', () => resolve({ status: res.statusCode, body: data }));
    });
    req.on('error', reject);
    req.setTimeout(3000, () => req.destroy(new Error('timeout')));
  });
}

async function waitForHttp(url, timeoutMs = 30000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const res = await httpGetText(url);
      if (res.status && res.status >= 200 && res.status < 500) return res;
    } catch {
      // retry
    }
    await new Promise((r) => setTimeout(r, 200));
  }
  throw new Error(`Timed out waiting for ${url}`);
}

function rawHttpRequest(port, rawReq) {
  return new Promise((resolve, reject) => {
    const sock = net.createConnection({ host: '127.0.0.1', port }, () => {
      sock.write(rawReq);
    });
    let buf = '';
    sock.on('data', (d) => (buf += d.toString('utf8')));
    sock.on('end', () => {
      const [head = '', body = ''] = buf.split('\r\n\r\n');
      const statusLine = head.split('\r\n')[0] || '';
      const status = Number(statusLine.split(' ')[1] || 0);
      resolve({ status, head, body });
    });
    sock.on('error', reject);
    sock.setTimeout(5000, () => sock.destroy(new Error('timeout')));
  });
}

// Pure-Node STORE ZIP + CRX3 builder (zero dependencies)
function crc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i++) {
    c ^= buf[i];
    for (let k = 0; k < 8; k++) c = (c >>> 1) ^ (0xedb88320 & -(c & 1));
  }
  return (c ^ 0xffffffff) >>> 0;
}

function buildStoreZip(entries) {
  const locals = [];
  const centrals = [];
  let offset = 0;
  for (const { name, content } of entries) {
    const nameBuf = Buffer.from(name, 'utf8');
    const dataBuf = Buffer.isBuffer(content) ? content : Buffer.from(content, 'utf8');
    const crc = crc32(dataBuf);

    const lh = Buffer.alloc(30 + nameBuf.length);
    lh.writeUInt32LE(0x04034b50, 0);
    lh.writeUInt16LE(20, 4);
    lh.writeUInt16LE(0, 6);
    lh.writeUInt16LE(0, 8); // STORE
    lh.writeUInt16LE(0, 10);
    lh.writeUInt16LE(0, 12);
    lh.writeUInt32LE(crc, 14);
    lh.writeUInt32LE(dataBuf.length, 18);
    lh.writeUInt32LE(dataBuf.length, 22);
    lh.writeUInt16LE(nameBuf.length, 26);
    lh.writeUInt16LE(0, 28);
    nameBuf.copy(lh, 30);

    const ch = Buffer.alloc(46 + nameBuf.length);
    ch.writeUInt32LE(0x02014b50, 0);
    ch.writeUInt16LE(20, 4);
    ch.writeUInt16LE(20, 6);
    ch.writeUInt16LE(0, 8);
    ch.writeUInt16LE(0, 10);
    ch.writeUInt16LE(0, 12);
    ch.writeUInt16LE(0, 14);
    ch.writeUInt32LE(crc, 16);
    ch.writeUInt32LE(dataBuf.length, 20);
    ch.writeUInt32LE(dataBuf.length, 24);
    ch.writeUInt16LE(nameBuf.length, 28);
    ch.writeUInt16LE(0, 30);
    ch.writeUInt16LE(0, 32);
    ch.writeUInt16LE(0, 34);
    ch.writeUInt16LE(0, 36);
    ch.writeUInt32LE(0, 38);
    ch.writeUInt32LE(offset, 42);
    nameBuf.copy(ch, 46);

    locals.push(lh, dataBuf);
    centrals.push(ch);
    offset += lh.length + dataBuf.length;
  }
  const cdBuf = Buffer.concat(centrals);
  const eocd = Buffer.alloc(22);
  eocd.writeUInt32LE(0x06054b50, 0);
  eocd.writeUInt16LE(0, 4);
  eocd.writeUInt16LE(0, 6);
  eocd.writeUInt16LE(entries.length, 8);
  eocd.writeUInt16LE(entries.length, 10);
  eocd.writeUInt32LE(cdBuf.length, 12);
  eocd.writeUInt32LE(offset, 16);
  eocd.writeUInt16LE(0, 20);
  return Buffer.concat([...locals, cdBuf, eocd]);
}

function buildCrx3(zipBuf) {
  const hdr = Buffer.alloc(14);
  hdr.write('Cr24', 0, 'ascii');
  hdr.writeUInt32LE(3, 4);
  hdr.writeUInt32LE(2, 8);
  hdr[12] = 0x11;
  hdr[13] = 0x22;
  return Buffer.concat([hdr, zipBuf]);
}

// Local Echo + Cookie verification HTTP server
function startEchoServer() {
  const hits = [];
  const server = http.createServer((req, res) => {
    const cookieHeader = req.headers.cookie || '';
    const viaHeader = req.headers['x-luma-via'] || '';
    hits.push({ url: req.url, cookie: cookieHeader, via: viaHeader });
    res.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8', 'Cache-Control': 'no-store' });
    res.end(
      `<!doctype html><html><head><title>LumaEcho ${req.url}</title></head><body>` +
        `<div id="path">${req.url}</div>` +
        `<div id="req-cookie">${cookieHeader}</div>` +
        `<div id="req-via">${viaHeader}</div>` +
        `<div id="doc-cookie"></div>` +
        `<script>document.getElementById('doc-cookie').textContent = document.cookie;</script>` +
        `</body></html>`
    );
  });
  return new Promise((resolve) => {
    server.listen(0, '127.0.0.1', () => {
      resolve({ server, port: server.address().port, hits });
    });
  });
}

// Strict HTTP Basic Auth proxy server (rejects missing/wrong credentials with 407!)
function startAuthHttpProxy(expectedUser, expectedPass) {
  const expectedAuth = 'Basic ' + Buffer.from(`${expectedUser}:${expectedPass}`).toString('base64');
  const stats = { authedRequests: 0, rejectedRequests: 0 };
  const server = http.createServer((req, res) => {
    if (req.headers['proxy-authorization'] !== expectedAuth) {
      stats.rejectedRequests += 1;
      res.writeHead(407, { 'Proxy-Authenticate': 'Basic realm="LumaTest"' });
      res.end('Proxy Auth Required');
      return;
    }
    stats.authedRequests += 1;
    const targetUrl = new URL(req.url);
    const fwdHeaders = { ...req.headers, 'x-luma-via': 'HTTP-AUTH-OK' };
    delete fwdHeaders['proxy-authorization'];
    const proxyReq = http.request(
      {
        hostname: targetUrl.hostname,
        port: targetUrl.port || 80,
        path: targetUrl.pathname + targetUrl.search,
        method: req.method,
        headers: fwdHeaders,
      },
      (proxyRes) => {
        res.writeHead(proxyRes.statusCode || 200, proxyRes.headers);
        proxyRes.pipe(res);
      }
    );
    proxyReq.on('error', (e) => {
      res.writeHead(502);
      res.end(String(e));
    });
    req.pipe(proxyReq);
  });
  server.on('connect', (req, clientSock, head) => {
    if (req.headers['proxy-authorization'] !== expectedAuth) {
      stats.rejectedRequests += 1;
      clientSock.write('HTTP/1.1 407 Proxy Authentication Required\r\n\r\n');
      clientSock.end();
      return;
    }
    stats.authedRequests += 1;
    const [host, portStr] = req.url.split(':');
    const upstream = net.connect(Number(portStr), host, () => {
      clientSock.write('HTTP/1.1 200 Connection Established\r\n\r\n');
      if (head?.length) upstream.write(head);
      upstream.pipe(clientSock);
      clientSock.pipe(upstream);
    });
    upstream.on('error', () => clientSock.end());
  });
  return new Promise((resolve) => {
    server.listen(0, '127.0.0.1', () => resolve({ server, port: server.address().port, stats }));
  });
}

// Strict RFC 1928 + RFC 1929 SOCKS5 Username/Password Auth proxy server
function startAuthSocks5Proxy(expectedUser, expectedPass) {
  const stats = { authedConnections: 0, rejectedConnections: 0 };
  const server = net.createServer((sock) => {
    let stage = 0;
    let buf = Buffer.alloc(0);
    const onData = (chunk) => {
      buf = Buffer.concat([buf, chunk]);
      if (stage === 0) {
        if (buf.length < 2) return;
        const nMethods = buf[1];
        if (buf.length < 2 + nMethods) return;
        const methods = buf.subarray(2, 2 + nMethods);
        buf = buf.subarray(2 + nMethods);
        if (!methods.includes(0x02)) {
          stats.rejectedConnections += 1;
          sock.end(Buffer.from([0x05, 0xff]));
          return;
        }
        sock.write(Buffer.from([0x05, 0x02]));
        stage = 1;
      }
      if (stage === 1) {
        if (buf.length < 2) return;
        const ulen = buf[1];
        if (buf.length < 3 + ulen) return;
        const plen = buf[2 + ulen];
        if (buf.length < 3 + ulen + plen) return;
        const user = buf.subarray(2, 2 + ulen).toString('utf8');
        const pass = buf.subarray(3 + ulen, 3 + ulen + plen).toString('utf8');
        buf = buf.subarray(3 + ulen + plen);
        if (user !== expectedUser || pass !== expectedPass) {
          stats.rejectedConnections += 1;
          sock.end(Buffer.from([0x01, 0x01]));
          return;
        }
        sock.write(Buffer.from([0x01, 0x00]));
        stage = 2;
      }
      if (stage === 2) {
        if (buf.length < 4) return;
        const atyp = buf[3];
        let host = '';
        let pos = 4;
        if (atyp === 1) {
          if (buf.length < 10) return;
          host = `${buf[4]}.${buf[5]}.${buf[6]}.${buf[7]}`;
          pos = 8;
        } else if (atyp === 3) {
          if (buf.length < 5) return;
          const dlen = buf[4];
          if (buf.length < 5 + dlen + 2) return;
          host = buf.subarray(5, 5 + dlen).toString('utf8');
          pos = 5 + dlen;
        } else {
          sock.end(Buffer.from([0x05, 0x08, 0x00, 0x01, 0, 0, 0, 0, 0, 0]));
          return;
        }
        const port = buf.readUInt16BE(pos);
        const rest = buf.subarray(pos + 2);
        sock.off('data', onData);
        stage = 3;
        const upstream = net.connect(port, host, () => {
          stats.authedConnections += 1;
          sock.write(Buffer.from([0x05, 0x00, 0x00, 0x01, 127, 0, 0, 1, 0, 0]));
          if (rest.length) upstream.write(rest);
          sock.pipe(upstream);
          upstream.pipe(sock);
        });
        upstream.on('error', () => sock.end());
      }
    };
    sock.on('data', onData);
    sock.on('error', () => {});
  });
  return new Promise((resolve) => {
    server.listen(0, '127.0.0.1', () => resolve({ server, port: server.address().port, stats }));
  });
}

function startForegroundWatcher() {
  const watchScript = path.join(ROOT, 'tests', 'Watch-Foreground.ps1');
  const proc = spawn(
    'powershell.exe',
    ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', watchScript],
    { stdio: ['pipe', 'pipe', 'pipe'], windowsHide: true }
  );
  let output = '';
  let resolved = false;
  const ready = new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error('Watch-Foreground.ps1 ready timeout')), 10000);
    proc.stdout.on('data', (chunk) => {
      output += chunk.toString('utf8');
      if (!resolved && output.includes('ready')) {
        resolved = true;
        clearTimeout(timer);
        resolve();
      }
    });
    proc.on('error', (err) => {
      clearTimeout(timer);
      reject(err);
    });
  });
  return {
    ready,
    async stopAndCount(trackedPids) {
      proc.stdin.write('stop\n');
      proc.stdin.end();
      await new Promise((resolve) => proc.once('exit', resolve));
      const pidSet = new Set(trackedPids.filter(Boolean).map(String));
      const matches = [];
      for (const line of output.split(/\r?\n/)) {
        const parts = line.trim().split(/\s+/);
        if (parts.length >= 2 && (pidSet.has(parts[0]) || pidSet.has(parts[1]))) {
          matches.push(line.trim());
        }
      }
      return { count: matches.length, matches };
    },
  };
}

function getProcessCommandLine(pid) {
  try {
    return execFileSync(
      'powershell.exe',
      ['-NoProfile', '-Command', `(Get-CimInstance Win32_Process -Filter "ProcessId = ${pid}").CommandLine`],
      { encoding: 'utf8', windowsHide: true }
    ).trim();
  } catch {
    return '';
  }
}

function getClipboardText() {
  return execFileSync('powershell.exe', ['-NoProfile', '-Command', 'Get-Clipboard -Raw'], {
    encoding: 'utf8',
    windowsHide: true,
  }).trim();
}

function runLumactlCli(lumactlPath, dataDir, args) {
  const out = execFileSync(lumactlPath, ['--data-dir', dataDir, ...args], {
    encoding: 'utf8',
    windowsHide: true,
    timeout: 25000,
  });
  return JSON.parse(out.trim());
}

function runLumactlMcpSession(lumactlPath, dataDir, requests) {
  return new Promise((resolve, reject) => {
    const proc = spawn(lumactlPath, ['--data-dir', dataDir, 'mcp'], {
      stdio: ['pipe', 'pipe', 'pipe'],
      windowsHide: true,
    });
    let stdout = '';
    let stderr = '';
    const responses = [];
    let idx = 0;

    const sendNext = () => {
      if (idx < requests.length) {
        proc.stdin.write(JSON.stringify(requests[idx++]) + '\n');
      } else {
        proc.stdin.end();
      }
    };

    proc.stdout.on('data', (chunk) => {
      stdout += chunk.toString('utf8');
      const lines = stdout.split(/\r?\n/);
      stdout = lines.pop() || '';
      for (const line of lines) {
        if (!line.trim()) continue;
        responses.push(JSON.parse(line));
        sendNext();
      }
    });
    proc.stderr.on('data', (c) => (stderr += c.toString('utf8')));
    proc.on('error', reject);
    proc.on('exit', (code) => {
      if (code !== 0) reject(new Error(`lumactl mcp exited ${code}: ${stderr}`));
      else resolve(responses);
    });
    sendNext();
  });
}

async function attachWebView(cdpPort) {
  await waitForHttp(`http://127.0.0.1:${cdpPort}/json/version`, 30000);
  for (let i = 0; i < 40; i++) {
    try {
      const res = await httpGetText(`http://127.0.0.1:${cdpPort}/json/list`);
      const list = JSON.parse(res.body);
      if (Array.isArray(list) && list.some((t) => t.type === 'page' && t.url && t.url !== 'about:blank')) break;
    } catch {}
    await new Promise((r) => setTimeout(r, 200));
  }
  const browser = await chromium.connectOverCDP(`http://127.0.0.1:${cdpPort}`);
  for (let i = 0; i < 30; i++) {
    for (const ctx of browser.contexts()) {
      for (const p of ctx.pages()) {
        if (p.url() && p.url() !== 'about:blank') return { browser, page: p };
      }
    }
    await new Promise((r) => setTimeout(r, 200));
  }
  return { browser, page: browser.contexts()[0].pages()[0] };
}

async function tauriInvoke(page, cmd, args = {}) {
  return page.evaluate(({ c, a }) => window.__TAURI_INTERNALS__.invoke(c, a), { c: cmd, a: args });
}

async function waitRunningSession(page, profileId, timeoutMs = 15000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    const b = await tauriInvoke(page, 'get_bootstrap_state');
    const sess = (b.running || []).find((r) => r.profileId === profileId);
    if (sess?.pid && sess?.cdpPort) return sess;
    await new Promise((r) => setTimeout(r, 250));
  }
  throw new Error(`Timed out waiting for running session of profile #${profileId}`);
}

async function main() {
  const { exePath } = parseArgs();
  const lumactlPath = path.join(path.dirname(exePath), 'lumactl.exe');
  if (!fs.existsSync(exePath) || !fs.existsSync(lumactlPath)) {
    throw new Error(`Missing binaries: ${exePath} / ${lumactlPath}`);
  }

  const workDir = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-v23-eco-'));
  const dataDir = path.join(workDir, 'data');
  fs.mkdirSync(dataDir, { recursive: true });

  const echo = await startEchoServer();
  const httpProxy = await startAuthHttpProxy('httpuser', 'HttpPass_99');
  const socksProxy = await startAuthSocks5Proxy('socksuser', 'SocksPass_88');
  console.log(`Test servers: echo=${echo.port} httpAuth=${httpProxy.port} socks5Auth=${socksProxy.port}`);

  const report = {
    startedAt: new Date().toISOString(),
    exePath,
    trackedPids: [],
    loops: {},
    screenshots: [],
    consoleErrors: [],
    pageErrors: [],
    foregroundActivations: null,
  };

  const watcher = startForegroundWatcher();
  await watcher.ready;

  const cdpPort = await getFreePort();
  const appProc = spawn(exePath, [], {
    cwd: path.dirname(exePath),
    env: {
      ...process.env,
      LUMA_TEST_BACKGROUND: '1',
      LUMA_TEST_CDP_PORT: String(cdpPort),
      LUMA_DATA_DIR: dataDir,
    },
    stdio: 'pipe',
    windowsHide: true,
  });
  report.trackedPids.push(appProc.pid);

  let appBrowser = null;

  try {
    const attached = await attachWebView(cdpPort);
    appBrowser = attached.browser;
    const page = attached.page;
    page.on('console', (m) => {
      if (m.type() === 'error') report.consoleErrors.push(m.text());
    });
    page.on('pageerror', (e) => report.pageErrors.push(String(e)));

    await page.waitForSelector('.luma-shell', { timeout: 25000 });
    await page.waitForTimeout(450);

    const boot0 = await tauriInvoke(page, 'get_bootstrap_state');
    const cr = (boot0.detectedEngines || []).find((e) => e.family === 'chromium');
    if (!cr?.available || !cr.isFingerprintPatched) {
      throw new Error(`Expected Fingerprint-Chromium 148 active #1, got: ${JSON.stringify(cr)}`);
    }

    // Create a second profile for extension testing
    const fp2 = await tauriInvoke(page, 'generate_fingerprint', {
      os: 'windows',
      current: null,
      scope: 'all',
      alignKernelMajor: '148',
    });
    const [profile2Id] = await tauriInvoke(page, 'save_profile', {
      id: 0,
      config: {
        ...boot0.prefs.quick,
        name: '扩展与代理实测窗口 02',
        note: 'v2.3 生态闭环测试',
        tags: ['Eco'],
        runtime: 'chromium',
        proxy: '',
        bridgeAlways: true,
        home: '',
        pages: [],
        fingerprint: fp2,
      },
      count: 1,
    });

    // =========================================================================
    // LOOP 1: LIVE CDP COOKIES + OFFLINE DPAPI STAGED COOKIE INJECTION
    // =========================================================================
    console.log('Loop 1/7: Offline DPAPI Staged Cookie + Live CDP Cookie Import/Export/Clear...');
    const offlineJson = JSON.stringify([
      {
        name: 'luma_offline',
        value: 'OfflineSecretVal99',
        domain: '127.0.0.1',
        path: '/',
        httpOnly: false,
        secure: false,
        sameSite: 'lax',
      },
    ]);
    await tauriInvoke(page, 'import_profile_cookies', {
      profileId: 1,
      rawText: offlineJson,
      defaultDomain: '127.0.0.1',
    });
    const pendingView = await tauriInvoke(page, 'list_profile_cookies', { profileId: 1 });
    if (pendingView.live !== false || pendingView.count !== 1) {
      throw new Error(`Expected 1 offline staged cookie, got: ${JSON.stringify(pendingView)}`);
    }
    if (JSON.stringify(pendingView).includes('OfflineSecretVal99')) {
      throw new Error('SECURITY VIOLATION: Plaintext cookie leaked in list_profile_cookies!');
    }

    // Launch Profile #1 and verify offline staged cookie was auto-injected via CDP!
    await tauriInvoke(page, 'open_profile', { id: 1 });
    const sess1 = await waitRunningSession(page, 1);
    report.trackedPids.push(sess1.pid);
    await waitForHttp(`http://127.0.0.1:${sess1.cdpPort}/json/version`, 25000);
    // Give CDP worker a moment to inject pending cookies
    await new Promise((r) => setTimeout(r, 1500));

    const profBrowser1 = await chromium.connectOverCDP(`http://127.0.0.1:${sess1.cdpPort}`);
    try {
      const p1 = await profBrowser1.contexts()[0].newPage();
      await p1.goto(`http://127.0.0.1:${echo.port}/cookie-offline`, { waitUntil: 'domcontentloaded' });
      const offlineEcho = await p1.evaluate(() => ({
        reqCookie: document.getElementById('req-cookie')?.textContent || '',
        docCookie: document.getElementById('doc-cookie')?.textContent || '',
      }));
      if (!offlineEcho.reqCookie.includes('luma_offline=OfflineSecretVal99') || !offlineEcho.docCookie.includes('luma_offline=OfflineSecretVal99')) {
        throw new Error(`Offline staged cookie not injected into Chromium 148! got: ${JSON.stringify(offlineEcho)}`);
      }

      // Now open ProfileDetailDrawer -> Accounts & Cookie tab -> test UI Cookie Import Modal + Live Preview!
      await page.click('[data-testid="inspect-profile-btn-1"]');
      await page.waitForSelector('[data-testid="profile-detail-drawer"]', { timeout: 6000 });
      await page.locator('[data-testid="profile-detail-drawer"] button', { hasText: '账号与 Cookie' }).click();
      await page.waitForSelector('[data-testid="drawer-cookie-import-btn"]', { timeout: 6000 });
      await page.click('[data-testid="drawer-cookie-import-btn"]');
      await page.waitForSelector('[data-testid="cookie-import-modal"]', { timeout: 5000 });
      await page.fill('[data-testid="cookie-import-domain-input"]', '127.0.0.1');
      await page.fill('[data-testid="cookie-import-textarea"]', 'luma_live=LiveSecretVal77; theme_pref=darkmode');
      await page.waitForSelector('[data-testid="cookie-import-preview"]', { timeout: 5000 });
      await page.waitForTimeout(250);
      const shotCkPreview = path.join(OUT_DIR, '01-cookie-import-preview.png');
      await page.screenshot({ path: shotCkPreview });
      report.screenshots.push(shotCkPreview);
      await page.locator('[data-testid="cookie-import-modal"] button', { hasText: '确认导入' }).click();
      await page.waitForTimeout(600);

      // Verify UI DOM shows live CDP badge + masked values, ZERO plaintext secrets!
      const drawerCookieDom = await page.evaluate(() => document.querySelector('[data-testid="profile-detail-drawer"]')?.innerText || '');
      if (drawerCookieDom.includes('LiveSecretVal77') || drawerCookieDom.includes('OfflineSecretVal99')) {
        throw new Error('SECURITY VIOLATION: Plaintext cookie leaked into Drawer DOM!');
      }
      const shotCkLive = path.join(OUT_DIR, '02-cookies-live-drawer.png');
      await page.screenshot({ path: shotCkLive });
      report.screenshots.push(shotCkLive);

      // Verify live imported cookie takes effect on HTTP server & document.cookie!
      await p1.goto(`http://127.0.0.1:${echo.port}/cookie-live`, { waitUntil: 'domcontentloaded' });
      const liveEcho = await p1.evaluate(() => ({
        reqCookie: document.getElementById('req-cookie')?.textContent || '',
        docCookie: document.getElementById('doc-cookie')?.textContent || '',
      }));
      if (!liveEcho.reqCookie.includes('luma_live=LiveSecretVal77')) {
        throw new Error(`Live imported cookie missing in HTTP Cookie header! got: ${JSON.stringify(liveEcho)}`);
      }

      // Export JSON & Netscape to temp files and verify content
      const expJsonPath = path.join(workDir, 'cookies-export.json');
      const expCount = await tauriInvoke(page, 'export_profile_cookies', {
        profileId: 1,
        format: 'json',
        destPath: expJsonPath,
      });
      const expBody = fs.readFileSync(expJsonPath, 'utf8');
      if (expCount < 2 || !expBody.includes('luma_live')) {
        throw new Error(`Cookie export failed: count=${expCount}`);
      }

      // Clear cookies and verify page side drops to empty!
      await tauriInvoke(page, 'clear_profile_cookies', { profileId: 1 });
      await p1.goto(`http://127.0.0.1:${echo.port}/cookie-cleared`, { waitUntil: 'domcontentloaded' });
      const clearedEcho = await p1.evaluate(() => ({
        reqCookie: document.getElementById('req-cookie')?.textContent || '',
        docCookie: document.getElementById('doc-cookie')?.textContent || '',
      }));
      if (clearedEcho.reqCookie.includes('luma_live') || clearedEcho.docCookie.includes('luma_live')) {
        throw new Error(`Cleared cookies still present! got: ${JSON.stringify(clearedEcho)}`);
      }

      await page.click('[data-testid="sheet-close"]');
      await page.waitForTimeout(250);
      report.loops.loop1_cookies = {
        offlineInjected: true,
        liveHeaderImported: true,
        exportedCount: expCount,
        clearedVerified: true,
        domZeroPlaintext: true,
      };
    } finally {
      await profBrowser1.close().catch(() => {});
      await tauriInvoke(page, 'close_profile', { id: 1 }).catch(() => {});
      await new Promise((r) => setTimeout(r, 600));
    }
    console.log('Loop 1 PASSED:', JSON.stringify(report.loops.loop1_cookies));

    // =========================================================================
    // LOOP 2: EXTENSION HUB (FOLDER + CRX3 + ZIPSLIP REJECT + REAL CHROMIUM 148 MV3)
    // =========================================================================
    console.log('Loop 2/7: Extension Hub (Folder + CRX3 + ZipSlip + Real Chromium 148 MV3 execution)...');
    const manifestJson = JSON.stringify({
      manifest_version: 3,
      name: 'LumaVerify MV3 Helper',
      version: '2.3.0',
      description: 'Real-machine MV3 content script verification extension',
      content_scripts: [
        {
          matches: ['http://127.0.0.1/*'],
          js: ['content.js'],
          run_at: 'document_end',
        },
      ],
    });
    const contentJs = `document.documentElement.dataset.lumaExt = "loaded"; document.documentElement.dataset.lumaExtVersion = "2.3.0";`;

    // 2a. Unpacked folder fixture
    const extFolderDir = path.join(workDir, 'ext-folder-src');
    fs.mkdirSync(extFolderDir, { recursive: true });
    fs.writeFileSync(path.join(extFolderDir, 'manifest.json'), manifestJson, 'utf8');
    fs.writeFileSync(path.join(extFolderDir, 'content.js'), contentJs, 'utf8');
    const folderExt = await tauriInvoke(page, 'import_extension_folder', {
      folderPath: extFolderDir,
      group: '目录插件',
      copy: true,
    });

    // 2b. Valid CRX3 fixture
    const validZip = buildStoreZip([
      { name: 'manifest.json', content: manifestJson.replace('LumaVerify MV3 Helper', 'LumaVerify CRX3 MV3') },
      { name: 'content.js', content: contentJs },
    ]);
    const validCrxPath = path.join(workDir, 'luma-valid.crx');
    fs.writeFileSync(validCrxPath, buildCrx3(validZip));
    const crxExt = await tauriInvoke(page, 'import_extension_crx', {
      crxPath: validCrxPath,
      group: 'CRX3 运营插件',
    });

    // 2c. Malicious ZipSlip CRX3 fixture (MUST be rejected!)
    const evilZip = buildStoreZip([
      { name: '../../evil.txt', content: 'pwned' },
      { name: 'manifest.json', content: manifestJson },
    ]);
    const evilCrxPath = path.join(workDir, 'luma-zipslip.crx');
    fs.writeFileSync(evilCrxPath, buildCrx3(evilZip));
    let zipSlipRejected = false;
    try {
      await tauriInvoke(page, 'import_extension_crx', { crxPath: evilCrxPath, group: 'bad' });
    } catch {
      zipSlipRejected = true;
    }
    if (!zipSlipRejected) {
      throw new Error('SECURITY VIOLATION: Malicious ZipSlip CRX3 was NOT rejected!');
    }

    // 2d. Batch mount CRX3 extension to Profile #2 via ExtensionsPage UI Modal!
    await page.click('[data-nav="extensions"]');
    await page.waitForSelector(`[data-testid="mount-ext-btn-${crxExt.id}"]`, { timeout: 8000 });
    await page.click(`[data-testid="mount-ext-btn-${crxExt.id}"]`);
    await page.waitForSelector('[data-testid="mount-ext-modal"]', { timeout: 5000 });
    await page.click(`[data-testid="mount-ext-profile-${profile2Id}"]`);
    await page.waitForTimeout(250);
    const shotExtMount = path.join(OUT_DIR, '03-extensions-batch-mount.png');
    await page.screenshot({ path: shotExtMount });
    report.screenshots.push(shotExtMount);
    await page.locator('[role="dialog"] button', { hasText: '保存挂载' }).click();
    await page.waitForTimeout(500);
    const shotExtPage = path.join(OUT_DIR, '04-extensions-page.png');
    await page.screenshot({ path: shotExtPage });
    report.screenshots.push(shotExtPage);

    // 2e. Launch REAL Fingerprint-Chromium 148 for Profile #2 and verify MV3 content script ACTUALLY EXECUTES!
    await tauriInvoke(page, 'open_profile', { id: profile2Id });
    const sess2 = await waitRunningSession(page, profile2Id);
    report.trackedPids.push(sess2.pid);
    await waitForHttp(`http://127.0.0.1:${sess2.cdpPort}/json/version`, 25000);
    const profBrowser2 = await chromium.connectOverCDP(`http://127.0.0.1:${sess2.cdpPort}`);
    let extDataset = null;
    try {
      const p2 = await profBrowser2.contexts()[0].newPage();
      await p2.goto(`http://127.0.0.1:${echo.port}/ext-check`, { waitUntil: 'load' });
      await p2.waitForTimeout(800);
      extDataset = await p2.evaluate(() => ({
        lumaExt: document.documentElement.dataset.lumaExt || '',
        lumaExtVersion: document.documentElement.dataset.lumaExtVersion || '',
      }));
      if (extDataset.lumaExt !== 'loaded') {
        throw new Error(`MV3 CRX3 extension did NOT execute inside Fingerprint-Chromium 148! dataset=${JSON.stringify(extDataset)}`);
      }
    } finally {
      await profBrowser2.close().catch(() => {});
      await tauriInvoke(page, 'close_profile', { id: profile2Id }).catch(() => {});
      await new Promise((r) => setTimeout(r, 600));
    }
    report.loops.loop2_extensions = {
      folderExtId: folderExt.id,
      crxExtId: crxExt.id,
      zipSlipRejected,
      realChromium148Mv3Executed: extDataset,
    };
    console.log('Loop 2 PASSED:', JSON.stringify(report.loops.loop2_extensions));

    // =========================================================================
    // LOOP 3: REAL HTTP BASIC AUTH + RFC 1929 SOCKS5 AUTH + ZERO-RESTART HOT-SWAP
    // =========================================================================
    console.log('Loop 3/7: Real HTTP Auth + RFC 1929 SOCKS5 Auth ProxyBridge + Zero-Restart Hot-Swap...');
    const curBoot3 = await tauriInvoke(page, 'get_bootstrap_state');
    const p1Obj = curBoot3.profiles.find((p) => p.id === 1);
    await tauriInvoke(page, 'save_profile', {
      id: 1,
      config: {
        ...p1Obj.config,
        proxy: `http://httpuser:HttpPass_99@127.0.0.1:${httpProxy.port}`,
        bridgeAlways: true,
      },
      count: 1,
    });
    await tauriInvoke(page, 'open_profile', { id: 1 });
    const sess3 = await waitRunningSession(page, 1);
    report.trackedPids.push(sess3.pid);
    await waitForHttp(`http://127.0.0.1:${sess3.cdpPort}/json/version`, 25000);

    // Check secret hygiene across process command line, public_snapshot.json, and Manager DOM!
    const cmdLine3 = getProcessCommandLine(sess3.pid);
    const snapText3 = fs.readFileSync(path.join(dataDir, 'public_snapshot.json'), 'utf8');
    const mgrDom3 = await page.evaluate(() => document.body.innerText);
    if (cmdLine3.includes('HttpPass_99') || snapText3.includes('HttpPass_99') || mgrDom3.includes('HttpPass_99')) {
      throw new Error('SECURITY VIOLATION: HTTP proxy password leaked to CLI, public_snapshot.json, or DOM!');
    }

    const profBrowser3 = await chromium.connectOverCDP(`http://127.0.0.1:${sess3.cdpPort}`);
    try {
      const p3 = await profBrowser3.contexts()[0].newPage();
      await p3.goto(`http://127.0.0.1:${echo.port}/via-http-auth`, { waitUntil: 'domcontentloaded' });
      const via1 = await p3.evaluate(() => document.getElementById('req-via')?.textContent || '');
      if (httpProxy.stats.authedRequests < 1 || via1 !== 'HTTP-AUTH-OK') {
        throw new Error(`Traffic did NOT pass authenticated HTTP proxy! stats=${JSON.stringify(httpProxy.stats)} via=${via1}`);
      }

      // ZERO-RESTART HOT-SWAP to RFC 1929 Authenticated SOCKS5 Proxy!
      const swapSnap = await tauriInvoke(page, 'hot_swap_proxy', {
        profileId: 1,
        proxyOrRouteId: `socks5://socksuser:SocksPass_88@127.0.0.1:${socksProxy.port}`,
        isRouteId: false,
      });
      if (swapSnap.mode !== 'socks5') {
        throw new Error(`Expected hot-swap to socks5, got: ${JSON.stringify(swapSnap)}`);
      }
      await p3.goto(`http://127.0.0.1:${echo.port}/via-socks5-auth`, { waitUntil: 'domcontentloaded' });
      const finalBridgeSnap = await tauriInvoke(page, 'get_bridge_snapshot', { profileId: 1 });
      const snapTextAfterSwap = fs.readFileSync(path.join(dataDir, 'public_snapshot.json'), 'utf8');
      if (socksProxy.stats.authedConnections < 1) {
        throw new Error(`Traffic did NOT pass RFC 1929 SOCKS5 auth proxy! stats=${JSON.stringify(socksProxy.stats)}`);
      }
      if (snapTextAfterSwap.includes('SocksPass_88')) {
        throw new Error('SECURITY VIOLATION: SOCKS5 password leaked to public_snapshot.json!');
      }
      if (finalBridgeSnap.bytesDown <= 0 || finalBridgeSnap.connections < 2) {
        throw new Error(`Bridge counters did not increment: ${JSON.stringify(finalBridgeSnap)}`);
      }
      report.loops.loop3_authProxyHotSwap = {
        httpAuthedRequests: httpProxy.stats.authedRequests,
        httpViaHeader: via1,
        socks5AuthedConnections: socksProxy.stats.authedConnections,
        bridgeConnections: finalBridgeSnap.connections,
        bridgeBytesDown: finalBridgeSnap.bytesDown,
        zeroSecretLeakCliSnapDom: true,
      };
    } finally {
      await profBrowser3.close().catch(() => {});
      await tauriInvoke(page, 'close_profile', { id: 1 }).catch(() => {});
      await new Promise((r) => setTimeout(r, 600));
    }
    console.log('Loop 3 PASSED:', JSON.stringify(report.loops.loop3_authProxyHotSwap));

    // =========================================================================
    // LOOP 4: LOSSLESS v1.2 MIGRATION (webview2 -> chromium, camoufox -> camoucat)
    // =========================================================================
    console.log('Loop 4/7: Lossless LumaBrowse v1.2 Migration...');
    const v12JsonPath = path.join(workDir, 'v12-profiles.json');
    fs.writeFileSync(
      v12JsonPath,
      JSON.stringify(
        {
          groups: ['跨境老店组'],
          profiles: [
            {
              id: 101,
              name: 'v1.2 旧版日本店',
              group: '跨境老店组',
              note: '原 WebView2 环境',
              runtime: 'webview2',
              proxy: 'http://v12user:V12Secret!@127.0.0.1:8888',
              tags: ['LegacyJP'],
              fingerprint: {
                enabled: true,
                seed: 555666777,
                os: 'windows',
                os_version: '11',
                browser_version: '148',
                timezone_mode: 'custom',
                timezone: 'Asia/Tokyo',
                language_mode: 'custom',
                languages: ['ja-JP', 'ja'],
                webrtc: 'disabled',
              },
            },
            {
              id: 102,
              name: 'v1.2 旧版风控核',
              group: '跨境老店组',
              note: '原 Camoufox 环境',
              runtime: 'camoufox',
              proxy: '',
              tags: ['LegacyGecko'],
              fingerprint: {
                enabled: true,
                seed: 888999000,
                os: 'macos',
                os_version: '15.2',
                timezone_mode: 'custom',
                timezone: 'America/New_York',
              },
            },
          ],
          routes: [
            {
              name: 'v1.2 东京线路',
              address: 'socks5://v12rt:V12RoutePass!@127.0.0.1:1089',
              group: '老代理',
            },
          ],
          accounts: [
            {
              id: 'v12-acc-1',
              profile_id: 101,
              platform: 'Rakuten JP',
              url: 'https://www.rakuten.co.jp/',
              username: 'legacy@shop.jp',
              password: 'V12AccPassword!',
              totp_secret: 'JBSWY3DPEHPK3PXP',
              note: '迁移老账号',
            },
          ],
        },
        null,
        2
      ),
      'utf8'
    );

    await page.click('[data-nav="data"]');
    await page.waitForSelector('[data-testid="data-tab-migrate"]', { timeout: 6000 });
    await page.click('[data-testid="data-tab-migrate"]');
    await page.waitForSelector('[data-testid="v12-path-popover-btn"]', { timeout: 6000 });
    await page.click('[data-testid="v12-path-popover-btn"]');
    await page.waitForSelector('[data-testid="v12-manual-path-input"]', { timeout: 5000 });
    await page.fill('[data-testid="v12-manual-path-input"]', v12JsonPath);
    await page.click('[data-testid="v12-manual-path-submit"]');
    await page.waitForSelector('[data-testid="v12-migration-report"]', { timeout: 8000 });
    await page.waitForTimeout(350);
    const shotV12 = path.join(OUT_DIR, '05-v12-migration-report.png');
    await page.screenshot({ path: shotV12 });
    report.screenshots.push(shotV12);

    const bootAfterV12 = await tauriInvoke(page, 'get_bootstrap_state');
    const migWv2 = bootAfterV12.profiles.find((p) => p.config.name === 'v1.2 旧版日本店');
    const migGecko = bootAfterV12.profiles.find((p) => p.config.name === 'v1.2 旧版风控核');
    if (!migWv2 || migWv2.config.runtime !== 'chromium') {
      throw new Error(`Expected webview2 -> chromium migration, got: ${JSON.stringify(migWv2?.config.runtime)}`);
    }
    if (!migGecko || migGecko.config.runtime !== 'camoucat') {
      throw new Error(`Expected camoufox -> camoucat migration, got: ${JSON.stringify(migGecko?.config.runtime)}`);
    }
    const domAfterV12 = await page.evaluate(() => document.body.innerText);
    if (domAfterV12.includes('V12Secret!') || domAfterV12.includes('V12AccPassword!')) {
      throw new Error('SECURITY VIOLATION: Migrated v1.2 secret leaked to DOM!');
    }
    report.loops.loop4_v12Migration = {
      migratedWebview2ToChromium: migWv2.config.runtime,
      migratedCamoufoxToCamoucat: migGecko.config.runtime,
      totalProfilesAfter: bootAfterV12.profiles.length,
      zeroSecretLeak: true,
    };
    console.log('Loop 4 PASSED:', JSON.stringify(report.loops.loop4_v12Migration));

    // =========================================================================
    // LOOP 5: PER-PROFILE DPAPI ENCRYPTED BACKUP + FIELD DIFF PREVIEW + RESTORE
    // =========================================================================
    console.log('Loop 5/7: Per-Profile DPAPI Encrypted Backup + Field Diff Preview + Exact Restore...');
    const p1BeforeBak = bootAfterV12.profiles.find((p) => p.id === 1);
    const origName = p1BeforeBak.config.name;
    const origNote = p1BeforeBak.config.note;
    const bakPath = path.join(workDir, 'profile-1.lumabak.json');
    await tauriInvoke(page, 'export_profile_backup', {
      profileId: 1,
      destPath: bakPath,
      encrypt: true,
    });
    const bakDisk = fs.readFileSync(bakPath, 'utf8');
    if (bakDisk.includes(origName) || bakDisk.includes('HttpPass_99') || bakDisk.includes('SocksPass_88')) {
      throw new Error('SECURITY VIOLATION: DPAPI encrypted backup contained plaintext profile data!');
    }

    // Mutate Profile #1 to produce visible Before/After diff!
    await tauriInvoke(page, 'inline_update_profile', {
      payload: { id: 1, name: '临时被改动窗口名', note: '临时被改动备注文本' },
    });
    await page.waitForTimeout(300);

    // Open Backup Diff Modal in DataPage UI!
    await page.click('[data-testid="data-tab-backup"]');
    await page.waitForSelector('[data-testid="backup-path-popover-btn"]', { timeout: 5000 });
    await page.click('[data-testid="backup-path-popover-btn"]');
    await page.waitForSelector('[data-testid="backup-manual-path-input"]', { timeout: 5000 });
    await page.fill('[data-testid="backup-manual-path-input"]', bakPath);
    await page.click('[data-testid="backup-manual-path-submit"]');
    await page.waitForSelector('[data-testid="backup-diff-modal"]', { timeout: 8000 });
    await page.waitForTimeout(350);
    const shotDiff = path.join(OUT_DIR, '06-backup-diff-preview.png');
    await page.screenshot({ path: shotDiff });
    report.screenshots.push(shotDiff);

    // Confirm restore in UI Modal!
    await page.locator('[role="dialog"] button', { hasText: '确认覆盖恢复' }).click();
    await page.waitForTimeout(550);
    const bootRestored = await tauriInvoke(page, 'get_bootstrap_state');
    const p1Restored = bootRestored.profiles.find((p) => p.id === 1);
    if (p1Restored.config.name !== origName || p1Restored.config.note !== origNote) {
      throw new Error(`Backup restore mismatch! expected=${origName}/${origNote} got=${p1Restored.config.name}/${p1Restored.config.note}`);
    }
    report.loops.loop5_dpapiBackupDiff = {
      encryptedOnDiskVerified: true,
      diffModalRendered: true,
      restoredName: p1Restored.config.name,
      restoredNote: p1Restored.config.note,
    };
    console.log('Loop 5 PASSED:', JSON.stringify(report.loops.loop5_dpapiBackupDiff));

    // =========================================================================
    // LOOP 6: CONTROL API SECURITY + lumactl.exe CLI + lumactl.exe mcp + ROTATION
    // =========================================================================
    console.log('Loop 6/7: Local Control API + Security Gates + lumactl CLI + MCP JSON-RPC 2.0 + Token Rotation...');
    await page.click('[data-nav="api"]');
    await page.waitForSelector('[data-testid="control-api-switch"]', { timeout: 6000 });
    const apiBefore = await tauriInvoke(page, 'get_control_api_status');
    if (apiBefore.enabled !== false || apiBefore.running !== false) {
      throw new Error(`Expected Control API default OFF, got: ${JSON.stringify(apiBefore)}`);
    }
    // Enable via UI switch (assign an ephemeral port cleanly if default is busy, or click switch!)
    const freeApiPort = await getFreePort();
    await tauriInvoke(page, 'set_control_api_enabled', { enabled: true, port: freeApiPort });
    await page.waitForTimeout(500);
    const shotApi = path.join(OUT_DIR, '07-api-mcp-running.png');
    await page.screenshot({ path: shotApi });
    report.screenshots.push(shotApi);

    const apiMeta1 = JSON.parse(fs.readFileSync(path.join(dataDir, 'control_api.json'), 'utf8'));
    const { port: apiPort, token: token1 } = apiMeta1;

    // 6a. Security gates: missing token -> 401, wrong token -> 401, evil Host -> 403, evil Origin -> 403, valid -> 200
    const rNoTok = await rawHttpRequest(apiPort, `GET /api/v1/health HTTP/1.1\r\nHost: 127.0.0.1:${apiPort}\r\nConnection: close\r\n\r\n`);
    const rBadTok = await rawHttpRequest(apiPort, `GET /api/v1/health HTTP/1.1\r\nHost: 127.0.0.1:${apiPort}\r\nAuthorization: Bearer wrong\r\nConnection: close\r\n\r\n`);
    const rEvilHost = await rawHttpRequest(apiPort, `GET /api/v1/health HTTP/1.1\r\nHost: evil.attacker\r\nAuthorization: Bearer ${token1}\r\nConnection: close\r\n\r\n`);
    const rEvilOrigin = await rawHttpRequest(apiPort, `GET /api/v1/health HTTP/1.1\r\nHost: 127.0.0.1:${apiPort}\r\nOrigin: https://evil.attacker\r\nAuthorization: Bearer ${token1}\r\nConnection: close\r\n\r\n`);
    const rValid = await rawHttpRequest(apiPort, `GET /api/v1/health HTTP/1.1\r\nHost: 127.0.0.1:${apiPort}\r\nAuthorization: Bearer ${token1}\r\nConnection: close\r\n\r\n`);
    if (rNoTok.status !== 401 || rBadTok.status !== 401 || rEvilHost.status !== 403 || rEvilOrigin.status !== 403 || rValid.status !== 200) {
      throw new Error(`Security gate failure: noTok=${rNoTok.status} badTok=${rBadTok.status} host=${rEvilHost.status} origin=${rEvilOrigin.status} valid=${rValid.status}`);
    }

    // 6b. Real lumactl.exe CLI: status -> profiles -> open -> cdp -> close
    const cliStatus = runLumactlCli(lumactlPath, dataDir, ['status']);
    const cliProfiles = runLumactlCli(lumactlPath, dataDir, ['profiles']);
    const cliOpen = runLumactlCli(lumactlPath, dataDir, ['open', '1']);
    if (cliOpen?.pid) report.trackedPids.push(cliOpen.pid);
    await new Promise((r) => setTimeout(r, 900));
    const cliCdp = runLumactlCli(lumactlPath, dataDir, ['cdp', '1']);
    const cliClose = runLumactlCli(lumactlPath, dataDir, ['close', '1']);
    await new Promise((r) => setTimeout(r, 600));
    if (!cliStatus.version || !Array.isArray(cliProfiles.profiles) || !cliCdp.port || !cliCdp.wsUrl) {
      throw new Error(`lumactl CLI failed: status=${JSON.stringify(cliStatus)} cdp=${JSON.stringify(cliCdp)}`);
    }

    // 6c. Real lumactl.exe mcp JSON-RPC 2.0 session: initialize -> tools/list -> open_profile -> get_cdp_endpoint -> close_profile
    const mcpReplies = await runLumactlMcpSession(lumactlPath, dataDir, [
      { jsonrpc: '2.0', id: 1, method: 'initialize', params: {} },
      { jsonrpc: '2.0', id: 2, method: 'tools/list', params: {} },
      { jsonrpc: '2.0', id: 3, method: 'tools/call', params: { name: 'open_profile', arguments: { id: 1 } } },
      { jsonrpc: '2.0', id: 4, method: 'tools/call', params: { name: 'get_cdp_endpoint', arguments: { id: 1 } } },
      { jsonrpc: '2.0', id: 5, method: 'tools/call', params: { name: 'close_profile', arguments: { id: 1 } } },
    ]);
    const mcpOpenPayload = JSON.parse(mcpReplies[2]?.result?.content?.[0]?.text || '{}');
    if (mcpOpenPayload?.pid) report.trackedPids.push(mcpOpenPayload.pid);
    const mcpToolNames = (mcpReplies[1]?.result?.tools || []).map((t) => t.name);
    if (!mcpToolNames.includes('open_profile') || !mcpToolNames.includes('hot_swap_proxy') || mcpReplies[2]?.result?.isError || mcpReplies[4]?.result?.isError) {
      throw new Error(`lumactl MCP session failed: ${JSON.stringify(mcpReplies)}`);
    }
    await new Promise((r) => setTimeout(r, 500));

    // 6d. Token Rotation via UI button -> old token 401, new token 200!
    await page.click('[data-testid="control-api-rotate-btn"]');
    await page.waitForTimeout(550);
    const apiMeta2 = JSON.parse(fs.readFileSync(path.join(dataDir, 'control_api.json'), 'utf8'));
    const rOldAfterRot = await rawHttpRequest(apiPort, `GET /api/v1/health HTTP/1.1\r\nHost: 127.0.0.1:${apiPort}\r\nAuthorization: Bearer ${token1}\r\nConnection: close\r\n\r\n`);
    const rNewAfterRot = await rawHttpRequest(apiPort, `GET /api/v1/health HTTP/1.1\r\nHost: 127.0.0.1:${apiPort}\r\nAuthorization: Bearer ${apiMeta2.token}\r\nConnection: close\r\n\r\n`);
    if (apiMeta2.token === token1 || rOldAfterRot.status !== 401 || rNewAfterRot.status !== 200) {
      throw new Error(`Token rotation failed: old=${rOldAfterRot.status} new=${rNewAfterRot.status}`);
    }
    report.loops.loop6_controlApiMcp = {
      defaultOffVerified: true,
      securityGates: { noTok: rNoTok.status, badTok: rBadTok.status, evilHost: rEvilHost.status, evilOrigin: rEvilOrigin.status, valid: rValid.status },
      cliPassed: { port: cliCdp.port, wsUrl: cliCdp.wsUrl, closed: cliClose },
      mcpToolsCount: mcpToolNames.length,
      mcpOpenCloseVerified: true,
      tokenRotationVerified: { oldStatus: rOldAfterRot.status, newStatus: rNewAfterRot.status },
    };
    console.log('Loop 6 PASSED:', JSON.stringify(report.loops.loop6_controlApiMcp));

    // =========================================================================
    // LOOP 7: PLATFORM ACCOUNT 2FA + CLIPBOARD VERIFICATION + DIRECT ISOLATED LAUNCH
    // =========================================================================
    console.log('Loop 7/7: Platform Account 2FA + Real Clipboard + Direct Isolated Launch to Login URL...');
    const loginUrl = `http://127.0.0.1:${echo.port}/account-login`;
    const savedAcc = await tauriInvoke(page, 'save_account', {
      input: {
        profileId: 1,
        platform: 'Amazon JP Seller',
        url: loginUrl,
        username: 'ops-jp@lumabrowse.test',
        password: 'AccSuperPass!23',
        totpSecret: 'JBSWY3DPEHPK3PXP',
        note: '实机 2FA 测试账号',
      },
    });
    await page.click('[data-nav="accounts"]');
    await page.waitForSelector(`[data-testid="totp-code-${savedAcc.id}"]`, { timeout: 8000 });
    await page.waitForTimeout(500);
    const shotAccounts = path.join(OUT_DIR, '08-accounts-2fa-page.png');
    await page.screenshot({ path: shotAccounts });
    report.screenshots.push(shotAccounts);

    const accDom = await page.evaluate(() => document.body.innerText);
    if (accDom.includes('AccSuperPass!23') || accDom.includes('JBSWY3DPEHPK3PXP')) {
      throw new Error('SECURITY VIOLATION: Account password or TOTP secret leaked to DOM!');
    }

    // Real Windows Clipboard verification for Password & TOTP!
    await tauriInvoke(page, 'copy_account_password', { id: savedAcc.id });
    const clipPw = getClipboardText();
    if (clipPw !== 'AccSuperPass!23') {
      throw new Error(`Clipboard password mismatch: got ${JSON.stringify(clipPw)}`);
    }
    const totpRes = await tauriInvoke(page, 'copy_account_totp', { id: savedAcc.id });
    const clipTotp = getClipboardText();
    if (!/^\d{6}$/.test(totpRes.code) || clipTotp !== totpRes.code) {
      throw new Error(`Clipboard TOTP mismatch: expected ${totpRes.code}, got ${clipTotp}`);
    }

    // Reset profile #1 proxy to Direct so /account-login loads cleanly without proxy noise, then call open_account_in_profile!
    const boot7 = await tauriInvoke(page, 'get_bootstrap_state');
    const p1For7 = boot7.profiles.find((p) => p.id === 1);
    await tauriInvoke(page, 'save_profile', {
      id: 1,
      config: { ...p1For7.config, proxy: '' },
      count: 1,
    });
    await tauriInvoke(page, 'open_account_in_profile', { id: savedAcc.id });
    const sess7 = await waitRunningSession(page, 1);
    report.trackedPids.push(sess7.pid);
    await new Promise((r) => setTimeout(r, 1200));
    const tabs7 = await tauriInvoke(page, 'list_profile_tabs', { profileId: 1 });
    const openedLoginTab = (tabs7 || []).some((t) => (t.url || '').includes('/account-login'));
    if (!openedLoginTab) {
      throw new Error(`open_account_in_profile did NOT open login URL! tabs=${JSON.stringify(tabs7)}`);
    }
    await tauriInvoke(page, 'close_profile', { id: 1 }).catch(() => {});
    report.loops.loop7_accounts2fa = {
      totpCode: totpRes.code,
      clipboardPasswordVerified: true,
      clipboardTotpVerified: true,
      domZeroSecretLeak: true,
      openedLoginUrlInIsolatedChromium: true,
    };
    console.log('Loop 7 PASSED:', JSON.stringify(report.loops.loop7_accounts2fa));
  } finally {
    if (appBrowser) await appBrowser.close().catch(() => {});
    appProc.kill('SIGTERM');
    await new Promise((r) => setTimeout(r, 1000));
    const fg = await watcher.stopAndCount(report.trackedPids);
    report.foregroundActivations = fg;
    console.log(`Observed foreground activations (all tracked PIDs): ${fg.count}`, fg.matches);
    echo.server.close();
    httpProxy.server.close();
    socksProxy.server.close();
    try {
      fs.rmSync(workDir, { recursive: true, force: true });
    } catch {
      // ignore
    }
    report.finishedAt = new Date().toISOString();
    fs.writeFileSync(path.join(OUT_DIR, 'report.json'), JSON.stringify(report, null, 2), 'utf8');
  }

  if (report.foregroundActivations.count !== 0) {
    throw new Error(`Foreground activation violation: ${JSON.stringify(report.foregroundActivations)}`);
  }
  if (report.consoleErrors.length > 0 || report.pageErrors.length > 0) {
    throw new Error(
      `Runtime errors detected! console=${JSON.stringify(report.consoleErrors)} page=${JSON.stringify(report.pageErrors)}`
    );
  }
  console.log(`ALL_V23_ECOSYSTEM_LOOPS_PASSED screenshots=${report.screenshots.length}`);
}

main().catch((err) => {
  console.error('V23_ECOSYSTEM_FAILED:', err);
  process.exit(1);
});
