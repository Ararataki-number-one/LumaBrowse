import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { setAppearance } from './e2e-v340-phase3-companions-cloud.mjs';
const pkgVersion = JSON.parse(
  fs.readFileSync(path.resolve(import.meta.dirname, '..', 'package.json'), 'utf8'),
).version;
const [maj, min, pat] = pkgVersion.split('.').map(Number);
const nextMockVersion = `${maj}.${min}.${(pat || 0) + 1}`;
export const phase5 = process.env.LUMA_QA_PHASE5 === '1';
export const usageLine =
  'data: {"type":"response.completed","response":{"usage":{"total_tokens":19}}}\n\n';
export const serveNotes = (req, res) => {
  if (!phase5 || req.url !== '/latest.json') return false;
  const manifest = {
    version: nextMockVersion,
    tag: 'v' + nextMockVersion,
    publishedAt: '2026-12-26T12:00:00Z',
    notes:
      '# 测试更新\n- 按模型前缀路由，展示当日请求和 Token 用量。\n- 支持四条互联通道实测，提供单机连接重置。\n- 修复示例 <strong> 标记的显示，按纯文本呈现。',
    downloadUrl: 'http://127.0.0.1:' + req.socket.localPort + '/test.zip',
    sizeBytes: 1024,
    sha256: 'a'.repeat(64),
  };
  res.writeHead(200, { 'content-type': 'application/json' }).end(JSON.stringify(manifest));
  return true;
};
export async function measure(page, name, report) {
  const samples = await page.evaluate(() => {
    const ctx = document.createElement('canvas').getContext('2d', { willReadFrequently: true });
    const rgba = (css) => {
      ctx.clearRect(0, 0, 1, 1);
      ctx.fillStyle = css;
      ctx.fillRect(0, 0, 1, 1);
      return Array.from(ctx.getImageData(0, 0, 1, 1).data);
    };
    const over = (fg, bg) => fg.slice(0, 3).map((x, i) => (x * fg[3]) / 255 + bg[i] * (1 - fg[3] / 255));
    const lum = (rgb) =>
      rgb
        .map((n) => n / 255)
        .map((n) => (n <= 0.04045 ? n / 12.92 : ((n + 0.055) / 1.055) ** 2.4))
        .reduce((sum, v, i) => sum + v * [0.2126, 0.7152, 0.0722][i], 0);
    const root =
      document.querySelector('dialog[open]') ?? document.getElementById('quota-root') ?? document.body;
    const nodes = [...root.querySelectorAll('*')].filter(
      (el) =>
        el.closest('.p5-readable') &&
        [...el.childNodes].some((n) => n.nodeType === 3 && n.textContent.trim()),
    );
    return nodes.flatMap((el) => {
      const r = el.getBoundingClientRect();
      if (
        !r.width ||
        !r.height ||
        r.top >= innerHeight ||
        r.bottom <= 0 ||
        getComputedStyle(el).visibility === 'hidden'
      )
        return [];
      const chain = [];
      for (let parent = el; parent; parent = parent.parentElement) chain.unshift(parent);
      let bg = [255, 255, 255];
      for (const p of chain) bg = over(rgba(getComputedStyle(p).backgroundColor), bg);
      const fg = over(rgba(getComputedStyle(el).color), bg);
      const a = lum(fg),
        b = lum(bg);
      return [
        {
          element: el.tagName,
          text: el.textContent.trim().slice(0, 36),
          ratio: (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05),
        },
      ];
    });
  });
  report.contrast ??= {};
  report.contrast[name] = {
    count: samples.length,
    min: Math.min(...samples.map((s) => s.ratio)),
    failures: samples.filter((s) => s.ratio < 4.5),
  };
}
export async function inspectMore({ page, test, inspect, cmd, current, headers, address, report }) {
  assert.equal(current.accounts[0].modelFilter, 'gpt-,o3-');
  assert.equal(current.todayRequests, 2);
  assert.equal(current.todayFailovers, 1);
  assert.equal(current.todayTokens, 30);
  assert.equal(current.accounts[0].todayRequests, 1);
  assert.equal(current.accounts[1].todayRequests, 2);
  assert.equal(current.accounts[1].todayTokens, 30);
  assert(current.accounts[1].avgLatencyMs > 0);
  const submit = (model) =>
    fetch(address + '/v1/chat/completions', {
      method: 'POST',
      headers,
      body: JSON.stringify({ model }),
    });
  assert.equal((await submit('unavailable-model')).status, 503);
  assert.equal((await submit('deepseek-chat')).status, 200);
  const refreshed = await cmd({ action: 'status' });
  assert.equal(refreshed.todayRequests, 3);
  assert.equal(refreshed.todayTokens, 41);
  await test('quota-account').first().getByRole('button', { name: '解除冷却' }).click();
  await page
    .getByText(/仍需等待服务商重置/)
    .first()
    .waitFor();
  assert.equal((await cmd({ action: 'status' })).accounts[0].status, 'ready');
  await setAppearance(page, 'light');
  await test('ai-guide').click();
  await test('quota-guide').waitFor();
  await inspect('04-guide-light');
  await page.keyboard.press('Escape');
  await page.click('[data-nav="phone-sync"]');
  await test('run-diagnostics').waitFor();
  await setAppearance(page, 'dark');
  await test('run-diagnostics').click();
  await test('diagnostic-result').waitFor();
  await test('reset-diagnostics').click();
  await page.getByText('已重置并复测').waitFor();
  assert.equal(await test('diagnostic-result').locator('code').count(), 4);
  await inspect('05-diagnostics-dark');
  await page.keyboard.press('Escape');
  await page.click('[data-nav="settings"]');
  await setAppearance(page, 'warm');
  await test('updater-check-now-btn').click();
  await test('update-highlights').waitFor();
  assert.equal(await test('update-highlights').locator('strong').count(), 0);
  assert.equal(await test('install-on-exit').isChecked(), false);
  await test('update-highlights').scrollIntoViewIfNeeded();
  await inspect('06-update-warm');
  report.checks.phase5 = {
    modelFiltering: true,
    logicalRequests: 3,
    failovers: 1,
    tokens: 41,
    clearCooldown: true,
    reset: true,
    escapedUpdateText: true,
  };
  for (const [scene, result] of Object.entries(report.contrast)) {
    assert(result.count > 0, scene);
    assert(result.min >= 4.5, JSON.stringify({ scene, result }));
  }
}
