import { useEffect, useState } from 'react';
import { api } from '../api/client';
import type {
  DetectedEngine,
  FingerprintConfig,
  ProfileConfig,
  RouteView,
} from '../api/types';

export type ConflictSeverity = 'error' | 'warn';

export interface FingerprintConflict {
  id: 'os-ua-platform-fonts' | 'proxy-geo-mismatch' | 'proxy-webrtc-leak' | 'kernel-version-drift';
  severity: ConflictSeverity;
  title: string;
  detail: string;
  fixHint: string;
}

const OS_DEFAULT_PLATFORM: Record<FingerprintConfig['os'], string> = {
  windows: 'Win32',
  macos: 'MacIntel',
  linux: 'Linux x86_64',
  android: 'Linux armv8l',
  ios: 'iPhone',
};

const OS_DEFAULT_FONTS: Record<FingerprintConfig['os'], string[]> = {
  windows: ['Arial', 'Segoe UI', 'Microsoft YaHei', 'Verdana', 'Consolas', 'Tahoma'],
  macos: ['SF Pro Text', 'Helvetica Neue', 'PingFang SC', 'Menlo', 'Arial', 'Times'],
  linux: ['DejaVu Sans', 'Liberation Sans', 'Noto Sans CJK SC', 'Ubuntu', 'Monospace'],
  android: ['Roboto', 'Noto Sans', 'Droid Sans', 'Noto Sans CJK SC'],
  ios: ['SF Pro Text', 'Helvetica Neue', 'PingFang SC', 'Arial'],
};

const COUNTRY_DEFAULT_GEO: Record<string, { timezone: string; languages: string[] }> = {
  JP: { timezone: 'Asia/Tokyo', languages: ['ja-JP', 'ja', 'en-US'] },
  US: { timezone: 'America/New_York', languages: ['en-US', 'en'] },
  GB: { timezone: 'Europe/London', languages: ['en-GB', 'en'] },
  DE: { timezone: 'Europe/Berlin', languages: ['de-DE', 'de', 'en-US'] },
  FR: { timezone: 'Europe/Paris', languages: ['fr-FR', 'fr', 'en-US'] },
  NL: { timezone: 'Europe/Amsterdam', languages: ['nl-NL', 'nl', 'en-US'] },
  SG: { timezone: 'Asia/Singapore', languages: ['en-SG', 'en', 'zh-SG'] },
  HK: { timezone: 'Asia/Hong_Kong', languages: ['zh-HK', 'zh', 'en-US'] },
  CN: { timezone: 'Asia/Shanghai', languages: ['zh-CN', 'zh'] },
  KR: { timezone: 'Asia/Seoul', languages: ['ko-KR', 'ko', 'en-US'] },
  CA: { timezone: 'America/Toronto', languages: ['en-CA', 'en'] },
  AU: { timezone: 'Australia/Sydney', languages: ['en-AU', 'en'] },
};

const WINDOWS_ONLY_FONTS = new Set(['segoe ui', 'microsoft yahei', 'consolas', 'calibri', 'cambria', 'tahoma']);
const MACOS_ONLY_FONTS = new Set(['sf pro text', 'sf pro display', 'pingfang sc', 'menlo', 'applegothic', 'hiragino sans']);

function buildAuthenticUa(os: FingerprintConfig['os'], major: string): string {
  const v = major.replace(/[^0-9]/g, '') || '148';
  switch (os) {
    case 'macos':
      return `Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/${v}.0.0.0 Safari/537.36`;
    case 'linux':
      return `Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/${v}.0.0.0 Safari/537.36`;
    case 'android':
      return `Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/${v}.0.0.0 Mobile Safari/537.36`;
    case 'ios':
      return `Mozilla/5.0 (iPhone; CPU iPhone OS 17_6 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/${v}.0.0.0 Mobile/15E148 Safari/604.1`;
    default:
      return `Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/${v}.0.0.0 Safari/537.36`;
  }
}

export function resolveActiveChromiumMajor(
  detectedEngines: DetectedEngine[] | undefined
): string | null {
  const cr = detectedEngines?.find((e) => e.family === 'chromium' && e.available && e.version);
  if (!cr) return null;
  const major = cr.version.split('.')[0]?.replace(/[^0-9]/g, '');
  return major || null;
}

// Keep the editor's preview tied to the exact draft that produced it.
export function useFingerprintPreview(fp: FingerprintConfig) {
  const [preview, setPreview] = useState<{ source: FingerprintConfig; fixed: FingerprintConfig }>();
  useEffect(() => {
    if (!fp.enabled) return;
    let active = true;
    const timer = setTimeout(() => {
      void api.generateFingerprint(fp.os, fp, 'coherence').then((fixed) => {
        if (active) setPreview({ source: fp, fixed });
      }).catch(() => {});
    }, 200);
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [fp]);
  return preview?.source === fp ? preview.fixed : undefined;
}

/**
 * Pure consistency auditor for the 46-item anti-detect fingerprint configuration.
 */
export function auditFingerprintConsistency(
  config: ProfileConfig,
  linkedRoute: RouteView | null,
  detectedEngines: DetectedEngine[] | undefined,
  hasAnyProxyBound: boolean,
  corrected?: FingerprintConfig
): FingerprintConflict[] {
  const fp = config.fingerprint;
  if (!fp.enabled) return [];

  const conflicts: FingerprintConflict[] = [];

  // 1. OS vs User-Agent / Platform / Fonts consistency
  const ua = fp.userAgent || '';
  const plat = (fp.platform || '').toLowerCase();
  const osIssues: string[] = [];

  if (fp.os === 'windows') {
    if (!/Windows NT/i.test(ua)) osIssues.push('User-Agent 未包含 Windows NT 标识');
    if (!plat.includes('win')) osIssues.push(`Platform (${fp.platform}) 与 Windows 冲突`);
    if (
      fp.fontsMode === 'custom' &&
      fp.fonts.some((f) => MACOS_ONLY_FONTS.has(f.trim().toLowerCase()))
    ) {
      osIssues.push('字体白名单混入 macOS 专属字体');
    }
  } else if (fp.os === 'macos') {
    if (!/Macintosh|Mac OS X/i.test(ua)) osIssues.push('User-Agent 未包含 Macintosh 标识');
    if (!plat.includes('mac')) osIssues.push(`Platform (${fp.platform}) 与 macOS 冲突`);
    if (
      fp.fontsMode === 'custom' &&
      fp.fonts.some((f) => WINDOWS_ONLY_FONTS.has(f.trim().toLowerCase()))
    ) {
      osIssues.push('字体白名单混入 Windows 专属字体');
    }
  } else if (fp.os === 'linux') {
    if (!/Linux|X11/i.test(ua) || /Android/i.test(ua)) osIssues.push('User-Agent 与 Linux 桌面不符');
    if (!plat.includes('linux')) osIssues.push(`Platform (${fp.platform}) 与 Linux 冲突`);
  } else if (fp.os === 'android') {
    if (!/Android/i.test(ua)) osIssues.push('User-Agent 未包含 Android 标识');
    if (!plat.includes('linux') && !plat.includes('arm')) {
      osIssues.push(`Platform (${fp.platform}) 与 Android 冲突`);
    }
  } else if (fp.os === 'ios') {
    if (!/iPhone|iPad|CPU OS/i.test(ua)) osIssues.push('User-Agent 未包含 iOS 标识');
    if (!plat.includes('iphone') && !plat.includes('ipad')) {
      osIssues.push(`Platform (${fp.platform}) 与 iOS 冲突`);
    }
  }

  if (corrected) {
    const fields = (Object.keys(corrected) as (keyof FingerprintConfig)[]).filter(
      (k) => JSON.stringify(fp[k]) !== JSON.stringify(corrected[k])
    );
    const labels: Partial<Record<keyof FingerprintConfig, string>> = {
      userAgent: 'UA', platform: '平台', fonts: '字体', webglVendor: '显卡厂商',
      webglRenderer: '渲染器', cpuCores: 'CPU 核数', deviceMemory: '内存',
      screenWidth: '屏幕宽度', screenHeight: '屏幕高度', devicePixelRatio: 'DPR', colorDepth: '色深',
    };
    if (fields.length) osIssues.push('需校准的参数包括' + fields.map(k => labels[k] || k).join('、'));
  }

  if (osIssues.length > 0) {
    conflicts.push({
      id: 'os-ua-platform-fonts',
      severity: 'error',
      title: `系统身份 (${fp.os.toUpperCase()}) 与指纹配置存在矛盾`,
      detail: osIssues.join('；'),
      fixHint: `按当前系统修复身份、字体和设备参数`,
    });
  }

  // 2. Proxy geo vs Timezone / Language consistency
  if (linkedRoute) {
    const cc = (linkedRoute.countryCode || '').toUpperCase();
    const expectedGeo = COUNTRY_DEFAULT_GEO[cc];
    const targetTz = linkedRoute.timezone || expectedGeo?.timezone || '';
    const geoIssues: string[] = [];

    if (targetTz && fp.timezoneMode === 'custom' && fp.timezone && fp.timezone !== targetTz) {
      const sameRegion =
        cc === 'US' &&
        fp.timezone.startsWith('America/') &&
        !linkedRoute.timezone;
      if (!sameRegion) {
        geoIssues.push(`窗口时区 (${fp.timezone}) 与代理地区 (${cc || targetTz} · ${targetTz}) 不一致`);
      }
    }
    if (expectedGeo && fp.languageMode === 'custom' && fp.languages.length > 0) {
      const primary = (fp.languages[0] || '').toLowerCase();
      const wantPrefix = expectedGeo.languages[0].split('-')[0].toLowerCase();
      if (!primary.startsWith(wantPrefix)) {
        geoIssues.push(
          `首选语言 (${fp.languages[0]}) 与代理地区 (${cc} 推荐 ${expectedGeo.languages[0]}) 偏差`
        );
      }
    }
    if (geoIssues.length > 0) {
      conflicts.push({
        id: 'proxy-geo-mismatch',
        severity: 'warn',
        title: '绑定代理出口地区与时区 / 语言指纹不匹配',
        detail: geoIssues.join('；'),
        fixHint: `自动同步为 ${targetTz || '出口时区'} 与 ${expectedGeo?.languages.join(', ') || '出口语言'}`,
      });
    }
  }

  // 3. Bound proxy + WebRTC real IP leak risk
  if (hasAnyProxyBound && fp.webrtc === 'real') {
    conflicts.push({
      id: 'proxy-webrtc-leak',
      severity: 'error',
      title: '已绑定代理但 WebRTC 为真实直通（存在真实 IP 泄漏风险）',
      detail: 'WebRTC 设为 real 时，STUN/ICE 候选可能绕过代理隧道暴露本机真实公网或局域网 IP。',
      fixHint: '自动切换 WebRTC 策略为 disabled（或代理隔离替换）',
    });
  }

  // 4. browserVersion vs active kernel major version mismatch
  if (config.runtime === 'chromium') {
    const activeMajor = resolveActiveChromiumMajor(detectedEngines);
    const uaMatch = ua.match(/(?:Chrome|CriOS)\/(\d+)\./i);
    const uaMajor = uaMatch?.[1] || '';
    const verIssues: string[] = [];
    if (activeMajor && fp.browserVersion && fp.browserVersion !== activeMajor) {
      verIssues.push(
        `配置主版本 v${fp.browserVersion} 与当前激活内核主版本 v${activeMajor} 不一致（UA/ClientHint 撕裂风险）`
      );
    }
    if (uaMajor && fp.browserVersion && uaMajor !== fp.browserVersion) {
      verIssues.push(`UA 中 Chrome/${uaMajor} 与配置主版本 v${fp.browserVersion} 不匹配`);
    }
    if (verIssues.length > 0) {
      conflicts.push({
        id: 'kernel-version-drift',
        severity: 'warn',
        title: '浏览器版本与激活内核 / UA 存在版本撕裂',
        detail: verIssues.join('；'),
        fixHint: `自动对齐至激活内核主版本 v${activeMajor || fp.browserVersion} 并同步 UA`,
      });
    }
  }

  return conflicts;
}

/**
 * Resolves all detected fingerprint conflicts in one atomic pure transform.
 */
export function autoAlignFingerprintConfig(
  config: ProfileConfig,
  linkedRoute: RouteView | null,
  detectedEngines: DetectedEngine[] | undefined,
  hasAnyProxyBound: boolean,
  corrected?: FingerprintConfig
): ProfileConfig {
  const next = structuredClone(corrected ? { ...config, fingerprint: corrected } : config);
  const fp = next.fingerprint;

  // Align Chromium major version
  const activeMajor =
    next.runtime === 'chromium' ? resolveActiveChromiumMajor(detectedEngines) : null;
  if (activeMajor && fp.browserVersion !== activeMajor) {
    fp.browserVersion = activeMajor;
    fp.userAgent = fp.userAgent.replace(/(Chrome|CriOS)\/\d+\./, (_, brand) => brand + '/' + activeMajor + '.');
  }

  // An IPC preview already repaired the conflicting fields. Keep valid custom settings.
  if (!corrected) {
    fp.platform = OS_DEFAULT_PLATFORM[fp.os] || 'Win32';
    fp.userAgent = buildAuthenticUa(fp.os, fp.browserVersion || activeMajor || '148');
    if (fp.fontsMode === 'custom') {
      fp.fonts = [...(OS_DEFAULT_FONTS[fp.os] || OS_DEFAULT_FONTS.windows)];
    }
  }

  // Align WebRTC when proxy bound
  if (hasAnyProxyBound && fp.webrtc === 'real') {
    fp.webrtc = 'disabled';
  }

  // Align geo from linked proxy route
  if (linkedRoute) {
    const cc = (linkedRoute.countryCode || '').toUpperCase();
    const geo = COUNTRY_DEFAULT_GEO[cc];
    const targetTz = linkedRoute.timezone || geo?.timezone;
    if (targetTz) {
      fp.timezoneMode = 'custom';
      fp.timezone = targetTz;
    }
    if (geo?.languages?.length) {
      fp.languageMode = 'custom';
      fp.languages = [...geo.languages];
    }
  }

  return next;
}

export const FINGERPRINT_PRESET_FORMAT = 'lumabrowse-fingerprint-preset-v1';

export function serializeFingerprintPreset(fp: FingerprintConfig): string {
  // Sanitized export: exclusively FingerprintConfig, zero proxy credentials, names, or account secrets.
  const sanitized: FingerprintConfig = structuredClone(fp);
  sanitized.webrtcPublicIp = '';
  sanitized.webrtcLocalIp = '';
  return JSON.stringify(
    {
      format: FINGERPRINT_PRESET_FORMAT,
      exportedAt: Math.floor(Date.now() / 1000),
      fingerprint: sanitized,
    },
    null,
    2
  );
}

export function parseFingerprintPreset(
  rawText: string,
  fallback: FingerprintConfig
): FingerprintConfig {
  const parsed = JSON.parse(rawText) as Record<string, unknown>;
  const candidate =
    parsed && typeof parsed === 'object' && parsed.fingerprint && typeof parsed.fingerprint === 'object'
      ? (parsed.fingerprint as Partial<FingerprintConfig>)
      : (parsed as Partial<FingerprintConfig>);

  if (!candidate || typeof candidate !== 'object' || !candidate.os) {
    throw new Error('无效的指纹预设 JSON：缺少 fingerprint / os 字段');
  }
  const validOs = ['windows', 'macos', 'linux', 'android', 'ios'];
  if (!validOs.includes(String(candidate.os))) {
    throw new Error(`不支持的操作系统类型：${String(candidate.os)}`);
  }
  return {
    ...structuredClone(fallback),
    ...candidate,
    webrtcPublicIp: '',
    webrtcLocalIp: '',
  };
}
