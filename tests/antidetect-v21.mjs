import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { chromium } from 'playwright';

const ROOT = path.resolve(import.meta.dirname, '..');
const OUT_DIR = path.join(ROOT, 'artifacts', 'v2.1.0-antidetect');
fs.mkdirSync(OUT_DIR, { recursive: true });

function parseArgs() {
  const args = process.argv.slice(2);
  let exePath = path.join(os.tmpdir(), 'LumaBrowse-v21-qa', 'LumaBrowse.exe');
  let zipPath = path.join(
    process.env.LOCALAPPDATA || os.tmpdir(),
    'LumaBrowse-v2',
    'kernel-cache',
    'ungoogled-chromium_148.0.7778.215-1.1_windows_x64.zip'
  );
  let proxyUrl = 'http://127.0.0.1:7897';
  for (let i = 0; i < args.length; i++) {
    if (args[i] === '--exe' && args[i + 1]) exePath = args[++i];
    if (args[i] === '--zip' && args[i + 1]) zipPath = args[++i];
    if (args[i] === '--proxy' && args[i + 1]) proxyUrl = args[++i];
  }
  return { exePath, zipPath, proxyUrl };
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
    await new Promise((r) => setTimeout(r, 250));
  }
  throw new Error(`Timed out waiting for ${url}`);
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

async function attachWebView(cdpPort) {
  await waitForHttp(`http://127.0.0.1:${cdpPort}/json/version`, 30000);
  for (let i = 0; i < 40; i++) {
    try {
      const listRes = await httpGetText(`http://127.0.0.1:${cdpPort}/json/list`);
      const targets = JSON.parse(listRes.body);
      if (Array.isArray(targets) && targets.some((t) => t.type === 'page' && t.url && t.url !== 'about:blank')) {
        break;
      }
    } catch {
      // retry
    }
    await new Promise((r) => setTimeout(r, 250));
  }
  const browser = await chromium.connectOverCDP(`http://127.0.0.1:${cdpPort}`);
  for (let i = 0; i < 30; i++) {
    for (const ctx of browser.contexts()) {
      for (const p of ctx.pages()) {
        if (p.url() && p.url() !== 'about:blank') return { browser, page: p };
      }
    }
    const fallback = browser.contexts()[0]?.pages()[0];
    if (fallback) return { browser, page: fallback };
    await new Promise((r) => setTimeout(r, 250));
  }
  throw new Error('Could not attach to Tauri WebView2 page');
}

async function tauriInvoke(page, cmd, args = {}) {
  return page.evaluate(
    async ({ c, a }) => {
      return window.__TAURI_INTERNALS__.invoke(c, a);
    },
    { c: cmd, a: args }
  );
}

async function attachChromiumProfile(cdpPort) {
  await waitForHttp(`http://127.0.0.1:${cdpPort}/json/version`, 30000);
  const browser = await chromium.connectOverCDP(`http://127.0.0.1:${cdpPort}`);
  const ctx = browser.contexts()[0] || (await browser.newContext());
  // Open a fresh foreground tab inside the background-desktop browser window so Blink/CreepJS runs at full speed
  const page = await ctx.newPage();
  return { browser, page };
}

async function detectCaptchaGate(page) {
  return page.evaluate(() => {
    const title = (document.title || '').toLowerCase();
    const text = (document.body?.innerText || '').toLowerCase();
    const hasTurnstile = Boolean(
      document.querySelector('iframe[src*="challenges.cloudflare.com"], iframe[src*="turnstile"], #challenge-running, .cf-turnstile')
    );
    const hasChallengeText =
      title.includes('just a moment') ||
      title.includes('attention required') ||
      text.includes('verify you are human') ||
      text.includes('checking your browser') ||
      text.includes('enable javascript and cookies to continue');
    return hasTurnstile || hasChallengeText;
  });
}

async function safeGoto(page, url, waitMs = 4000) {
  try {
    await page.goto(url, { waitUntil: 'domcontentloaded', timeout: 35000 });
  } catch (e) {
    return { ok: false, error: String(e), gated: false };
  }
  await page.waitForTimeout(waitMs);
  const gated = await detectCaptchaGate(page);
  return { ok: true, gated, url: page.url(), title: await page.title().catch(() => '') };
}

async function runSannysoft(page) {
  const nav = await safeGoto(page, 'https://bot.sannysoft.com/', 4500);
  const shotPath = path.join(OUT_DIR, '01-sannysoft-profileA.png');
  await page.screenshot({ path: shotPath, fullPage: true });
  const rows = await page.evaluate(() => {
    const out = [];
    for (const tr of document.querySelectorAll('table tr')) {
      const tds = [...tr.querySelectorAll('td')];
      if (tds.length >= 2) {
        out.push({
          test: tds[0].innerText.trim(),
          result: tds[1].innerText.trim().slice(0, 140),
          className: tds[1].className || '',
        });
      }
    }
    return out;
  });
  const failedRows = rows.filter((r) => /\bfailed\b/i.test(r.className));
  return { ...nav, screenshot: shotPath, totalRows: rows.length, failedRows, rows };
}

async function runCreepJs(page) {
  const nav = await safeGoto(page, 'https://abrahamjuliot.github.io/creepjs/', 4500);
  // Wait for CreepJS analysis to finish rendering FP ID + Headless + Canvas + WebGL
  try {
    await page.waitForFunction(
      () => {
        const hdr = document.querySelector('.fingerprint-header')?.innerText || '';
        const txt = document.body?.innerText || '';
        return !hdr.includes('Computing...') && /FP ID:\s*[a-f0-9]{16,}/i.test(hdr) && txt.includes('Headless');
      },
      null,
      { timeout: 35000 }
    );
  } catch {
    // Capture whatever finished within 35s
  }
  await page.waitForTimeout(2500);
  const shotPath = path.join(OUT_DIR, '02-creepjs-profileA.png');
  await page.screenshot({ path: shotPath, fullPage: false });
  const fullShot = path.join(OUT_DIR, '02b-creepjs-profileA-full.png');
  await page.screenshot({ path: fullShot, fullPage: true }).catch(() => {});

  const data = await page.evaluate(() => {
    const text = document.body?.innerText || '';
    const lines = text.split(/\r?\n/).map((l) => l.trim()).filter(Boolean);
    const findLine = (re) => lines.find((l) => re.test(l)) || '';
    const liesMatch = text.match(/lies\s*\((\d+)\)/i) || text.match(/(\d+)\s*lies/i);
    const likeHeadlessMatch = text.match(/(\d+)%\s*like headless/i);
    const headlessMatch = text.match(/(\d+)%\s*headless:/i);
    const stealthMatch = text.match(/(\d+)%\s*stealth/i);
    const fpIdMatch = text.match(/FP ID:\s*([a-f0-9]{16,})/i);
    const timeMatch = text.match(/([\d.]+)\s*ms/i);
    const fp = window.Fingerprint || null;
    const liesData = fp?.lies?.data || null;
    const liesKeys = liesData ? Object.keys(liesData) : [];
    const headlessData = fp?.headless || null;
    return {
      fpId: fpIdMatch ? fpIdMatch[1] : '',
      elapsedMs: timeMatch ? Number(timeMatch[1]) : null,
      liesCount: fp?.lies?.totalLies ?? (liesMatch ? Number(liesMatch[1]) : null),
      liesKeys,
      liesSummary: findLine(/lies/i),
      likeHeadlessPct: headlessData?.likeHeadlessRating ?? (likeHeadlessMatch ? Number(likeHeadlessMatch[1]) : null),
      headlessPct: headlessData?.headlessRating ?? (headlessMatch ? Number(headlessMatch[1]) : null),
      stealthPct: headlessData?.stealthRating ?? (stealthMatch ? Number(stealthMatch[1]) : null),
      likeHeadlessReasons: headlessData?.likeHeadless || null,
      headlessReasons: headlessData?.headless || null,
      stealthReasons: headlessData?.stealth || null,
      workerScope: fp?.workerScope
        ? {
            userAgent: fp.workerScope.userAgent,
            platform: fp.workerScope.platform,
            language: fp.workerScope.language,
            timezoneLocation: fp.workerScope.timezoneLocation,
            hardwareConcurrency: fp.workerScope.hardwareConcurrency,
          }
        : null,
      timezoneLine: findLine(/asia\/tokyo|america\/new_york/i),
      uaSummary: navigator.userAgent,
      platform: navigator.platform,
      languages: [...(navigator.languages || [])],
      hardwareConcurrency: navigator.hardwareConcurrency,
      webdriver: navigator.webdriver,
      userAgentDataBrands: navigator.userAgentData?.brands || [],
      snippet: lines.slice(0, 65),
    };
  });

  // Also check CreepJS Prototype Lies sub-test (2366+ properties)
  await safeGoto(page, 'https://abrahamjuliot.github.io/creepjs/tests/prototype.html', 2500);
  const protoText = await page.evaluate(() => (document.body?.innerText || '').replace(/\s+/g, ' ').slice(0, 320));
  const protoLiesMatch = protoText.match(/(\d+)\s+lies\s+detected\s+in\s+(\d+)\s+properties/i);
  data.prototypeCheck = {
    text: protoText,
    lies: protoLiesMatch ? Number(protoLiesMatch[1]) : null,
    properties: protoLiesMatch ? Number(protoLiesMatch[2]) : null,
  };
  return { ...nav, screenshot: shotPath, fullScreenshot: fullShot, data };
}

async function runBrowserLeaksWebRtc(page) {
  const nav = await safeGoto(page, 'https://browserleaks.com/webrtc', 5500);
  const shotPath = path.join(OUT_DIR, '03-browserleaks-webrtc-profileA.png');
  await page.screenshot({ path: shotPath, fullPage: false });
  const data = await page.evaluate(() => {
    const text = document.body?.innerText || '';
    const localIpMatches = text.match(/\b(?:192\.168\.\d+\.\d+|10\.\d+\.\d+\.\d+|172\.(?:1[6-9]|2\d|3[01])\.\d+\.\d+|[a-f0-9-]+\.local)\b/gi) || [];
    // Filter out documentation/example IPs that appear in BrowserLeaks explanatory text if any, and check the actual results table!
    const tableText = [...document.querySelectorAll('#webrtc-leak-test, table')]
      .map((el) => el.innerText || '')
      .join('\n');
    const tableLocalIps =
      tableText.match(/\b(?:192\.168\.\d+\.\d+|10\.\d+\.\d+\.\d+|172\.(?:1[6-9]|2\d|3[01])\.\d+\.\d+|[a-f0-9-]{8,}\.local)\b/gi) || [];
    const noLeakText = /no leak|n\/a|none/i.test(tableText);
    return {
      tableLocalIps: [...new Set(tableLocalIps)],
      pageLocalIpsCount: localIpMatches.length,
      noLeakText,
      tableSnippet: tableText.split(/\r?\n/).map((s) => s.trim()).filter(Boolean).slice(0, 25),
    };
  });
  return { ...nav, screenshot: shotPath, data };
}

async function runBrowserLeaksCanvas(page, shotName) {
  const nav = await safeGoto(page, 'https://browserleaks.com/canvas', 5000);
  const shotPath = path.join(OUT_DIR, shotName);
  await page.screenshot({ path: shotPath, fullPage: false });
  const extract = () =>
    page.evaluate(() => {
      const sigEl = document.querySelector('#crc, .signature, [id*="signature"]');
      const text = document.body?.innerText || '';
      const m = text.match(/Signature\s+([0-9A-Fa-f]{8,})/i);
      return {
        signature: (sigEl?.textContent || (m ? m[1] : '')).trim(),
        snippet: text.split(/\r?\n/).map((s) => s.trim()).filter(Boolean).slice(0, 24),
      };
    });
  const first = await extract();
  return { ...nav, screenshot: shotPath, ...first };
}

async function runBrowserLeaksWebGl(page, shotName) {
  const nav = await safeGoto(page, 'https://browserleaks.com/webgl', 5000);
  const shotPath = path.join(OUT_DIR, shotName);
  await page.screenshot({ path: shotPath, fullPage: false });
  const data = await page.evaluate(() => {
    const text = document.body?.innerText || '';
    const reportHash = (text.match(/WebGL Report Hash\s+([0-9a-f]{16,})/i) || [])[1] || '';
    const imageHash = (text.match(/WebGL Image Hash\s+([0-9a-f]{16,})/i) || [])[1] || '';
    const cellVal = (label) => {
      for (const tr of document.querySelectorAll('tr')) {
        const tds = tr.querySelectorAll('td');
        if (tds.length >= 2 && tds[0].innerText.includes(label)) {
          return tds[1].innerText.replace(/^\s*[!?]\s*/, '').trim();
        }
      }
      return '';
    };
    return {
      reportHash,
      imageHash,
      vendor: cellVal('Unmasked Vendor'),
      renderer: cellVal('Unmasked Renderer'),
    };
  });
  return { ...nav, screenshot: shotPath, data };
}

async function runOptionalRiskSite(page, url, shotName, waitMs = 12000) {
  const nav = await safeGoto(page, url, waitMs);
  const shotPath = path.join(OUT_DIR, shotName);
  await page.screenshot({ path: shotPath, fullPage: false });
  const snippet = await page
    .evaluate(() =>
      (document.body?.innerText || '')
        .split(/\r?\n/)
        .map((s) => s.trim())
        .filter(Boolean)
        .slice(0, 35)
    )
    .catch(() => []);
  return { ...nav, screenshot: shotPath, snippet };
}

async function main() {
  const { exePath, zipPath, proxyUrl } = parseArgs();
  if (!fs.existsSync(exePath)) {
    throw new Error(`LumaBrowse.exe not found: ${exePath}`);
  }
  const expectedSha = '9ef3f471b7a6641b4224532522b29141ce3746e27d55788d88e2fd951f362579';
  const sharedRoot = path.join(process.env.LOCALAPPDATA || os.tmpdir(), 'LumaBrowse-v2');
  const sharedEngineExe = path.join(
    sharedRoot,
    'engines',
    'fp-chromium-148.0.7778.215',
    'ungoogled-chromium_148.0.7778.215-1.1_windows_x64',
    'chrome.exe'
  );

  const report = {
    startedAt: new Date().toISOString(),
    exePath,
    proxyUrl,
    trackedPids: [],
    kernelInstall: null,
    detectedEngines: null,
    profiles: {},
    sites: {},
    uiScreenshots: [],
    foregroundActivations: null,
  };

  // Start foreground activation watcher BEFORE launching anything!
  const watcher = startForegroundWatcher();
  await watcher.ready;

  // Step 1: Ensure Fingerprint-Chromium 150.0.7871.186 is installed via real Rust install_kernel_from_zip into sharedRoot
  const alreadyInstalled = fs.existsSync(sharedEngineExe) || fs.existsSync(path.join(sharedRoot, 'engines', 'manifest.json'));
  const tempDataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-v21-antidetect-'));
  const useDataDir = alreadyInstalled ? tempDataDir : sharedRoot;
  const cdpPort = await getFreePort();

  const appProc = spawn(exePath, [], {
    cwd: path.dirname(exePath),
    env: {
      ...process.env,
      LUMA_TEST_BACKGROUND: '1',
      LUMA_TEST_CDP_PORT: String(cdpPort),
      LUMA_DATA_DIR: useDataDir,
    },
    stdio: 'pipe',
    windowsHide: true,
  });
  report.trackedPids.push(appProc.pid);

  let appBrowser = null;
  let browserA = null;
  let browserB = null;
  let profileAId = null;
  let profileBId = null;
  let mgrPage = null;

  try {
    const attached = await attachWebView(cdpPort);
    appBrowser = attached.browser;
    mgrPage = attached.page;
    await mgrPage.waitForSelector('.luma-shell', { timeout: 25000 });
    await mgrPage.waitForTimeout(400);

    // Install Fingerprint-Chromium 150.0.7871.186 via REAL Rust install_kernel_from_zip if not installed yet
    let installedKernels = await tauriInvoke(mgrPage, 'list_installed_kernels');
    let fpKernel = (installedKernels || []).find(
      (k) => k.family === 'chromium' && k.isFingerprintPatched
    );
    if (!fpKernel) {
      if (!fs.existsSync(zipPath)) {
        throw new Error(`Fingerprint-Chromium zip missing: ${zipPath}`);
      }
      console.log('Installing Fingerprint-Chromium 148.0.7778.215 via Rust engine_manager...');
      fpKernel = await tauriInvoke(mgrPage, 'install_kernel_from_zip', {
        family: 'chromium',
        name: 'Fingerprint-Chromium',
        version: '148.0.7778.215',
        zipPath,
        expectedSha256: expectedSha,
      });
      await tauriInvoke(mgrPage, 'set_active_kernel', {
        family: 'chromium',
        kernelId: fpKernel.id,
      });
    }
    report.kernelInstall = fpKernel;

    // Verify detect_engines prioritizes Fingerprint-Chromium over system Chrome!
    const detected = await tauriInvoke(mgrPage, 'list_detected_engines');
    report.detectedEngines = detected;
    const activeCr = (detected || []).find((e) => e.family === 'chromium');
    if (!activeCr?.available || !activeCr.isFingerprintPatched) {
      throw new Error(`Expected Fingerprint-Chromium as #1 detected Chromium, got: ${JSON.stringify(activeCr)}`);
    }
    console.log('Verified #1 active Chromium kernel:', activeCr.detectedName, activeCr.version, activeCr.path);

    // Refresh UI and capture v2.1.0 KernelsPage screenshot showing installed Fingerprint-Chromium + health panel!
    await mgrPage.click('[data-nav="kernels"]');
    await mgrPage.waitForTimeout(600);
    const shotKernels = path.join(OUT_DIR, 'ui-kernels-fp-chromium.png');
    await mgrPage.screenshot({ path: shotKernels });
    report.uiScreenshots.push(shotKernels);

    // Create Profile A (Win11 + Asia/Tokyo + Seed 111222333) & Profile B (macOS 15.2 + America/New_York + Seed 999888777)
    const fpA = await tauriInvoke(mgrPage, 'generate_fingerprint', {
      os: 'windows',
      current: null,
      scope: 'all',
      alignKernelMajor: '148',
    });
    fpA.seed = 111222333;
    fpA.os = 'windows';
    fpA.osVersion = '11';
    fpA.browserVersion = '148';
    fpA.userAgentMode = 'auto';
    fpA.timezoneMode = 'custom';
    fpA.timezone = 'Asia/Tokyo';
    fpA.languageMode = 'custom';
    fpA.languages = ['ja-JP', 'ja', 'en-US'];
    fpA.cpuCores = 8;
    fpA.webrtc = 'disabled';
    fpA.screenMode = 'custom';
    fpA.screenWidth = 1920;
    fpA.screenHeight = 1080;

    const fpB = await tauriInvoke(mgrPage, 'generate_fingerprint', {
      os: 'macos',
      current: null,
      scope: 'all',
      alignKernelMajor: '148',
    });
    fpB.seed = 999888777;
    fpB.os = 'macos';
    fpB.osVersion = '15.2';
    fpB.browserVersion = '148';
    fpB.userAgentMode = 'auto';
    fpB.timezoneMode = 'custom';
    fpB.timezone = 'America/New_York';
    fpB.languageMode = 'custom';
    fpB.languages = ['en-US', 'en'];
    fpB.cpuCores = 4;
    fpB.webrtc = 'disabled';
    fpB.screenMode = 'custom';
    fpB.screenWidth = 1440;
    fpB.screenHeight = 900;

    const boot = await tauriInvoke(mgrPage, 'get_bootstrap_state');
    const baseCfg = boot.prefs.quick;
    const idsA = await tauriInvoke(mgrPage, 'save_profile', {
      id: 0,
      config: {
        ...baseCfg,
        name: '实战窗口 A · 东京 Win11',
        note: 'Fingerprint-Chromium 148 C++ 东京隔离',
        tags: ['JP', 'FP-Cr'],
        runtime: 'chromium',
        runtimeVersion: '',
        proxy: proxyUrl,
        bridgeAlways: true,
        home: '',
        pages: [],
        fingerprint: fpA,
      },
      count: 1,
    });
    profileAId = idsA[0];

    const idsB = await tauriInvoke(mgrPage, 'save_profile', {
      id: 0,
      config: {
        ...baseCfg,
        name: '实战窗口 B · 纽约 macOS',
        note: 'Fingerprint-Chromium 148 C++ 纽约隔离',
        tags: ['US', 'FP-Cr'],
        runtime: 'chromium',
        runtimeVersion: '',
        proxy: proxyUrl,
        bridgeAlways: true,
        home: '',
        pages: [],
        fingerprint: fpB,
      },
      count: 1,
    });
    profileBId = idsB[0];

    // Capture WindowsPage + ProfileDetailDrawer showing green FP-Cr 150 shield & Anti-detect consistency audit!
    await mgrPage.click('[data-nav="windows"]');
    await mgrPage.waitForTimeout(500);
    const shotWin = path.join(OUT_DIR, 'ui-windows-fp-chromium.png');
    await mgrPage.screenshot({ path: shotWin });
    report.uiScreenshots.push(shotWin);

    await mgrPage.click(`[data-testid="inspect-profile-btn-${profileAId}"]`);
    await mgrPage.waitForSelector('[data-testid="drawer-antidetect-audit"]', { timeout: 6000 });
    await mgrPage.waitForTimeout(350);
    const shotDrawer = path.join(OUT_DIR, 'ui-drawer-fp-chromium.png');
    await mgrPage.screenshot({ path: shotDrawer });
    report.uiScreenshots.push(shotDrawer);
    await mgrPage.click('[data-testid="sheet-close"]');
    await mgrPage.waitForTimeout(250);

    // Step 2: Launch REAL headed Fingerprint-Chromium Profile A & Profile B via Rust open_profile!
    console.log(`Opening real Fingerprint-Chromium Profile A (#${profileAId}) & Profile B (#${profileBId})...`);
    await tauriInvoke(mgrPage, 'open_profile', { id: profileAId });
    await tauriInvoke(mgrPage, 'open_profile', { id: profileBId });
    await mgrPage.waitForTimeout(1500);

    const runningBoot = await tauriInvoke(mgrPage, 'get_bootstrap_state');
    const sessA = runningBoot.running.find((r) => r.profileId === profileAId);
    const sessB = runningBoot.running.find((r) => r.profileId === profileBId);
    if (!sessA?.cdpPort || !sessB?.cdpPort) {
      throw new Error(`Running sessions missing CDP ports: A=${JSON.stringify(sessA)} B=${JSON.stringify(sessB)}`);
    }
    report.trackedPids.push(sessA.pid, sessB.pid);
    report.profiles.A = sessA;
    report.profiles.B = sessB;
    console.log(`Profile A pid=${sessA.pid} cdp=${sessA.cdpPort} bridge=${sessA.bridgePort}`);
    console.log(`Profile B pid=${sessB.pid} cdp=${sessB.cdpPort} bridge=${sessB.bridgePort}`);

    const connA = await attachChromiumProfile(sessA.cdpPort);
    browserA = connA.browser;
    const pageA = connA.page;

    const connB = await attachChromiumProfile(sessB.cdpPort);
    browserB = connB.browser;
    const pageB = connB.page;

    // Basic native fingerprint inspection inside Profile A & B before visiting external sites
    const inspectNative = (p) =>
      p.evaluate(() => ({
        userAgent: navigator.userAgent,
        platform: navigator.platform,
        webdriver: navigator.webdriver,
        hardwareConcurrency: navigator.hardwareConcurrency,
        language: navigator.language,
        languages: [...(navigator.languages || [])],
        timezone: Intl.DateTimeFormat().resolvedOptions().timeZone,
        brands: navigator.userAgentData?.brands || [],
        toStringNative: Function.prototype.toString.toString(),
        canvasToDataUrlToString: HTMLCanvasElement.prototype.toDataURL.toString(),
      }));
    report.profiles.nativeA = await inspectNative(pageA);
    report.profiles.nativeB = await inspectNative(pageB);
    console.log('Native Profile A:', JSON.stringify(report.profiles.nativeA));
    console.log('Native Profile B:', JSON.stringify(report.profiles.nativeB));

    // Step 3: Battle-test real public third-party anti-detect sites!
    console.log('Testing 1/6: bot.sannysoft.com...');
    report.sites.sannysoft = await runSannysoft(pageA);
    console.log(`Sannysoft: total=${report.sites.sannysoft.totalRows} failed=${report.sites.sannysoft.failedRows.length}`);

    console.log('Testing 2/6: abrahamjuliot.github.io/creepjs...');
    report.sites.creepjs = await runCreepJs(pageA);
    console.log('CreepJS:', JSON.stringify({
      fpId: report.sites.creepjs.data.fpId,
      elapsedMs: report.sites.creepjs.data.elapsedMs,
      liesCount: report.sites.creepjs.data.liesCount,
      liesKeys: report.sites.creepjs.data.liesKeys,
      likeHeadlessPct: report.sites.creepjs.data.likeHeadlessPct,
      headlessPct: report.sites.creepjs.data.headlessPct,
      stealthPct: report.sites.creepjs.data.stealthPct,
      prototypeCheck: report.sites.creepjs.data.prototypeCheck,
      webdriver: report.sites.creepjs.data.webdriver,
    }));

    // Live zero-restart ProxyBridge hot-swap to Direct for browserleaks.com (upstream proxy node resets browserleaks TLS)
    const swapDirectA = await tauriInvoke(mgrPage, 'hot_swap_proxy', {
      profileId: profileAId,
      proxyOrRouteId: '',
      isRouteId: false,
    });
    const swapDirectB = await tauriInvoke(mgrPage, 'hot_swap_proxy', {
      profileId: profileBId,
      proxyOrRouteId: '',
      isRouteId: false,
    });
    report.proxyHotSwapToDirect = { A: swapDirectA, B: swapDirectB };
    console.log('Hot-swapped ProxyBridge to Direct (zero restart):', swapDirectA.mode, swapDirectB.mode);

    console.log('Testing 3/6: browserleaks.com/webrtc...');
    report.sites.webrtc = await runBrowserLeaksWebRtc(pageA);
    console.log('WebRTC:', JSON.stringify({
      ok: report.sites.webrtc.ok,
      tableLocalIps: report.sites.webrtc.data.tableLocalIps,
      noLeakText: report.sites.webrtc.data.noLeakText,
    }));

    console.log('Testing 4/6: browserleaks.com/canvas (Profile A x2 reload + Profile B)...');
    const canvasA1 = await runBrowserLeaksCanvas(pageA, '04-browserleaks-canvas-profileA.png');
    await pageA.reload({ waitUntil: 'domcontentloaded', timeout: 30000 });
    await pageA.waitForTimeout(4500);
    const canvasA2Sig = await pageA.evaluate(() => {
      const sigEl = document.querySelector('#crc, .signature, [id*="signature"]');
      const m = (document.body?.innerText || '').match(/Signature\s+([0-9A-Fa-f]{8,})/i);
      return (sigEl?.textContent || (m ? m[1] : '')).trim();
    });
    const canvasB = await runBrowserLeaksCanvas(pageB, '05-browserleaks-canvas-profileB.png');
    report.sites.canvas = {
      profileA_first: canvasA1.signature,
      profileA_reload: canvasA2Sig,
      profileA_stable: Boolean(canvasA1.signature && canvasA1.signature === canvasA2Sig),
      profileB: canvasB.signature,
      distinctAB: Boolean(canvasA1.signature && canvasB.signature && canvasA1.signature !== canvasB.signature),
      screenshots: [canvasA1.screenshot, canvasB.screenshot],
    };
    console.log('Canvas:', JSON.stringify(report.sites.canvas));

    console.log('Testing 5/6: browserleaks.com/webgl (Profile A & Profile B)...');
    const webglA = await runBrowserLeaksWebGl(pageA, '06-browserleaks-webgl-profileA.png');
    const webglB = await runBrowserLeaksWebGl(pageB, '07-browserleaks-webgl-profileB.png');
    report.sites.webgl = {
      profileA: webglA.data,
      profileB: webglB.data,
      distinctAB: Boolean(
        webglA.data.reportHash &&
          webglB.data.reportHash &&
          (webglA.data.reportHash !== webglB.data.reportHash ||
            webglA.data.imageHash !== webglB.data.imageHash)
      ),
      screenshots: [webglA.screenshot, webglB.screenshot],
    };
    console.log('WebGL:', JSON.stringify(report.sites.webgl));

    // Hot-swap ProxyBridge back to upstream proxy for browserscan/iphey/pixelscan!
    const swapProxyA = await tauriInvoke(mgrPage, 'hot_swap_proxy', {
      profileId: profileAId,
      proxyOrRouteId: proxyUrl,
      isRouteId: false,
    });
    report.proxyHotSwapBack = swapProxyA;
    console.log('Hot-swapped ProxyBridge back to upstream proxy:', swapProxyA.mode, swapProxyA.target);

    console.log('Testing 6/6: browserscan.net, iphey.com, pixelscan.net/fingerprint-check (honest open check, 0 CAPTCHA bypass)...');
    report.sites.browserscan = await runOptionalRiskSite(pageA, 'https://www.browserscan.net/', '08-browserscan-profileA.png', 10000);
    report.sites.iphey = await runOptionalRiskSite(pageA, 'https://iphey.com/', '09-iphey-profileA.png', 10000);
    report.sites.pixelscan = await runOptionalRiskSite(pageA, 'https://pixelscan.net/fingerprint-check', '10-pixelscan-profileA.png', 12000);

    // Cleanly close our two test profiles & delete them if we used sharedRoot
    await tauriInvoke(mgrPage, 'close_profile', { id: profileAId }).catch(() => {});
    await tauriInvoke(mgrPage, 'close_profile', { id: profileBId }).catch(() => {});
    if (useDataDir === sharedRoot) {
      await tauriInvoke(mgrPage, 'delete_profiles', { ids: [profileAId, profileBId], permanent: true }).catch(() => {});
    }
  } finally {
    if (browserA) await browserA.close().catch(() => {});
    if (browserB) await browserB.close().catch(() => {});
    if (appBrowser) await appBrowser.close().catch(() => {});
    appProc.kill('SIGTERM');
    await new Promise((r) => setTimeout(r, 1000));
    const fg = await watcher.stopAndCount(report.trackedPids);
    report.foregroundActivations = fg;
    console.log(`Observed foreground activations (all tracked PIDs): ${fg.count}`, fg.matches);
    try {
      fs.rmSync(tempDataDir, { recursive: true, force: true });
    } catch {
      // ignore
    }
    report.finishedAt = new Date().toISOString();
    fs.writeFileSync(path.join(OUT_DIR, 'report.json'), JSON.stringify(report, null, 2), 'utf8');
  }

  // Hard verification assertions!
  if (report.foregroundActivations.count !== 0) {
    throw new Error(`Foreground activation violation: ${JSON.stringify(report.foregroundActivations)}`);
  }
  if (report.profiles.nativeA.webdriver !== false || report.profiles.nativeB.webdriver !== false) {
    throw new Error(`navigator.webdriver leak detected! A=${report.profiles.nativeA.webdriver} B=${report.profiles.nativeB.webdriver}`);
  }
  if (report.sites.sannysoft.failedRows.length > 0) {
    throw new Error(`Sannysoft failed rows: ${JSON.stringify(report.sites.sannysoft.failedRows)}`);
  }
  if (report.sites.webrtc.data.tableLocalIps.length > 0) {
    throw new Error(`WebRTC local IP leak detected: ${JSON.stringify(report.sites.webrtc.data.tableLocalIps)}`);
  }
  if (!report.sites.canvas.profileA_stable || !report.sites.canvas.distinctAB) {
    throw new Error(`Canvas stability/isolation failed: ${JSON.stringify(report.sites.canvas)}`);
  }
  if (!report.sites.webgl.distinctAB) {
    throw new Error(`WebGL isolation failed: ${JSON.stringify(report.sites.webgl)}`);
  }
  console.log('ALL_V21_ANTIDETECT_CHECKS_PASSED');
}

main().catch((err) => {
  console.error('V21_ANTIDETECT_FAILED:', err);
  process.exit(1);
});
