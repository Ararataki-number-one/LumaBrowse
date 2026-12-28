import type { DetectedEngine, ProfileView, ResolvedTheme, RouteView, ThemeMode } from '../api/types';

export const KEEP_PROXY_SENTINEL = '__LUMA_KEEP_PROXY__';
export const SYSTEM_KERNEL_ID = '__system__';

export interface ProfileColorDot {
  id: number;
  label: string;
  hex: string;
  soft: string;
}

export const PROFILE_COLOR_DOTS: ProfileColorDot[] = [
  { id: 0, label: '无色', hex: 'transparent', soft: 'transparent' },
  { id: 1, label: '蓝 · 主力', hex: '#2563eb', soft: 'rgba(37, 99, 235, 0.16)' },
  { id: 2, label: '绿 · 稳定', hex: '#16a34a', soft: 'rgba(22, 163, 74, 0.16)' },
  { id: 3, label: '琥珀 · 测品', hex: '#d97706', soft: 'rgba(217, 119, 6, 0.18)' },
  { id: 4, label: '红 · 观察', hex: '#e11d48', soft: 'rgba(225, 29, 72, 0.16)' },
  { id: 5, label: '紫 · 广告', hex: '#7c3aed', soft: 'rgba(124, 58, 237, 0.16)' },
  { id: 6, label: '青 · 备用', hex: '#0891b2', soft: 'rgba(8, 145, 178, 0.16)' },
];

export function getProfileColorDot(colorId: number | undefined): ProfileColorDot {
  return PROFILE_COLOR_DOTS.find((c) => c.id === colorId) || PROFILE_COLOR_DOTS[0];
}

export const TAG_PALETTE: Record<
  number,
  { bg: string; darkBg: string; text: string; darkText: string; border: string; label: string }
> = {
  0: {
    bg: '#f1f5f9',
    darkBg: 'rgba(148,163,184,0.16)',
    text: '#475569',
    darkText: '#cbd5e1',
    border: '#e2e8f0',
    label: '岩灰',
  },
  1: {
    bg: '#e8f3ff',
    darkBg: 'rgba(22,132,255,0.2)',
    text: '#1668dc',
    darkText: '#69b1ff',
    border: '#bae0ff',
    label: '晴蓝',
  },
  2: {
    bg: '#e6f9f0',
    darkBg: 'rgba(16,185,129,0.2)',
    text: '#0f9d68',
    darkText: '#34d399',
    border: '#a7f3d0',
    label: '翠绿',
  },
  3: {
    bg: '#fff4e5',
    darkBg: 'rgba(245,158,11,0.2)',
    text: '#d97706',
    darkText: '#fbbf24',
    border: '#fde68a',
    label: '琥珀',
  },
  4: {
    bg: '#f3ecff',
    darkBg: 'rgba(139,92,246,0.22)',
    text: '#7c3aed',
    darkText: '#c4b5fd',
    border: '#ddd6fe',
    label: '鸢尾',
  },
  5: {
    bg: '#ffeef2',
    darkBg: 'rgba(244,63,94,0.2)',
    text: '#e11d48',
    darkText: '#fda4af',
    border: '#fecdd3',
    label: '绯红',
  },
  6: {
    bg: '#e6f7fa',
    darkBg: 'rgba(6,182,212,0.2)',
    text: '#0891b2',
    darkText: '#67e8f9',
    border: '#a5f3fc',
    label: '湖青',
  },
};

export const COUNTRY_NAMES: Record<string, string> = {
  JP: '日本',
  US: '美国',
  GB: '英国',
  DE: '德国',
  FR: '法国',
  SG: '新加坡',
  HK: '中国香港',
  CN: '中国大陆',
  KR: '韩国',
  CA: '加拿大',
  AU: '澳大利亚',
  NL: '荷兰',
};

export function resolveThemeMode(mode: ThemeMode | string | undefined): ResolvedTheme {
  if (mode === 'dark') return 'dark';
  if (mode === 'warm') return 'warm';
  if (mode === 'light') return 'light';
  if (typeof window !== 'undefined' && window.matchMedia) {
    return window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
  }
  return 'light';
}

export function resolveThemeDark(mode: ThemeMode): boolean {
  return resolveThemeMode(mode) === 'dark';
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export function formatEta(seconds?: number | null): string {
  if (seconds === undefined || seconds === null || !Number.isFinite(seconds) || seconds < 0) {
    return '';
  }
  const s = Math.round(seconds);
  if (s < 60) return `剩余 ${s}s`;
  const m = Math.floor(s / 60);
  const rem = s % 60;
  return `剩余 ${m}m${rem > 0 ? `${rem}s` : ''}`;
}

export function formatTimestamp(unixSec: number): string {
  if (!unixSec) return '—';
  const d = new Date(unixSec * 1000);
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

export function formatShortTime(unixSec: number): string {
  if (!unixSec) return '—';
  const d = new Date(unixSec * 1000);
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

export function formatProfileCode(id: number): string {
  return `LB-${String(id).padStart(3, '0')}`;
}

export function findRouteForProfile(profile: ProfileView, routes: RouteView[]): RouteView | null {
  if (!profile.proxyDisplay) return null;
  const matchByDisplay = routes.find((r) => r.addressDisplay === profile.proxyDisplay);
  if (matchByDisplay) return matchByDisplay;
  return routes.find((r) => r.hostPort && profile.proxyDisplay.includes(r.hostPort)) ?? null;
}

export function inferCountryCode(profile: ProfileView, matchedRoute: RouteView | null): string {
  if (matchedRoute?.countryCode) return matchedRoute.countryCode.toUpperCase();
  const tz = profile.config.fingerprint.timezone || '';
  if (tz.includes('Tokyo')) return 'JP';
  if (tz.includes('New_York') || tz.includes('Los_Angeles') || tz.includes('Chicago')) return 'US';
  if (tz.includes('London')) return 'GB';
  if (tz.includes('Berlin')) return 'DE';
  if (tz.includes('Paris')) return 'FR';
  if (tz.includes('Singapore')) return 'SG';
  if (tz.includes('Hong_Kong')) return 'HK';
  if (tz.includes('Shanghai')) return 'CN';
  if (tz.includes('Seoul')) return 'KR';
  if (tz.includes('Toronto') || tz.includes('Vancouver')) return 'CA';
  if (tz.includes('Sydney')) return 'AU';
  if (tz.includes('Amsterdam')) return 'NL';
  return '';
}

export function getEngineDisplayName(runtime: string, version?: string): string {
  if (runtime === 'camoucat') {
    return version ? `Camoucat ${version}` : 'Camoucat Gecko';
  }
  if (runtime === 'servo') {
    return version ? `Servo ${version}` : 'Servo (Rust)';
  }
  return version ? `Chromium ${version}` : 'Chromium';
}

export interface ActualKernelMeta {
  title: string;
  shortBadge: string;
  modeTag: string;
  isFingerprintPatched: boolean;
  available: boolean;
  major: string;
}

export function resolveActualKernelMeta(
  runtime: string,
  detectedEngines: DetectedEngine[] | undefined,
  fpBrowserVersion?: string,
  userAgentMode?: string
): ActualKernelMeta {
  const family = runtime === 'camoucat' ? 'camoucat' : runtime === 'servo' ? 'servo' : 'chromium';
  const eng = (detectedEngines || []).find((e) => e.family === family);
  const detectedMajor = eng?.version ? eng.version.split('.')[0] : '';
  const preferDetectedMajor = Boolean(
    eng?.available && eng.isFingerprintPatched && detectedMajor && userAgentMode !== 'custom'
  );
  const major = preferDetectedMajor ? detectedMajor : fpBrowserVersion || detectedMajor;

  if (family === 'servo') {
    return {
      title: eng?.available
        ? `Servo ${eng.version || '(Rust)'}`.trim()
        : 'Servo (Rust 并行内核 · 未安装)',
      shortBadge: eng?.version ? `Servo ${eng.version}` : 'Servo Rust',
      modeTag: 'Rust 并行渲染 · 46 项指纹',
      isFingerprintPatched: false,
      available: Boolean(eng?.available),
      major: eng?.version || '',
    };
  }

  if (family === 'camoucat') {
    return {
      title: eng?.available
        ? `Camoucat ${eng.version || ''}`.trim()
        : 'Camoucat (Gecko C++ · 未安装)',
      shortBadge: major ? `Camoucat ${major}` : 'Camoucat',
      modeTag: 'Gecko C++ 底层指纹',
      isFingerprintPatched: true,
      available: Boolean(eng?.available),
      major,
    };
  }

  if (eng?.available && eng.isFingerprintPatched) {
    return {
      title: `Fingerprint-Chromium ${eng.version || major || ''}`.trim(),
      shortBadge: major ? `FP-Cr ${major}` : 'FP-Chromium',
      modeTag: 'C++ 底层指纹核',
      isFingerprintPatched: true,
      available: true,
      major,
    };
  }

  if (eng?.available) {
    const rawName = eng.detectedName || 'Chromium';
    const shortPrefix = rawName.includes('Edge')
      ? 'Edge'
      : rawName.includes('Brave')
        ? 'Brave'
        : rawName.includes('Chrome')
          ? 'Chrome'
          : 'Chromium';
    return {
      title: `${rawName}${eng.version ? ` ${eng.version}` : ''}`,
      shortBadge: major ? `${shortPrefix} ${major}` : shortPrefix,
      modeTag: 'CDP + Stealth 注入',
      isFingerprintPatched: false,
      available: true,
      major,
    };
  }

  return {
    title: '未检测到本地 Chromium 内核',
    shortBadge: major ? `Chromium ${major}` : '未就绪',
    modeTag: '需在内核中心安装',
    isFingerprintPatched: false,
    available: false,
    major,
  };
}
