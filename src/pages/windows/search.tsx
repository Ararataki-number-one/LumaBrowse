import type { ProfileView } from '../../api/types';
import { formatProfileCode } from '../../theme/tokens';

export function formatFreedBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export const PROFILE_SEARCH_BLOB_CACHE = new WeakMap<ProfileView, string>();

export function getProfileSearchBlob(p: ProfileView): string {
  let cached = PROFILE_SEARCH_BLOB_CACHE.get(p);
  if (cached === undefined) {
    cached = [
      formatProfileCode(p.id),
      p.config.name,
      p.config.note,
      p.config.group || '默认项目',
      p.proxyDisplay,
      ...p.config.tags,
    ]
      .join(' ')
      .toLowerCase();
    PROFILE_SEARCH_BLOB_CACHE.set(p, cached);
  }
  return cached;
}

export function extractDisplayHostPort(display: string): string {
  if (!display) return '';
  const dotIdx = display.indexOf('·');
  const rest = dotIdx >= 0 ? display.slice(dotIdx + 1).trim() : display.trim();
  const spIdx = rest.indexOf(' ');
  return (spIdx >= 0 ? rest.slice(0, spIdx) : rest).toLowerCase();
}
