export function shortNodeId(id: string): string {
  const s = (id || '').trim();
  if (!s) return '正在初始化...';
  if (s.length <= 20) return s;
  return `${s.slice(0, 10)}···${s.slice(-8)}`;
}

export function formatCountdown(secs: number): string {
  const s = Math.max(0, Math.floor(secs));
  const m = Math.floor(s / 60);
  const r = s % 60;
  return `${String(m).padStart(2, '0')}:${String(r).padStart(2, '0')}`;
}

export function extractShortCodeHint(uri: string): string {
  try {
    const u = new URL(uri);
    const code = u.searchParams.get('code') || '';
    if (code.length >= 8) {
      return `${code.slice(0, 4).toUpperCase()} · · · ${code.slice(-4).toUpperCase()}`;
    }
  } catch {
    // ignore
  }
  return '一次性加密配对码';
}
