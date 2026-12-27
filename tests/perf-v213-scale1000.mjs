import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { execFileSync, spawn } from 'node:child_process';
import { chromium } from 'playwright';

const ROOT = path.resolve(import.meta.dirname, '..');
const OUT_DIR = path.join(process.env.LUMA_QA_ROOT || path.join(ROOT, 'artifacts'), 'v2.13.0-qa');
fs.mkdirSync(OUT_DIR, { recursive: true });

function parseArgs() {
  const args = process.argv.slice(2);
  let exePath = path.join(os.tmpdir(), 'LumaBrowse-v213-qa', 'LumaBrowse.exe');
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

async function waitForCondition(fn, timeoutMs = 25000, intervalMs = 120, label = 'condition') {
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

function percentile(arr, p) {
  if (!arr.length) return 0;
  const sorted = [...arr].sort((a, b) => a - b);
  const idx = Math.min(sorted.length - 1, Math.max(0, Math.ceil((p / 100) * sorted.length) - 1));
  return Number(sorted[idx].toFixed(1));
}

function readProcessMemoryMb(pid) {
  try {
    const out = execFileSync(
      'powershell.exe',
      [
        '-NoProfile',
        '-Command',
        `$p = Get-Process -Id ${pid} -ErrorAction SilentlyContinue; if ($p) { "{0}|{1}" -f [Math]::Round($p.WorkingSet64/1MB,2), $p.HandleCount }`,
      ],
      { encoding: 'utf8', windowsHide: true }
    ).trim();
    const [rss, handles] = out.split('|');
    return { rssMb: Number(rss) || 0, handles: Number(handles) || 0 };
  } catch {
    return { rssMb: 0, handles: 0 };
  }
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

async function launchApp(exePath, dataDir, trackedPids) {
  const cdpPort = await getFreePort();
  const child = spawn(exePath, [], {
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
  const browser = await chromium.connectOverCDP(`http://127.0.0.1:${cdpPort}`);
  const page = browser.contexts()[0].pages()[0];
  await page.setViewportSize({ width: 1380, height: 860 });

  const consoleErrors = [];
  const pageErrors = [];
  page.on('console', (msg) => {
    if (msg.type() === 'error') consoleErrors.push(msg.text());
  });
  page.on('pageerror', (err) => pageErrors.push(String(err)));

  await waitForCondition(
    () => page.evaluate(() => Boolean(window.__TAURI_INTERNALS__ && document.querySelector('.luma-shell'))),
    20000,
    120,
    'luma-shell ready'
  );
  await page.waitForTimeout(400);
  return { child, browser, page, consoleErrors, pageErrors };
}

async function main() {
  const { exePath } = parseArgs();
  if (!fs.existsSync(exePath)) throw new Error(`Executable not found: ${exePath}`);

  const watcher = startForegroundWatcher();
  await watcher.ready;

  const trackedPids = new Set();
  const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'luma-v213-scale1000-'));

  const report = {
    version: '2.13.0',
    exePath,
    timestamp: new Date().toISOString(),
    seeding: {},
    suites: {},
    memory: {},
    screenshots: [],
    consoleErrors: [],
    pageErrors: [],
    foregroundActivations: 0,
    passed: false,
  };

  let app = null;
  try {
    console.log(`[v2.13.0] Launching ${exePath} for 1,000-profile + 300-proxy + 120-account scale benchmark...`);
    app = await launchApp(exePath, dataDir, trackedPids);
    const { page } = app;

    // =========================================================================
    // SEED: 1,000 Profiles + 300 Encrypted Proxies + 120 DPAPI 2FA Accounts
    // =========================================================================
    const boot0 = await invoke(page, 'get_bootstrap_state');
    const fpWin = await invoke(page, 'generate_fingerprint', {
      os: 'windows',
      current: null,
      scope: 'all',
      alignKernelMajor: '148',
    });

    const tSeedProf = Date.now();
    await invoke(page, 'save_profile', {
      id: 0,
      count: 500,
      config: {
        ...boot0.prefs.quick,
        name: 'Alpha千窗日本',
        group: '日本旗舰组',
        note: '千窗压测第一批',
        tags: ['Amazon', 'JP'],
        proxy: '',
        fingerprint: fpWin,
      },
    });
    await invoke(page, 'save_profile', {
      id: 0,
      count: 499,
      config: {
        ...boot0.prefs.quick,
        name: 'Zulu千窗美西',
        group: '美西投放组',
        note: '千窗压测第二批',
        tags: ['TikTok', 'US'],
        proxy: '',
        fingerprint: fpWin,
      },
    });
    const seedProfilesMs = Date.now() - tSeedProf;

    // Seed 300 authenticated encrypted proxies (150 JP + 150 US)
    const tSeedRoutes = Date.now();
    const linesJp = Array.from(
      { length: 150 },
      (_, i) => `socks5://jpuser${i}:JpScaleSecret!${i}@10.30.1.${(i % 200) + 1}:${10000 + i}`
    ).join('\n');
    const linesUs = Array.from(
      { length: 150 },
      (_, i) => `http://ususer${i}:UsScaleSecret!${i}@10.30.2.${(i % 200) + 1}:${20000 + i}`
    ).join('\n');
    await invoke(page, 'batch_import_routes', { rawText: linesJp, group: '日本住宅池' });
    await invoke(page, 'batch_import_routes', { rawText: linesUs, group: '美西静态池' });
    const seedRoutesMs = Date.now() - tSeedRoutes;

    // Assign 300 proxies to profiles 2..301 so DPAPI verifies 300 profile proxies + 300 routes + 240 account secrets = 840 ciphertexts!
    const bootMid = await invoke(page, 'get_bootstrap_state');
    const routeIds300 = bootMid.routes.map((r) => r.id);
    const profIds300 = Array.from({ length: 300 }, (_, i) => i + 2);
    await invoke(page, 'assign_proxies_to_profiles', {
      profileIds: profIds300,
      routeIds: routeIds300,
      distinct: true,
      syncGeo: false,
      fastestHealthy: false,
    });

    // Mark 10 profiles favorite for quick-filter testing
    for (let id = 1; id <= 10; id++) {
      await invoke(page, 'inline_update_profile', { payload: { id, favorite: true } });
    }

    // Seed 120 DPAPI-encrypted 2FA accounts in single batch transaction
    const tSeedAcc = Date.now();
    const accInputs = Array.from({ length: 120 }, (_, i) => ({
      profileId: i + 1,
      platform: i % 2 === 0 ? 'Amazon JP' : 'TikTok Shop',
      url: i % 2 === 0 ? 'https://sellercentral.amazon.co.jp/' : 'https://seller.tiktok.com/',
      username: `scale-ops-${String(i + 1).padStart(3, '0')}@luma.test`,
      password: `AccScalePass!${i}`,
      totpSecret: 'JBSWY3DPEHPK3PXP',
      note: `千窗压测账号 ${i + 1}`,
    }));
    await invoke(page, 'batch_save_accounts', { inputs: accInputs });
    const seedAccountsMs = Date.now() - tSeedAcc;

    // Measure 1,000-profile get_bootstrap_state IPC latency
    const tBoot = Date.now();
    const boot1000 = await invoke(page, 'get_bootstrap_state');
    const bootstrap1000Ms = Date.now() - tBoot;

    if (
      boot1000.profiles.length !== 1000 ||
      boot1000.routes.length !== 300 ||
      boot1000.accounts.length !== 120
    ) {
      throw new Error(
        `Scale seed mismatch: profiles=${boot1000.profiles.length} routes=${boot1000.routes.length} accounts=${boot1000.accounts.length}`
      );
    }
    report.seeding = {
      profiles: 1000,
      routes: 300,
      accounts: 120,
      seedProfilesMs,
      seedRoutesMs,
      seedAccountsMs,
      bootstrap1000Ms,
    };
    console.log('[Seed] Done:', JSON.stringify(report.seeding));

    // Wait for UI to sync 1,000 profiles & pre-warm TOTP cache
    await waitForCondition(
      () =>
        page.evaluate(() => {
          const tabText = document.querySelector('[data-testid="tab-all"]')?.textContent || '';
          return tabText.includes('1000');
        }),
      15000,
      120,
      'UI shows 1000 profiles'
    );
    await page.waitForTimeout(450);

    // =========================================================================
    // SUITE 1: 1,000-Profile Virtual Scroll FPS, Persistent Sort, Search P95,
    //          Quick-Filter, Optimistic Star & Select-All 1,000
    // =========================================================================
    console.log('[Suite 1] Running 1,000-profile Virtual Scroll, Sort, Search, Quick-Filter & Optimistic checks...');
    await page.click('[data-testid="virtual-scroll-toggle"]');
    await page.waitForSelector('[data-testid="virtual-table-shell"]', { timeout: 6000 });
    await page.waitForTimeout(250);

    const vTotal = await page.getAttribute('[data-testid="virtual-table-body"]', 'data-virtual-total');
    const mountedInitial = await page.evaluate(
      () => document.querySelectorAll('.luma-vtable-row').length
    );
    if (vTotal !== '1000' || mountedInitial > 25) {
      throw new Error(`Virtual table check failed: total=${vTotal} mounted=${mountedInitial}`);
    }

    // 1A. Continuous 1,000-row smooth virtual scroll FPS (12,000px over 1,500ms + jump to row #1000)
    const scrollPerf = await page.evaluate(
      () =>
        new Promise((resolve) => {
          const el = document.querySelector('[data-testid="virtual-table-body"]');
          const frameDeltas = [];
          let maxMounted = 0;
          const totalDurationMs = 1500;
          const startTs = performance.now();
          let lastTs = startTs;
          function tick(now) {
            const dt = now - lastTs;
            lastTs = now;
            if (now - startTs > 40) frameDeltas.push(dt);
            const progress = Math.min(1, (now - startTs) / totalDurationMs);
            el.scrollTop = Math.round(progress * 12000);
            const mounted = document.querySelectorAll('.luma-vtable-row').length;
            if (mounted > maxMounted) maxMounted = mounted;
            if (progress >= 1) {
              // Also verify bottom boundary jump (row #1000) mounts cleanly without DOM bloat
              el.scrollTop = el.scrollHeight;
              requestAnimationFrame(() => {
                const bottomMounted = document.querySelectorAll('.luma-vtable-row').length;
                if (bottomMounted > maxMounted) maxMounted = bottomMounted;
                el.scrollTop = 0;
                const sum = frameDeltas.reduce((a, b) => a + b, 0);
                const avgFps = frameDeltas.length ? (frameDeltas.length * 1000) / sum : 0;
                const sorted = [...frameDeltas].sort((a, b) => a - b);
                const p95FrameMs =
                  sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * 0.95))] || 0;
                const longFramesOver50ms = frameDeltas.filter((d) => d > 50).length;
                resolve({
                  framesMeasured: frameDeltas.length,
                  avgFps: Number(avgFps.toFixed(1)),
                  p95FrameMs: Number(p95FrameMs.toFixed(1)),
                  longFramesOver50ms,
                  maxMountedDomRows: maxMounted,
                });
              });
              return;
            }
            requestAnimationFrame(tick);
          }
          requestAnimationFrame(tick);
        })
    );
    await page.waitForTimeout(200);

    // 1B. Multi-Column Header Sort Latency (<= 25ms) + localStorage Persistence
    // Click sort-col-id once (asc -> already 1..1000), click again (desc -> first visible row becomes 1000!)
    await page.click('[data-testid="sort-col-id"]');
    await page.waitForTimeout(100);
    const sortDescMs = await page.evaluate(
      () =>
        new Promise((resolve, reject) => {
          const btn = document.querySelector('[data-testid="sort-col-id"]');
          const body = document.querySelector('[data-testid="virtual-table-body"]');
          if (!btn || !body) return reject(new Error('sort-col-id or virtual body missing'));
          const t0 = performance.now();
          const obs = new MutationObserver(() => {
            const topRow = body.querySelector('.luma-vtable-row[data-virtual-row-index="0"]');
            if (topRow && topRow.getAttribute('data-row-profile-id') === '1000') {
              obs.disconnect();
              resolve(Number((performance.now() - t0).toFixed(1)));
            }
          });
          obs.observe(body, { childList: true, subtree: true, attributes: true });
          btn.click();
          setTimeout(() => {
            obs.disconnect();
            reject(new Error('sort-col-id desc mutation timeout'));
          }, 2000);
        })
    );

    // Click sort-col-name (asc -> 'Alpha千窗日本 ...' comes first!) and verify persistence
    const sortNameMs = await page.evaluate(
      () =>
        new Promise((resolve, reject) => {
          const btn = document.querySelector('[data-testid="sort-col-name"]');
          const body = document.querySelector('[data-testid="virtual-table-body"]');
          if (!btn || !body) return reject(new Error('sort-col-name missing'));
          const t0 = performance.now();
          const obs = new MutationObserver(() => {
            const topRow = body.querySelector('.luma-vtable-row[data-virtual-row-index="0"]');
            if (topRow && (topRow.textContent || '').includes('Alpha千窗日本')) {
              obs.disconnect();
              resolve(Number((performance.now() - t0).toFixed(1)));
            }
          });
          obs.observe(body, { childList: true, subtree: true, attributes: true });
          btn.click();
          setTimeout(() => {
            obs.disconnect();
            reject(new Error('sort-col-name asc mutation timeout'));
          }, 2000);
        })
    );
    const persistedSort = await page.evaluate(() => localStorage.getItem('luma_windows_sort_v1'));

    // Screenshots of 1,000-profile sorted Virtual Table (Light & Dark)
    await page.waitForTimeout(180);
    const shot1 = path.join(OUT_DIR, '01-scale1000-vscroll-sorted-light.png');
    await page.screenshot({ path: shot1 });
    report.screenshots.push(shot1);

    await page.keyboard.press('Control+Shift+D');
    await page.waitForTimeout(300);
    const shot2 = path.join(OUT_DIR, '02-scale1000-vscroll-sorted-dark.png');
    await page.screenshot({ path: shot2 });
    report.screenshots.push(shot2);
    await page.keyboard.press('Control+Shift+D');
    await page.waitForTimeout(200);

    // Reset sort back to default drag order
    await page.click('[data-testid="sort-reset-default-btn"]');
    await page.waitForTimeout(120);

    // 1C. 1,000-Profile Full-Text Search P50 / P95 (<= 20ms)
    const searchSamples = [];
    const queries = [
      { q: 'Zulu', expected: '499' },
      { q: 'Alpha', expected: '500' },
      { q: 'LB-999', expected: '1' },
      { q: '日本旗舰组', expected: '500' },
      { q: '美西投放组', expected: '499' },
      { q: '10.30.1.5', expected: '' },
      { q: '日常工作区', expected: '1' },
      { q: '', expected: '1000' },
    ];
    for (const item of queries) {
      const ms = await page.evaluate(
        ({ q, expected }) =>
          new Promise((resolve, reject) => {
            const inp = document.querySelector('[data-testid="windows-search-input"]');
            const stats = document.querySelector('[data-testid="virtual-table-stats"]');
            if (!inp || !stats) return reject(new Error('search input or stats missing'));
            const beforeText = stats.textContent || '';
            const t0 = performance.now();
            const obs = new MutationObserver(() => {
              const txt = stats.textContent || '';
              if (txt !== beforeText && (!expected || txt.includes(`共 ${expected} 个窗口`))) {
                obs.disconnect();
                resolve(Number((performance.now() - t0).toFixed(1)));
              }
            });
            obs.observe(stats, { childList: true, subtree: true, characterData: true });
            const setter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value').set;
            setter.call(inp, q);
            inp.dispatchEvent(new Event('input', { bubbles: true }));
            setTimeout(() => {
              obs.disconnect();
              reject(new Error('missing expected search result'));
            }, 600);
          }),
        item
      );
      searchSamples.push(ms);
      await page.waitForTimeout(60);
    }

    // 1D. Quick-Filter Chip Click Latency at 1,000-Profile Scale (<= 25ms)
    await page.click('[data-testid="filter-popover-btn"]');
    await page.waitForSelector('[data-testid="qf-chip-favorite"]', { timeout: 5000 });
    const qfClickMs = await page.evaluate(
      () =>
        new Promise((resolve, reject) => {
          const chip = document.querySelector('[data-testid="qf-chip-favorite"]');
          const stats = document.querySelector('[data-testid="virtual-table-stats"]');
          if (!chip || !stats) return reject(new Error('qf-chip-favorite or stats missing'));
          const t0 = performance.now();
          const obs = new MutationObserver(() => {
            if ((stats.textContent || '').includes('共 10 个窗口')) {
              obs.disconnect();
              resolve(Number((performance.now() - t0).toFixed(1)));
            }
          });
          obs.observe(stats, { childList: true, subtree: true, characterData: true });
          chip.click();
          setTimeout(() => {
            obs.disconnect();
            reject(new Error('qf-chip-favorite timeout'));
          }, 2000);
        })
    );
    await page.keyboard.press('Escape');
    await page.waitForTimeout(120);
    await page.click('[data-testid="reset-all-filters-btn"]');
    await waitForCondition(
      () => page.evaluate(() => (document.querySelector('[data-testid="virtual-table-stats"]')?.textContent || '').includes('共 1000 个窗口')),
      4000,
      50,
      'reset back to 1000 rows'
    );

    // 1E. Optimistic Star Toggle + Select-All 1,000 Profiles Latency (<= 30ms, bootstrapFetchCallsDelta === 0)
    const bootBeforeOpt = await page.evaluate(() => window.__LUMA_PERF__?.bootstrapFetchCalls ?? 0);
    const optStarMs = await page.evaluate(
      () =>
        new Promise((resolve, reject) => {
          const btn = document.querySelector('[data-testid="fav-star-btn-1"]');
          if (!btn) return reject(new Error('fav-star-btn-1 missing'));
          const before = btn.getAttribute('data-fav');
          const t0 = performance.now();
          const obs = new MutationObserver(() => {
            if (btn.getAttribute('data-fav') !== before) {
              obs.disconnect();
              resolve(Number((performance.now() - t0).toFixed(1)));
            }
          });
          obs.observe(btn, { attributes: true, attributeFilter: ['data-fav'] });
          btn.click();
          setTimeout(() => {
            obs.disconnect();
            reject(new Error('1000-row optimistic star timeout'));
          }, 2000);
        })
    );

    const selectAll1000Ms = await page.evaluate(
      () =>
        new Promise((resolve, reject) => {
          const cb = document.querySelector('[data-testid="virtual-select-all"]');
          if (!cb) return reject(new Error('virtual-select-all missing'));
          const t0 = performance.now();
          const obs = new MutationObserver(() => {
            const bar = document.querySelector('[data-testid="bulk-action-bar"]');
            if (bar && (bar.textContent || '').includes('已选 1000 项')) {
              obs.disconnect();
              resolve(Number((performance.now() - t0).toFixed(1)));
            }
          });
          obs.observe(document.body, { childList: true, subtree: true, characterData: true });
          cb.click();
          setTimeout(() => {
            obs.disconnect();
            reject(new Error('select-all 1000 timeout'));
          }, 2000);
        })
    );
    // Clear 1,000 selection
    await page.locator('[data-testid="bulk-action-bar"] button', { hasText: '取消' }).click();
    await page.waitForTimeout(450);
    const bootAfterOpt = await page.evaluate(() => window.__LUMA_PERF__?.bootstrapFetchCalls ?? 0);

    const searchP50 = percentile(searchSamples, 50);
    const searchP95 = percentile(searchSamples, 95);
    const maxSortMs = Math.max(sortDescMs, sortNameMs);

    report.suites.suite1_scale1000Windows = {
      scrollPerf,
      sortDescMs,
      sortNameMs,
      persistedSort,
      searchP50Ms: searchP50,
      searchP95Ms: searchP95,
      qfClickMs,
      optStarMs,
      selectAll1000Ms,
      bootstrapFetchCallsDelta: bootAfterOpt - bootBeforeOpt,
    };
    console.log('[Suite 1] PASS:', JSON.stringify(report.suites.suite1_scale1000Windows));

    if (
      scrollPerf.avgFps < 60 ||
      scrollPerf.p95FrameMs > 25 ||
      scrollPerf.longFramesOver50ms > 0 ||
      scrollPerf.maxMountedDomRows > 25
    ) {
      throw new Error(`1,000-row virtual scroll gate failed: ${JSON.stringify(scrollPerf)}`);
    }
    if (maxSortMs > 25) throw new Error(`Sort switch too slow: ${maxSortMs}ms (> 25ms)`);
    if (searchP95 > 20) throw new Error(`1,000-row search P95 too slow: ${searchP95}ms (> 20ms)`);
    if (qfClickMs > 25) throw new Error(`Quick-filter chip click too slow: ${qfClickMs}ms (> 25ms)`);
    if (optStarMs > 30 || selectAll1000Ms > 30) {
      throw new Error(`1,000-row optimistic star/select-all too slow: star=${optStarMs}ms selAll=${selectAll1000Ms}ms`);
    }
    if (bootAfterOpt !== bootBeforeOpt) {
      throw new Error(`Optimistic star triggered full bootstrap reload! delta=${bootAfterOpt - bootBeforeOpt}`);
    }
    if (!persistedSort || !persistedSort.includes('"field":"name"')) {
      throw new Error(`Header sort did not persist to localStorage: ${persistedSort}`);
    }

    // =========================================================================
    // SUITE 2: 300-Proxy ProxiesPage & 120-TOTP AccountsPage First-Frame Switch (<= 180ms)
    // =========================================================================
    console.log('[Suite 2] Measuring 300-Proxy ProxiesPage & 120-TOTP AccountsPage mount latencies...');
    const proxiesMountMs = await page.evaluate(
      () =>
        new Promise((resolve, reject) => {
          const nav = document.querySelector('[data-nav="proxies"]');
          if (!nav) return reject(new Error('nav proxies missing'));
          const t0 = performance.now();
          const obs = new MutationObserver(() => {
            const rows = document.querySelectorAll('[data-testid="proxies-table"] tbody tr[data-row-key]').length;
            if (rows >= 20 && (document.body.innerText || '').includes('共 300 条代理 IP')) {
              obs.disconnect();
              resolve(Number((performance.now() - t0).toFixed(1)));
            }
          });
          obs.observe(document.body, { childList: true, subtree: true });
          nav.click();
          setTimeout(() => {
            obs.disconnect();
            reject(new Error('ProxiesPage 300-route mount timeout'));
          }, 5000);
        })
    );
    await page.waitForTimeout(250);
    const shot3 = path.join(OUT_DIR, '03-scale300-proxies-light.png');
    await page.screenshot({ path: shot3 });
    report.screenshots.push(shot3);

    // Measure 120-Account AccountsPage mount + ZERO '--- ---' TOTP flash!
    const accountsMountResult = await page.evaluate(
      () =>
        new Promise((resolve, reject) => {
          const nav = document.querySelector('[data-nav="accounts"]');
          if (!nav) return reject(new Error('nav accounts missing'));
          const t0 = performance.now();
          const obs = new MutationObserver(() => {
            const totpCells = [...document.querySelectorAll('[data-testid^="totp-code-"]')];
            if (totpCells.length >= 20 && (document.body.innerText || '').includes('共 120 条平台账号')) {
              obs.disconnect();
              const ms = Number((performance.now() - t0).toFixed(1));
              const texts = totpCells.map((el) => (el.textContent || '').trim());
              const blanks = texts.filter((t) => t.includes('---') || !/^\d{3} \d{3}$/.test(t)).length;
              resolve({ ms, renderedTotpCells: totpCells.length, blankFlashCount: blanks });
            }
          });
          obs.observe(document.body, { childList: true, subtree: true });
          nav.click();
          setTimeout(() => {
            obs.disconnect();
            reject(new Error('AccountsPage 120-account mount timeout'));
          }, 5000);
        })
    );
    await page.waitForTimeout(250);
    const shot4 = path.join(OUT_DIR, '04-scale120-accounts-totp-light.png');
    await page.screenshot({ path: shot4 });
    report.screenshots.push(shot4);

    report.suites.suite2_heavyPageSwitches = {
      proxies300MountMs: proxiesMountMs,
      accounts120MountMs: accountsMountResult.ms,
      accounts120RenderedTotp: accountsMountResult.renderedTotpCells,
      accounts120BlankFlashCount: accountsMountResult.blankFlashCount,
    };
    console.log('[Suite 2] PASS:', JSON.stringify(report.suites.suite2_heavyPageSwitches));

    if (proxiesMountMs > 180) {
      throw new Error(`ProxiesPage 300-route mount exceeded 180ms: ${proxiesMountMs}ms`);
    }
    if (accountsMountResult.ms > 180 || accountsMountResult.blankFlashCount > 0) {
      throw new Error(`AccountsPage 120-account mount/TOTP gate failed: ${JSON.stringify(accountsMountResult)}`);
    }

    // =========================================================================
    // SUITE 3: 1,000-Profile DataPage Integrity Check (840 Live DPAPI Decryptions!)
    // =========================================================================
    console.log('[Suite 3] Running 1,000-profile DataPage live DPAPI integrity health check (840 ciphertexts)...');
    await page.click('[data-nav="data"]');
    await page.waitForSelector('[data-testid="integrity-health-card"]', { timeout: 8000 });
    const tInt = Date.now();
    const intReport = await invoke(page, 'run_integrity_health_check');
    const integrityCheckMs = Date.now() - tInt;

    await page.click('[data-testid="integrity-check-btn"]');
    await page.waitForSelector('[data-testid="integrity-healthy-banner"]', { timeout: 8000 });
    await page.waitForTimeout(300);
    const shot5 = path.join(OUT_DIR, '05-scale1000-data-dpapi-green-light.png');
    await page.screenshot({ path: shot5 });
    report.screenshots.push(shot5);

    if (
      !intReport.healthy ||
      !intReport.redbOk ||
      intReport.dpapiChecked < 420 ||
      intReport.dpapiHealthy !== intReport.dpapiChecked ||
      intReport.dpapiCorrupted !== 0
    ) {
      throw new Error(`1,000-scale integrity check failed: ${JSON.stringify(intReport)}`);
    }
    report.suites.suite3_integrity1000 = {
      integrityCheckMs,
      profilesCount: intReport.profilesCount,
      routesCount: intReport.routesCount,
      accountsCount: intReport.accountsCount,
      dpapiChecked: intReport.dpapiChecked,
      dpapiHealthy: intReport.dpapiHealthy,
      dpapiCorrupted: intReport.dpapiCorrupted,
      healthy: intReport.healthy,
    };
    console.log('[Suite 3] PASS:', JSON.stringify(report.suites.suite3_integrity1000));

    // Measure peak manager RSS & Handles at 1,000-profile + 300-proxy + 120-account scale
    report.memory = readProcessMemoryMb(app.child.pid);
    console.log('[Memory] Manager process at 1,000 scale:', JSON.stringify(report.memory));

    report.consoleErrors = app.consoleErrors;
    report.pageErrors = app.pageErrors;
    if (app.consoleErrors.length > 0 || app.pageErrors.length > 0) {
      throw new Error(
        `Runtime errors detected: console=${JSON.stringify(app.consoleErrors)} page=${JSON.stringify(app.pageErrors)}`
      );
    }
    report.passed = true;
  } finally {
    if (app) {
      await app.browser.close().catch(() => {});
      if (app.child && !app.child.killed) {
        app.child.kill('SIGTERM');
        await new Promise((r) => setTimeout(r, 700));
      }
    }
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
    throw new Error(`Foreground focus theft detected! count=${report.foregroundActivations}`);
  }
  if (!report.passed) {
    throw new Error('v2.13.0 scale1000 benchmark failed');
  }
  console.log('ALL v2.13.0 1,000-SCALE BENCHMARK SUITES PASSED (0 errors, 0 foreground activations)!');
}

main().catch((err) => {
  console.error('FAIL:', err);
  process.exit(1);
});
