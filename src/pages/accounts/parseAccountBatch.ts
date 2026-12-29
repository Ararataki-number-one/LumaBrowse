import type { PlatformAccountInput } from '../../api/types';

export function parseAccountBatch(batchText: string) {
  const lines = batchText
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter(Boolean);
  const valid: PlatformAccountInput[] = [];
  const invalid: Array<{ lineNo: number; reason: string }> = [];

  lines.forEach((line, idx) => {
    const sep = line.includes('\t') ? '\t' : ',';
    const cols = line.split(sep).map((c) => c.trim());
    if (
      idx === 0 &&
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
    const parsedProfId = profRaw ? Number(profRaw.replace(/^LB-0*/i, '')) : 0;
    const safeProfId =
      Number.isFinite(parsedProfId) && parsedProfId > 0 ? Math.floor(parsedProfId) : 0;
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
