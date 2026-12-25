/**
 * LumaBrowse v3.1.0 Personal Modular Workbench Real-App E2E & Visual QA Suite
 *
 * Runs strictly in background mode (LUMA_TEST_BACKGROUND=1 + Watch-Foreground.ps1)
 * with Observed foreground activations: 0, capturing 8 clean 1440x900 screenshots
 * into artifacts/v3.1.0-qa/ plus artifacts/v3.1.0-qa/report.json.
 */

import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { spawn } from 'node:child_process';
import { chromium } from 'playwright';

const ROOT = path.resolve(import.meta.dirname, '..');
const OUT_DIR = path.join(ROOT, 'artifacts', 'v3.1.0-qa');
fs.mkdirSync(OUT_DIR, { recursive: true });

function parseArgs() {
  const args = process.argv.slice(2);
  let exePath = path.join(os.tmpdir(), 'LumaBrowse-v310-qa', 'LumaBrowse.exe');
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

function startDownloadFixtureServer() {
  const payload = Buffer.alloc(262_144);
  for (let i = 0; i < payload.length; i++) {
    payload[i] = (i * 37 + 13) & 0xff;
  }
  const sha256 = crypto.createHash('sha256').update(payload).digest('hex');

  const server = http.createServer((req, res) => {
    const urlPath = req.url || '/';
    if (req.method === 'HEAD') {
      res.writeHead(200, {
        'Content-Type': 'application/octet-stream',
        'Content-Length': String(payload.length),
        'Accept-Ranges': 'bytes',
        'Content-Disposition': 'attachment; filename="LumaBrowse-Sample-Pack-v3.1.0.bin"',
      });
      res.end();
      return;
    }
    if (urlPath.includes('LumaBrowse-Sample-Pack')) {
      const range = req.headers.range;
      if (range && range.startsWith('bytes=')) {
        const start = Number(range.replace('bytes=', '').split('-')[0]) || 0;
        const slice = payload.subarray(start);
        res.writeHead(206, {
          'Content-Type': 'application/octet-stream',
          'Content-Length': String(slice.length),
          'Content-Range': `bytes ${start}-${payload.length - 1}/${payload.length}`,
          'Accept-Ranges': 'bytes',
          'Content-Disposition': 'attachment; filename="LumaBrowse-Sample-Pack-v3.1.0.bin"',
        });
        res.end(slice);
        return;
      }
      res.writeHead(200, {
        'Content-Type': 'application/octet-stream',
        'Content-Length': String(payload.length),
        'Accept-Ranges': 'bytes',
        'Content-Disposition': 'attachment; filename="LumaBrowse-Sample-Pack-v3.1.0.bin"',
      });
      res.end(payload);
      return;
    }
    res.writeHead(404);
    res.end('Not found');
  });

  return new Promise((resolve, reject) => {
    server.listen(0, '127.0.0.1', () => {
      const port = server.address().port;
      resolve({
        url: `http://127.0.0.1:${port}/downloads/LumaBrowse-Sample-Pack-v3.1.0.bin`,
        payloadSize: payload.length,
        sha256,
        close: () => new Promise((r) => server.close(() => r())),
      });
    });
    server.once('error', reject);
  });
}

async function waitForHttp(url, timeoutMs = 30000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const res = await fetch(url);
      if (res.ok) return await res.json();
    } catch {
      // retry
    }
    await new Promise((r) => setTimeout(r, 180));
  }
  throw new Error(`Timed out waiting for ${url}`);
}

async function waitForCondition(fn, timeoutMs = 25000, intervalMs = 150, label = 'condition') {
  const deadline = Date.now() + timeoutMs;
  let lastErr = null;
  while (Date.now() < deadline) {
    try {
      const v = await fn();
      if (v) return v;
    } catch (e) {
      lastErr = e;
    }
    await new Promise((r) => setTimeout(r, intervalMs));
  }
  throw new Error(`Timed out waiting for ${label}${lastErr ? `: ${lastErr}` : ''}`);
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
      const pidSet = new Set([...trackedPids].filter(Boolean).map(String));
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

async function invoke(page, cmd, args = {}) {
  return page.evaluate(({ c, a }) => window.__TAURI_INTERNALS__.invoke(c, a), { c: cmd, a: args });
}

const USER_HOME_NORM = os.homedir().replace(/\\/g, '/').toLowerCase();
const USER_NAME_LOW = os.userInfo().username.toLowerCase();

async function assertCleanLayout(page, label, report) {
  const audit = await page.evaluate(
    ({ homeNorm, userLow }) => {
      const antNodes = document.querySelectorAll('[class*="ant-"]').length;
      const htmlOverflow =
        document.documentElement.scrollWidth > document.documentElement.clientWidth + 1;
      const bodyTextNorm = (document.body?.innerText || '').replace(/\\/g, '/').toLowerCase();
      const leaksPersonalPath =
        (homeNorm.length > 3 && bodyTextNorm.includes(homeNorm)) ||
        (userLow.length > 1 && bodyTextNorm.includes(`/users/${userLow}`));
      return {
        antNodes,
        htmlOverflow,
        scrollWidth: document.documentElement.scrollWidth,
        clientWidth: document.documentElement.clientWidth,
        leaksPersonalPath,
      };
    },
    { homeNorm: USER_HOME_NORM, userLow: USER_NAME_LOW }
  );
  report.layoutAudits[label] = audit;
  if (audit.antNodes !== 0) {
    throw new Error(`Found ${audit.antNodes} .ant-* nodes on ${label}`);
  }
  if (audit.htmlOverflow) {
    throw new Error(
      `Horizontal overflow on ${label}: scrollWidth=${audit.scrollWidth} > clientWidth=${audit.clientWidth}`
    );
  }
  if (audit.leaksPersonalPath) {
    throw new Error(`Personal user home path leaked into visible DOM on ${label}!`);
  }
}

async function setTheme(page, theme) {
  await page.click('[data-testid="topbar-appearance-btn"]');
  await page.waitForSelector('[data-testid="appearance-popover"]', { timeout: 5000 });
  await page.click(`[data-testid="theme-opt-${theme}"]`);
  await page.waitForTimeout(160);
  await page.keyboard.press('Escape');
  await page.waitForTimeout(200);
  await page.evaluate(() => {
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
  });
  await page.mouse.move(10, 10);
  await page.waitForTimeout(180);
}

async function main() {
  const { exePath } = parseArgs();
  if (!fs.existsSync(exePath)) throw new Error(`Executable not found: ${exePath}`);

  const watcher = startForegroundWatcher();
  await watcher.ready;

  const trackedPids = new Set();
  const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-v310-qa-'));
  const downloadDir = path.join(dataDir, 'Downloads', 'LumaBrowse');
  const samplePluginDir = path.join(dataDir, 'sample-local-plugin');
  fs.mkdirSync(downloadDir, { recursive: true });
  fs.mkdirSync(samplePluginDir, { recursive: true });
  fs.writeFileSync(
    path.join(samplePluginDir, 'luma-plugin.json'),
    JSON.stringify(
      {
        id: 'community.ai-research-kit',
        name: 'AI 文献情报小组件',
        version: '1.1.0',
        description: '本地 MIT 插件清单示例：一键在独立隔离环境直达科研文献检索台',
        category: 'tool',
        kind: 'web_tool',
        icon: 'sparkles',
        author: 'LumaCommunity',
        permissions: ['本地清单', '隔离窗直开'],
        entryUrl: 'https://example.com/research',
      },
      null,
      2
    )
  );

  // Also prepare a malicious path-traversal plugin manifest to prove strict rejection
  const badPluginDir = path.join(dataDir, 'bad-traversal-plugin');
  fs.mkdirSync(badPluginDir, { recursive: true });
  fs.writeFileSync(
    path.join(badPluginDir, 'luma-plugin.json'),
    JSON.stringify({
      id: 'evil.escape',
      name: 'Evil Traversal',
      entryPath: '../../Windows/System32/cmd.exe',
      entryUrl: 'https://example.com/',
    })
  );

  const fixture = await startDownloadFixtureServer();
  const deadPort = await getFreePort();
  const cdpPort = await getFreePort();

  const report = {
    version: '3.1.0',
    exePath,
    timestamp: new Date().toISOString(),
    checks: {},
    layoutAudits: {},
    screenshots: [],
    consoleErrors: [],
    pageErrors: [],
    foregroundActivations: 0,
    passed: false,
  };

  let child = null;
  let browser = null;
  let page = null;

  const snap = async (filename) => {
    await page.evaluate(() => {
      if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
    });
    await page.mouse.move(8, 8);
    await page.waitForTimeout(220);
    const out = path.join(OUT_DIR, filename);
    await page.screenshot({ path: out });
    report.screenshots.push(out);
    console.log(`[Screenshot] ${filename}`);
  };

  try {
    child = spawn(exePath, [], {
      cwd: path.dirname(exePath),
      env: {
        ...process.env,
        LUMA_DATA_DIR: dataDir,
        LUMA_TEST_BACKGROUND: '1',
        LUMA_TEST_CDP_PORT: String(cdpPort),
      },
      stdio: 'ignore',
      windowsHide: true,
    });
    trackedPids.add(child.pid);

    await waitForHttp(`http://127.0.0.1:${cdpPort}/json/version`, 30000);
    browser = await chromium.connectOverCDP(`http://127.0.0.1:${cdpPort}`);
    page = browser.contexts()[0].pages()[0];
    await page.setViewportSize({ width: 1440, height: 900 });

    page.on('console', (m) => {
      if (m.type() === 'error') report.consoleErrors.push(m.text());
    });
    page.on('pageerror', (e) => report.pageErrors.push(String(e)));

    await waitForCondition(
      () => page.evaluate(() => Boolean(window.__TAURI_INTERNALS__ && document.querySelector('[data-testid="luma-shell"]'))),
      20000,
      150,
      'luma-shell ready'
    );
    await page.waitForTimeout(500);

    // Seed clean generic profiles (no real credentials or personal paths!)
    const boot0 = await invoke(page, 'get_bootstrap_state');
    const fpJp = await invoke(page, 'generate_fingerprint', { os: 'windows', current: null, scope: 'all', alignKernelMajor: '148' });
    const fpUs = await invoke(page, 'generate_fingerprint', { os: 'macos', current: null, scope: 'all', alignKernelMajor: '148' });
    fpJp.timezone = 'Asia/Tokyo';
    fpUs.timezone = 'America/Los_Angeles';
    await invoke(page, 'save_profile', {
      id: 0,
      count: 1,
      config: { ...boot0.prefs.quick, name: '东京电商环境 · 01', group: '跨境运营', note: '主店铺隔离环境', fingerprint: fpJp },
    });
    await invoke(page, 'save_profile', {
      id: 0,
      count: 1,
      config: { ...boot0.prefs.quick, name: '美西创作环境 · 02', group: '内容创作', note: '海外视频与云盘专用', fingerprint: fpUs },
    });
    // Set isolated download directory inside temp QA folder (note: displayed cleanly via formatDisplayPath!)
    await invoke(page, 'set_workbench_download_dir', { dir: downloadDir });

    // Check 0: Verify default Browser Mode isolation (NO workbench nav items in Browser sidebar)
    const browserModeWbCount = await page.locator('[data-wb-nav]').count();
    if (browserModeWbCount !== 0) {
      throw new Error(`Expected 0 workbench nav links in Browser mode, got ${browserModeWbCount}`);
    }
    report.checks.browserSpacePureAtBoot = true;

    // 1. Switch to Independent Workbench Space -> Desktop Bento Canvas
    await page.click('[data-testid="space-workbench-btn"]');
    await page.waitForSelector('[data-testid="workbench-canvas-page"]', { timeout: 10000 });
    await page.waitForTimeout(450);

    // Verify 1380px zero overflow too
    await page.setViewportSize({ width: 1380, height: 860 });
    await page.waitForTimeout(180);
    await assertCleanLayout(page, 'workbench-canvas-1380', report);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.waitForTimeout(220);
    await assertCleanLayout(page, 'workbench-canvas-1440', report);

    await snap('01-workbench-desktop-canvas.png');
    report.checks.desktopCanvasRendered = true;

    // 2. Customize Mode + S/M/L/XL Resize + Modular Widget Library Drawer
    await page.click('[data-testid="wb-toggle-edit-btn"]');
    await page.waitForTimeout(220);
    const editAttr = await page.getAttribute('[data-testid="workbench-canvas-page"]', 'data-edit-mode');
    if (editAttr !== 'true') throw new Error('Edit mode did not activate');

    // Resize sticky note widget from S -> M and verify data-widget-size updates
    await page.click('[data-testid="widget-size-w-note-default-M"]');
    await page.waitForTimeout(180);
    const resizedVal = await page.getAttribute('[data-testid="bento-widget-w-note-default"]', 'data-widget-size');
    if (resizedVal !== 'M') throw new Error(`Expected widget size M, got ${resizedVal}`);
    // Restore to S so Bento layout stays crisp
    await page.click('[data-testid="widget-size-w-note-default-S"]');
    await page.waitForTimeout(150);

    // Open Modular Widget Library Drawer while edit mode is visible
    await page.click('[data-testid="wb-add-widget-btn"]');
    await page.waitForSelector('[data-testid="wb-widget-library-drawer"]', { timeout: 5000 });
    await page.waitForTimeout(320);
    await assertCleanLayout(page, 'workbench-customize-drawer', report);
    await snap('02-workbench-customize-drawer.png');

    // Close drawer & exit edit mode
    await page.keyboard.press('Escape');
    await page.waitForTimeout(220);
    await page.click('[data-testid="wb-toggle-edit-btn"]');
    await page.waitForTimeout(200);

    // Import valid local luma-plugin.json + verify path traversal rejection
    const importedPlugin = await invoke(page, 'import_local_workbench_plugin', {
      folderPath: samplePluginDir,
    });
    if (!importedPlugin || importedPlugin.id !== 'community.ai-research-kit') {
      throw new Error(`Local manifest import failed: ${JSON.stringify(importedPlugin)}`);
    }
    let traversalRejected = false;
    try {
      await invoke(page, 'import_local_workbench_plugin', { folderPath: badPluginDir });
    } catch {
      traversalRejected = true;
    }
    if (!traversalRejected) {
      throw new Error('Path traversal luma-plugin.json MUST be rejected!');
    }

    // Create a custom tool card too
    const customCard = await invoke(page, 'save_custom_workbench_plugin', {
      input: {
        name: 'AI 知识库卡片',
        description: '快速打开个人知识库并绑定专属环境',
        category: 'tool',
        icon: 'globe',
        entryUrl: 'https://example.com/notes',
        defaultProfileId: 1,
        pinToSidebar: true,
      },
    });
    report.checks.pluginImportAndCustomCard = {
      importedId: importedPlugin.id,
      traversalRejected,
      customCardId: customCard.id,
    };
    console.log('[Check] Plugin import + traversal guard + custom card PASS');

    // 3. Full Video Downloader Module
    await page.click('[data-wb-nav="video-downloader"]');
    await page.waitForSelector('[data-testid="video-downloader-page"]', { timeout: 8000 });
    await page.waitForTimeout(350);
    const engineStatus = await invoke(page, 'detect_media_engine');
    await page.fill('[data-testid="video-url-input"]', 'https://www.bilibili.com/video/BV1xx411c7mD');
    await page.click('[data-testid="video-preset-1080p"]');
    await page.waitForTimeout(200);
    await assertCleanLayout(page, 'video-downloader-full', report);
    await snap('03-video-downloader-full.png');
    report.checks.videoDownloaderModule = {
      ytDlpDetected: Boolean(engineStatus.ytDlp?.installed),
      ffmpegDetected: Boolean(engineStatus.ffmpeg?.installed),
      nodeDetected: Boolean(engineStatus.node?.installed),
    };
    console.log('[Check] Video Downloader full view PASS:', JSON.stringify(report.checks.videoDownloaderModule));

    // 4. Full Cloud Drive Downloader Module + 17-Drive Share Text Parsing + Real HTTP Direct Download
    await page.click('[data-wb-nav="cloud-drive"]');
    await page.waitForSelector('[data-testid="cloud-drive-page"]', { timeout: 8000 });
    await page.waitForTimeout(300);

    const sampleShareText = [
      '链接：https://pan.baidu.com/s/1LumaDemoSample 提取码：xy9z',
      '夸克资源 https://pan.quark.cn/s/9876543210ab?pwd=qwer',
      '阿里云盘 https://www.alipan.com/s/aliyunDemo888 访问码：8899',
      'TeraBox https://www.terabox.com/s/1TeraDemo888 提取码：tb66',
      `本地直链 ${fixture.url}`,
    ].join('\n');
    await page.fill('[data-testid="cloud-smart-input"]', sampleShareText);
    await page.waitForSelector('[data-testid="cloud-parsed-item-baidu"]', { timeout: 6000 });
    await page.waitForSelector('[data-testid="cloud-parsed-item-quark"]', { timeout: 6000 });
    await page.waitForSelector('[data-testid="cloud-parsed-item-aliyun"]', { timeout: 6000 });
    await page.waitForSelector('[data-testid="cloud-parsed-item-terabox"]', { timeout: 6000 });
    await page.waitForSelector('[data-testid="cloud-parsed-item-direct_http"]', { timeout: 6000 });

    // Fill Direct URL and probe real loopback HTTP server
    await page.fill('[data-testid="cloud-direct-url-input"]', fixture.url);
    await page.click('[data-testid="cloud-direct-probe-btn"]');
    await page.waitForSelector('[data-testid="cloud-probe-result"]', { timeout: 8000 });
    // Dismiss transient toast so screenshot subtitle stays unobstructed
    await page.evaluate(() => {
      document.querySelectorAll('[data-testid="toast-close"], button[aria-label="关闭通知"]').forEach((el) => el.click());
    }).catch(() => {});
    await page.waitForTimeout(3200);
    await assertCleanLayout(page, 'cloud-drive-full', report);
    await snap('04-cloud-drive-full.png');

    // Start REAL local HTTP direct download via UI button!
    await page.click('[data-testid="cloud-direct-download-btn"]');
    const completedTransfer = await waitForCondition(
      async () => {
        const list = await invoke(page, 'list_transfers');
        return list.find((t) => t.source === 'cloud' && t.status === 'completed') || null;
      },
      15000,
      150,
      'real HTTP direct download completion'
    );

    // Verify downloaded file on disk is 100% byte-for-byte identical!
    const downloadedBytes = fs.readFileSync(completedTransfer.outputPath);
    const actualSha = crypto.createHash('sha256').update(downloadedBytes).digest('hex');
    if (downloadedBytes.length !== fixture.payloadSize || actualSha !== fixture.sha256) {
      throw new Error(
        `Downloaded file mismatch! size=${downloadedBytes.length}/${fixture.payloadSize} sha=${actualSha}/${fixture.sha256}`
      );
    }
    report.checks.realDirectHttpDownload = {
      transferId: completedTransfer.id,
      bytes: downloadedBytes.length,
      sha256Match: true,
    };
    console.log('[Check] Real loopback HTTP download + SHA-256 verification PASS');

    // Also verify v3.0.1 bound explicit proxy isolation regression: dead explicit proxy MUST fail download (never leak to direct/system!)
    const [deadProxyProfileId] = await invoke(page, 'save_profile', {
      id: 0,
      count: 1,
      config: {
        ...boot0.prefs.quick,
        name: '隔离代理校验窗口',
        proxy: `http://127.0.0.1:${deadPort}`,
        fingerprint: fpJp,
      },
    });
    const deadRec = await invoke(page, 'start_direct_download', {
      input: {
        url: fixture.url,
        fileName: 'must-not-download.bin',
        profileId: deadProxyProfileId,
      },
    });
    const deadFinal = await waitForCondition(
      async () => {
        const list = await invoke(page, 'list_transfers');
        const hit = list.find((t) => t.id === deadRec.id);
        return hit && (hit.status === 'failed' || hit.status === 'completed') ? hit : null;
      },
      12000,
      150,
      'dead proxy transfer termination'
    );
    if (deadFinal.status !== 'failed') {
      throw new Error(`Dead explicit proxy download MUST fail, got status=${deadFinal.status}`);
    }
    // Remove the synthetic failed security-check row & temp profile so QA screenshots stay pristine!
    await invoke(page, 'remove_transfer', { id: deadRec.id });
    await invoke(page, 'delete_profiles', { ids: [deadProxyProfileId], permanent: true });
    report.checks.boundProxyStrictIsolationRegression = { deadProxyFailedWithoutLeak: true };
    console.log('[Check] Bound proxy strict isolation regression PASS');

    // 5. Full Unified Transfer Queue View showing the real completed download (strictly asserting completed UI state!)
    await page.click('[data-wb-nav="transfers"]');
    await page.waitForSelector('[data-testid="workbench-transfers-page"]', { timeout: 8000 });
    await page.waitForSelector(
      `[data-testid="transfer-row-${completedTransfer.id}"][data-transfer-status="completed"]`,
      { timeout: 8000 }
    );
    const removedStillPresent = await page
      .locator(`[data-testid="transfer-row-${deadRec.id}"]`)
      .count();
    if (removedStillPresent !== 0) {
      throw new Error('Removed failed transfer row still visible in Transfer Queue UI!');
    }
    await page.waitForTimeout(280);
    await assertCleanLayout(page, 'transfer-queue-live', report);
    await snap('05-transfer-queue-live.png');

    // 6. Switch Back to Browser Space -> verify 100% pure isolated browser view
    await page.click('[data-testid="space-browser-btn"]');
    await page.waitForSelector('[data-nav="windows"]', { timeout: 8000 });
    await page.waitForTimeout(400);
    const wbLinksInBrowser = await page.locator('[data-wb-nav]').count();
    if (wbLinksInBrowser !== 0) {
      throw new Error(`Workbench nav leaked into Browser mode! count=${wbLinksInBrowser}`);
    }
    await assertCleanLayout(page, 'browser-mode-isolated', report);
    await snap('06-browser-mode-isolated.png');
    report.checks.browserSpaceIsolationVerified = true;

    // 7. Ctrl+K Cross-Space Command Palette searching Workbench / 视频下载 / 网盘下载
    await page.click('[data-testid="topbar-cmd-k"]');
    await page.waitForSelector('[data-testid="cmd-palette-input"]', { timeout: 5000 });
    await page.fill('[data-testid="cmd-palette-input"]', '下载');
    await page.waitForTimeout(260);
    const paletteText = await page.locator('[data-testid="command-palette-dialog"]').innerText();
    if (!paletteText.includes('视频下载') || !paletteText.includes('网盘下载')) {
      throw new Error(`Command palette missing 视频下载/网盘下载 entries: ${paletteText.slice(0, 300)}`);
    }
    await snap('07-command-palette-workbench.png');

    // Jump straight from Command Palette to Workbench Canvas
    await page.fill('[data-testid="cmd-palette-input"]', '桌面小组件画布');
    await page.waitForTimeout(180);
    await page.keyboard.press('Enter');
    await page.waitForSelector('[data-testid="workbench-canvas-page"]', { timeout: 8000 });
    await page.waitForTimeout(300);
    report.checks.commandPaletteCrossSpaceJump = true;

    // 8. Obsidian Dark Mode Workbench Desktop Canvas
    await setTheme(page, 'dark');
    await page.waitForTimeout(350);
    await assertCleanLayout(page, 'workbench-dark-mode', report);
    await snap('08-workbench-dark-mode.png');

    if (report.consoleErrors.length > 0 || report.pageErrors.length > 0) {
      throw new Error(
        `Runtime errors detected: console=${JSON.stringify(report.consoleErrors)} page=${JSON.stringify(report.pageErrors)}`
      );
    }

    report.passed = true;
  } finally {
    if (page) {
      try {
        await invoke(page, 'close_all_profiles');
      } catch {
        // ignore
      }
    }
    if (browser) await browser.close().catch(() => {});
    if (child && !child.killed) {
      child.kill('SIGTERM');
      await new Promise((r) => setTimeout(r, 700));
    }
    await fixture.close().catch(() => {});
    const fg = await watcher.stopAndCount(trackedPids);
    report.foregroundActivations = fg.count;
    report.foregroundMatches = fg.matches;
    fs.writeFileSync(path.join(OUT_DIR, 'report.json'), JSON.stringify(report, null, 2));
    try {
      fs.rmSync(dataDir, { recursive: true, force: true });
    } catch {
      // ignore
    }
  }

  console.log(`Observed foreground activations: ${report.foregroundActivations}`);
  if (report.foregroundActivations !== 0) {
    throw new Error(`Foreground activation violation: ${report.foregroundActivations}`);
  }
  if (!report.passed) {
    throw new Error('LumaBrowse v3.1.0 E2E suite failed');
  }
  console.log('ALL LumaBrowse v3.1.0 E2E + 8-SCREENSHOT CHECKS PASSED (0 errors, 0 foreground activations)!');
}

main().catch((err) => {
  console.error('FAIL:', err);
  process.exit(1);
});
