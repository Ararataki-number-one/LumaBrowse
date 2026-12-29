import type { EngineFamily, LayoutMode, TagPatchMode, ThemeMode } from './common';
import type { NetworkRulesConfig } from './network';

export interface FingerprintConfig {
  enabled: boolean;
  seed: number;
  os: 'windows' | 'macos' | 'linux' | 'android' | 'ios';
  osVersion: string;
  browserVersion: string;
  userAgentMode: 'auto' | 'custom';
  userAgent: string;
  platform: string;
  languageMode: 'ip' | 'custom' | 'system';
  languages: string[];
  timezoneMode: 'ip' | 'custom' | 'system';
  timezone: string;
  geolocationMode: 'ip' | 'custom' | 'block' | 'prompt';
  geoLatitude: number;
  geoLongitude: number;
  geoAccuracy: number;
  webrtc: 'disabled' | 'replace' | 'proxy_only' | 'real';
  webrtcPublicIp: string;
  webrtcLocalIp: string;
  screenMode: 'custom' | 'real';
  screenWidth: number;
  screenHeight: number;
  colorDepth: number;
  devicePixelRatio: number;
  cpuCores: number;
  deviceMemory: number;
  canvas: 'noise' | 'real' | 'block';
  webglImage: 'noise' | 'real';
  webglMetadata: 'custom' | 'real';
  webglVendor: string;
  webglRenderer: string;
  audio: 'noise' | 'real';
  clientRects: 'noise' | 'real';
  fontsMode: 'custom' | 'real';
  fonts: string[];
  mediaDevices: 'noise' | 'real' | 'block';
  mediaMicrophones: number;
  mediaCameras: number;
  mediaSpeakers: number;
  speechVoices: 'noise' | 'real';
  doNotTrack: 'default' | 'on' | 'off';
  portScanProtection: boolean;
  portScanAllowlist: number[];
  hardwareAcceleration: boolean;
  deviceName: string;
  macAddress: string;
}

export interface ProfileConfig {
  fingerprint: FingerprintConfig;
  runtime: EngineFamily;
  runtimeVersion: string;
  extensionIds: string[];
  extensions: string[];
  bridgeAlways: boolean;
  name: string;
  group: string;
  note: string;
  tags: string[];
  home: string;
  pages: string[];
  proxy: string;
  engine: 'bing' | 'baidu' | 'duckduckgo' | 'google' | 'yahoo' | 'yandex';
  restore: boolean;
  mute: boolean;
  restricted: boolean;
  blockImages: boolean;
  blockMedia: boolean;
  zoom: number;
  width: number;
  height: number;
  theme: ThemeMode;
  placement: 'default' | 'center' | 'maximized' | 'left' | 'right';
  networkRules?: NetworkRulesConfig;
}

export interface ProfileView {
  id: number;
  config: ProfileConfig;
  proxyDisplay: string;
  hasProxyAuth: boolean;
  archived: boolean;
  pinned: boolean;
  favorite: boolean;
  color: number;
  lastUsed: number;
  created: number;
  modified: number;
  trashed: number;
  bookmarksCount: number;
  syncUuid: string;
  syncToPhone: boolean;
  syncRevision: number;
  lastSyncedFromPhoneAt?: number | null;
  phoneHandoffPending: boolean;
}

export interface ProjectSummary {
  name: string;
  label: string;
  count: number;
  running: number;
  favorite: boolean;
  layout: LayoutMode;
}

export interface BatchProfileEditPayload {
  ids: number[];
  group?: string | null;
  tags?: string[] | null;
  tagMode?: TagPatchMode;
  proxy?: string | null;
  runtime?: EngineFamily | null;
  runtimeVersion?: string | null;
  rerollFingerprint?: boolean;
  os?: FingerprintConfig['os'] | null;
  browserVersion?: string | null;
}

export interface InlineProfileUpdatePayload {
  id: number;
  name?: string;
  note?: string;
  group?: string;
  tags?: string[];
  favorite?: boolean;
  pinned?: boolean;
  color?: number;
}

export interface BookmarkItem {
  title: string;
  url: string;
}

export interface BatchCloneProfilePayload {
  sourceId: number;
  count: number;
  namePrefix: string;
  startIndex: number;
  uniqueFingerprints: boolean;
  proxyGroup?: string | null;
  uniqueProxyOnly: boolean;
  fastestHealthyOnly?: boolean;
}
