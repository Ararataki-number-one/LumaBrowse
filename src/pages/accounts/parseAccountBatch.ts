import type { PlatformAccountInput } from '../../api/types';

// Exactly one CSV/TSV record per line. Reject ambiguous fields instead of
// letting a quoted delimiter shift private data into a public column.
function fields(line: string): string[] | undefined {
  const result: string[] = [];
  let separator = '';
  let value = '';
  let quoted = false;
  let closed = false;
  for (let i = 0; i < line.length; i++) {
    const ch = line[i];
    if (quoted) {
      if (ch !== '"') value += ch;
      else if (line[i + 1] === '"') {
        value += '"';
        i++;
      } else {
        quoted = false;
        closed = true;
      }
    } else if (ch === separator || (!separator && (ch === ',' || ch === '\t'))) {
      separator = ch;
      result.push(closed ? value : value.trim());
      if (result.length >= 7) return;
      value = '';
      closed = false;
    } else if (closed) {
      if (ch.trim()) return;
    } else if (ch === '"') {
      if (value.trim()) return;
      value = '';
      quoted = true;
    } else {
      value += ch;
    }
  }
  if (quoted) return;
  result.push(closed ? value : value.trim());
  return result;
}

export function parseAccountBatch(batchText: string) {
  const lines = batchText.split(/\r?\n/);
  let first = true;
  const valid: PlatformAccountInput[] = [];
  const invalid: Array<{ lineNo: number; reason: string }> = [];

  lines.forEach((line, idx) => {
    if (!line.trim()) return;
    const header = first;
    first = false;
    const cols = fields(line);
    if (!cols) {
      invalid.push({ lineNo: idx + 1, reason: '列数或引号无效，请检查分隔符' });
      return;
    }
    if (
      header &&
      cols.length >= 2 &&
      (/^(平台|platform)$/i.test(cols[0]) || /^(账号|username|email)$/i.test(cols[2] || ''))
    ) {
      return;
    }
    const [plat = '', loginUrl = '', user = '', pw = '', totp = '', profRaw = '', memo = ''] = cols;
    if (!plat || !user) {
      invalid.push({ lineNo: idx + 1, reason: '缺少平台名称或账号用户名' });
      return;
    }
    if (loginUrl && !/^https?:\/\//i.test(loginUrl)) {
      invalid.push({ lineNo: idx + 1, reason: '登录网址需以 http:// 或 https:// 开头' });
      return;
    }
    const safeProfId = profRaw ? Number(profRaw.replace(/^LB-/i, '')) : 0;
    if (profRaw && (!/^(?:LB-)?\d+$/i.test(profRaw) || safeProfId > 0xffffffff)) {
      invalid.push({ lineNo: idx + 1, reason: '绑定窗口 ID 无效' });
      return;
    }
    valid.push({
      profileId: safeProfId,
      platform: plat,
      url: loginUrl,
      username: user,
      password: pw || undefined,
      totpSecret: totp || undefined,
      note: memo,
    });
  });

  return { valid, invalid };
}
