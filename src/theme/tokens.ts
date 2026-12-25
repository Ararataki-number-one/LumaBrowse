import { theme, type ThemeConfig } from 'antd';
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

export function getAntdTheme(resolved: ResolvedTheme | boolean): ThemeConfig {
  const mode: ResolvedTheme =
    typeof resolved === 'boolean' ? (resolved ? 'dark' : 'light') : resolved;
  const isDark = mode === 'dark';
  const isWarm = mode === 'warm';

  return {
    algorithm: isDark ? theme.darkAlgorithm : theme.defaultAlgorithm,
    token: {
      colorPrimary: isWarm ? '#b45309' : isDark ? '#60a5fa' : '#1d4ed8',
      colorInfo: isWarm ? '#b45309' : isDark ? '#60a5fa' : '#1d4ed8',
      colorSuccess: isWarm ? '#2f6f4e' : isDark ? '#34d399' : '#15803d',
      colorWarning: isWarm ? '#b45309' : isDark ? '#fbbf24' : '#b45309',
      colorError: isWarm ? '#b9382c' : isDark ? '#fb7185' : '#dc2626',
      borderRadius: 8,
      borderRadiusLG: 10,
      borderRadiusSM: 6,
      fontFamily:
        '"Segoe UI Variable Text", "Segoe UI", "Microsoft YaHei UI", "PingFang SC", -apple-system, BlinkMacSystemFont, sans-serif',
      fontSize: 13,
      controlHeight: 34,
      controlHeightSM: 28,
      motionDurationFast: '0.08s',
      motionDurationMid: '0.12s',
      motionDurationSlow: '0.16s',
      colorBgContainer: isDark ? '#10131a' : isWarm ? '#fbf8f2' : '#ffffff',
      colorBgElevated: isDark ? '#161b26' : isWarm ? '#fdfbf7' : '#ffffff',
      colorBgLayout: isDark ? '#090b10' : isWarm ? '#efe9dd' : '#f3f4f6',
      colorFillAlter: isDark ? '#161b26' : isWarm ? '#f2ece0' : '#f4f5f7',
      colorFillSecondary: isDark
        ? 'rgba(255, 255, 255, 0.08)'
        : isWarm
          ? 'rgba(68, 52, 34, 0.06)'
          : 'rgba(15, 23, 42, 0.05)',
      colorBorderSecondary: isDark ? 'rgba(255,255,255,0.08)' : isWarm ? '#e5dccb' : '#ebedf0',
      colorBorder: isDark ? 'rgba(255,255,255,0.14)' : isWarm ? '#d7cbb5' : '#dadde3',
      colorText: isDark ? '#f1f5f9' : isWarm ? '#241e18' : '#111827',
      colorTextSecondary: isDark ? '#a3b1c6' : isWarm ? '#6b5d4f' : '#4b5563',
      colorTextTertiary: isDark ? '#74839b' : isWarm ? '#918272' : '#788294',
      colorTextPlaceholder: isDark ? '#64748b' : isWarm ? '#9c8d7d' : '#94a3b8',
      boxShadowSecondary: isDark
        ? '0 14px 36px rgba(0, 0, 0, 0.58), 0 0 0 1px rgba(255, 255, 255, 0.08)'
        : isWarm
          ? '0 10px 28px rgba(48, 34, 18, 0.10)'
          : '0 8px 26px rgba(15, 23, 42, 0.08)',
    },
    components: {
      Table: {
        headerBg: isDark ? '#141923' : isWarm ? '#f4eee2' : '#f7f8fa',
        headerColor: isDark ? '#a3b1c6' : isWarm ? '#6b5d4f' : '#525b6a',
        rowHoverBg: isDark ? '#1a202e' : isWarm ? '#f3ece0' : '#f5f6f9',
        rowSelectedBg: isDark
          ? 'rgba(96, 165, 250, 0.14)'
          : isWarm
            ? 'rgba(180, 83, 9, 0.09)'
            : 'rgba(29, 78, 216, 0.07)',
        rowSelectedHoverBg: isDark
          ? 'rgba(96, 165, 250, 0.2)'
          : isWarm
            ? 'rgba(180, 83, 9, 0.13)'
            : 'rgba(29, 78, 216, 0.11)',
        borderColor: isDark ? 'rgba(255,255,255,0.07)' : isWarm ? '#ebe3d4' : '#eef0f3',
        footerBg: isDark ? '#10131a' : isWarm ? '#f8f4ec' : '#fafafa',
        cellPaddingBlock: 10,
        cellPaddingInline: 10,
        cellPaddingBlockSM: 7,
        cellPaddingInlineSM: 8,
      },
      Button: {
        fontWeight: 500,
        defaultBg: isDark ? '#161b26' : isWarm ? '#fbf8f2' : '#ffffff',
        defaultBorderColor: isDark ? 'rgba(255,255,255,0.14)' : isWarm ? '#d7cbb5' : '#d8dce3',
        defaultColor: isDark ? '#f1f5f9' : isWarm ? '#241e18' : '#111827',
        defaultHoverBg: isDark ? '#1e2534' : isWarm ? '#f2ece0' : '#f4f5f7',
        defaultHoverBorderColor: isDark ? 'rgba(255,255,255,0.22)' : isWarm ? '#b45309' : '#94a3b8',
        primaryShadow: 'none',
      },
      Input: {
        colorBgContainer: isDark ? '#131822' : isWarm ? '#f6f1e7' : '#f7f8fa',
        activeBg: isDark ? '#161b26' : isWarm ? '#fbf8f2' : '#ffffff',
        hoverBg: isDark ? '#161b26' : isWarm ? '#f2ece0' : '#f3f4f6',
        activeShadow: isWarm
          ? '0 0 0 2px rgba(180, 83, 9, 0.18)'
          : '0 0 0 2px rgba(29, 78, 216, 0.18)',
      },
      Select: {
        colorBgContainer: isDark ? '#131822' : isWarm ? '#f6f1e7' : '#f7f8fa',
        colorBgElevated: isDark ? '#161b26' : isWarm ? '#fdfbf7' : '#ffffff',
        optionSelectedBg: isDark
          ? 'rgba(96, 165, 250, 0.18)'
          : isWarm
            ? 'rgba(180, 83, 9, 0.12)'
            : 'rgba(29, 78, 216, 0.09)',
        optionActiveBg: isDark ? '#1e2636' : isWarm ? '#f2ece0' : '#f4f5f7',
      },
      Tabs: {
        itemColor: isDark ? '#98a6bc' : isWarm ? '#6b5d4f' : '#525b6a',
        itemHoverColor: isDark ? '#f1f5f9' : isWarm ? '#241e18' : '#111827',
        itemSelectedColor: isDark ? '#60a5fa' : isWarm ? '#b45309' : '#1d4ed8',
        inkBarColor: isDark ? '#60a5fa' : isWarm ? '#b45309' : '#1d4ed8',
        titleFontSize: 13.5,
      },
      Drawer: {
        colorBgElevated: isDark ? '#121620' : isWarm ? '#fbf8f2' : '#ffffff',
      },
      Modal: {
        borderRadiusLG: 12,
        contentBg: isDark ? '#141924' : isWarm ? '#fbf8f2' : '#ffffff',
        headerBg: isDark ? '#141924' : isWarm ? '#fbf8f2' : '#ffffff',
      },
      Popover: {
        colorBgElevated: isDark ? '#192234' : '#ffffff',
      },
      Dropdown: {
        colorBgElevated: isDark ? '#192234' : '#ffffff',
        controlItemBgHover: isDark ? '#222e46' : '#f3f7ff',
      },
      Descriptions: {
        labelBg: isDark ? '#161e2e' : '#f7f9fc',
        contentColor: isDark ? '#e2eaf6' : '#1b2434',
      },
      Collapse: {
        headerBg: isDark ? '#151d2d' : '#f7f9fc',
        contentBg: isDark ? '#121825' : '#ffffff',
      },
      Alert: {
        colorInfoBg: isDark ? 'rgba(22, 132, 255, 0.12)' : '#f0f7ff',
        colorInfoBorder: isDark ? 'rgba(44, 143, 255, 0.32)' : '#bae0ff',
        colorSuccessBg: isDark ? 'rgba(34, 197, 94, 0.12)' : '#f0fdf4',
        colorSuccessBorder: isDark ? 'rgba(34, 197, 94, 0.32)' : '#bbf7d0',
      },
      Tooltip: {
        colorBgSpotlight: isDark ? '#243047' : '#1b2434',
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
