import { theme, type ThemeConfig } from 'antd';
import type { DetectedEngine, ProfileView, RouteView, ThemeMode } from '../api/types';

export const KEEP_PROXY_SENTINEL = '__LUMA_KEEP_PROXY__';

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

export function resolveThemeDark(mode: ThemeMode): boolean {
  if (mode === 'dark') return true;
  if (mode === 'light') return false;
  if (typeof window !== 'undefined' && window.matchMedia) {
    return window.matchMedia('(prefers-color-scheme: dark)').matches;
  }
  return false;
}

export function getAntdTheme(isDark: boolean): ThemeConfig {
  return {
    algorithm: isDark ? theme.darkAlgorithm : theme.defaultAlgorithm,
    token: {
      colorPrimary: '#1684ff',
      colorInfo: '#1684ff',
      colorSuccess: '#16a34a',
      colorWarning: '#d97706',
      colorError: '#e11d48',
      borderRadius: 8,
      borderRadiusLG: 10,
      borderRadiusSM: 6,
      fontFamily:
        '"Segoe UI Variable Text", "Segoe UI", "Microsoft YaHei UI", "PingFang SC", -apple-system, BlinkMacSystemFont, sans-serif',
      fontSize: 13,
      controlHeight: 34,
      controlHeightSM: 28,
      colorBgContainer: isDark ? '#141925' : '#ffffff',
      colorBgElevated: isDark ? '#1a2030' : '#ffffff',
      colorBgLayout: isDark ? '#0d111a' : '#ffffff',
      colorBorderSecondary: isDark ? '#232c3f' : '#edf1f7',
      colorBorder: isDark ? '#2a354b' : '#dfe6f0',
      colorText: isDark ? '#e6edf8' : '#1b2434',
      colorTextSecondary: isDark ? '#97a6be' : '#5b687d',
      colorTextTertiary: isDark ? '#6f7e97' : '#8d99ae',
      boxShadowSecondary: isDark
        ? '0 10px 30px rgba(0, 0, 0, 0.45)'
        : '0 8px 26px rgba(15, 35, 72, 0.08)',
    },
    components: {
      Table: {
        headerBg: isDark ? '#131926' : '#f7f9fc',
        headerColor: isDark ? '#98a6be' : '#5f6c80',
        rowHoverBg: isDark ? '#192234' : '#f5f9ff',
        rowSelectedBg: isDark ? 'rgba(22, 132, 255, 0.14)' : '#eef5ff',
        rowSelectedHoverBg: isDark ? 'rgba(22, 132, 255, 0.2)' : '#e4f0ff',
        borderColor: isDark ? '#1f283a' : '#eef2f7',
        cellPaddingBlock: 11,
        cellPaddingInline: 10,
        cellPaddingBlockSM: 7,
        cellPaddingInlineSM: 8,
      },
      Button: {
        fontWeight: 500,
        primaryShadow: '0 4px 12px rgba(22, 132, 255, 0.26)',
      },
      Input: {
        activeShadow: '0 0 0 2px rgba(22, 132, 255, 0.18)',
      },
      Tabs: {
        itemSelectedColor: '#1684ff',
        inkBarColor: '#1684ff',
        titleFontSize: 13.5,
      },
      Drawer: {
        colorBgElevated: isDark ? '#131824' : '#ffffff',
      },
      Modal: {
        borderRadiusLG: 12,
        contentBg: isDark ? '#151b28' : '#ffffff',
        headerBg: isDark ? '#151b28' : '#ffffff',
      },
    },
  };
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export function formatTimestamp(unixSec: number): string {
  if (!unixSec) return '—';
  const d = new Date(unixSec * 1000);
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}/${pad(d.getMonth() + 1)}/${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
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
  fpBrowserVersion?: string
): ActualKernelMeta {
  const family = runtime === 'camoucat' ? 'camoucat' : 'chromium';
  const eng = (detectedEngines || []).find((e) => e.family === family);
  const detectedMajor = eng?.version ? eng.version.split('.')[0] : '';
  const major = fpBrowserVersion || detectedMajor;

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
