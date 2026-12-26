/**
 * Privacy-safe path & transfer formatting utilities for the Personal Workbench.
 * Keeps UI labels crisp and free of personal Windows user profile prefixes.
 */

export function formatDisplayPath(rawPath: string | undefined | null): string {
  const clean = (rawPath || '').trim();
  if (!clean) return 'Downloads\\LumaBrowse';
  // Clean display for Downloads\LumaBrowse regardless of user home or isolated test dir
  const lumaDlMatch = clean.match(/(Downloads\\LumaBrowse(?:\\.*)?)$/i);
  if (lumaDlMatch) {
    return lumaDlMatch[1];
  }
  // Show the Downloads-relative path without a Windows account name.
  const downloadsMatch = clean.match(/^[A-Za-z]:\\Users\\[^\\]+\\(Downloads(?:\\.*)?)$/i);
  if (downloadsMatch) {
    return downloadsMatch[1];
  }
  // Abbreviate remaining paths under the home directory.
  const userMatch = clean.match(/^[A-Za-z]:\\Users\\[^\\]+\\(.+)$/i);
  if (userMatch) {
    return `~\\${userMatch[1]}`;
  }
  return clean;
}

export function formatBytes(bytes: number | null | undefined): string {
  if (bytes === null || bytes === undefined || !Number.isFinite(bytes) || bytes < 0) {
    return '—';
  }
  if (bytes < 1024) return `${Math.round(bytes)} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export function formatDuration(secs: number | null | undefined): string {
  if (secs === null || secs === undefined || !Number.isFinite(secs) || secs <= 0) {
    return '';
  }
  const total = Math.round(secs);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  if (h > 0) {
    return `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
  }
  return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
}
