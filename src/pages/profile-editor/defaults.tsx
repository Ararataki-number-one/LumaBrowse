import type { ProfileConfig } from '../../api/types';
import { useAppStore } from '../../store/useAppStore';

export function maskProxyForSummary(raw: string): string {
  const s = raw.trim();
  if (!s) return '直连网络';
  const protoMatch = s.match(/^(socks5|http|https):\/\/(.*)$/i);
  const scheme = (protoMatch ? protoMatch[1] : 'http').toUpperCase();
  const rest = (protoMatch ? protoMatch[2] : s).split(/[/?#]/)[0];

  if (rest.includes('@')) {
    const idx = rest.lastIndexOf('@');
    const hostPort = rest.slice(idx + 1).trim();
    return hostPort ? `${scheme} · ${hostPort} (已认证)` : `${scheme} · 已认证代理`;
  }
  const parts = rest.split(':');
  if (parts.length === 4 && /^\d+$/.test(parts[1])) {
    return `${scheme} · ${parts[0]}:${parts[1]} (已认证)`;
  }
  return `${scheme} · ${rest}`;
}

export function cloneDefaultConfig(
  bootstrap: Pick<
    NonNullable<ReturnType<typeof useAppStore.getState>['bootstrap']>,
    'prefs' | 'profiles'
  > | null
): ProfileConfig {
  const base = bootstrap?.prefs.quick;
  if (base) {
    return structuredClone({
      ...base,
      name: `浏览器窗口 ${String((bootstrap?.profiles.length ?? 0) + 1).padStart(2, '0')}`,
      runtime: bootstrap?.prefs.defaultEngine || 'chromium',
      proxy: '',
    });
  }
  return {
    fingerprint: {
      enabled: true,
      seed: Math.floor(Math.random() * 2_000_000_000) + 1,
      os: 'windows',
      osVersion: '11',
      browserVersion: '148',
      userAgentMode: 'auto',
      userAgent:
        'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/148.0.0.0 Safari/537.36',
      platform: 'Win32',
      languageMode: 'custom',
      languages: ['en-US', 'en'],
      timezoneMode: 'custom',
      timezone: 'America/New_York',
      geolocationMode: 'prompt',
      geoLatitude: 40.7128,
      geoLongitude: -74.006,
      geoAccuracy: 35,
      webrtc: 'disabled',
      webrtcPublicIp: '',
      webrtcLocalIp: '',
      screenMode: 'custom',
      screenWidth: 1920,
      screenHeight: 1080,
      colorDepth: 24,
      devicePixelRatio: 1,
      cpuCores: 8,
      deviceMemory: 16,
      canvas: 'noise',
      webglImage: 'noise',
      webglMetadata: 'custom',
      webglVendor: 'Google Inc. (NVIDIA)',
      webglRenderer: 'ANGLE (NVIDIA, NVIDIA GeForce RTX 4060 Direct3D11 vs_5_0 ps_5_0, D3D11)',
      audio: 'noise',
      clientRects: 'noise',
      fontsMode: 'custom',
      fonts: ['Arial', 'Segoe UI', 'Microsoft YaHei', 'Verdana'],
      mediaDevices: 'noise',
      mediaMicrophones: 1,
      mediaCameras: 1,
      mediaSpeakers: 1,
      speechVoices: 'noise',
      doNotTrack: 'default',
      portScanProtection: true,
      portScanAllowlist: [],
      hardwareAcceleration: true,
      deviceName: 'DESKTOP-LUMA01',
      macAddress: '02:A1:4C:9E:12:08',
    },
    runtime: 'chromium',
    runtimeVersion: '',
    extensionIds: [],
    extensions: [],
    bridgeAlways: true,
    name: '新浏览器窗口',
    group: '',
    note: '',
    tags: [],
    home: '',
    pages: [],
    proxy: '',
    engine: 'google',
    restore: false,
    mute: false,
    restricted: false,
    blockImages: false,
    blockMedia: false,
    zoom: 100,
    width: 1280,
    height: 840,
    theme: 'system',
    placement: 'default',
  };
}
