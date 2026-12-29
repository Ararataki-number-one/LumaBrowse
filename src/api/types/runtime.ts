import type { EngineFamily, LaunchMode } from './common';
import type { ProbeResult } from './network';

export interface WindowRectView {
  profileId: number;
  pid: number;
  hwnd: number;
  left: number;
  top: number;
  right: number;
  bottom: number;
  width: number;
  height: number;
}

export interface BridgeSnapshot {
  port: number;
  mode: 'direct' | 'http' | 'socks5';
  target: string;
  connections: number;
  active: number;
  bytesUp: number;
  bytesDown: number;
  blockedCount?: number;
  mockedCount?: number;
  hostMappedCount?: number;
  lastError: string;
}

export interface CdpTarget {
  id: string;
  title: string;
  url: string;
  wsUrl: string;
}

export interface RunningSessionView {
  profileId: number;
  engineFamily: EngineFamily;
  engineLabel: string;
  pid: number;
  cdpPort: number | null;
  webdriverPort?: number | null;
  bridgePort: number | null;
  bridge: BridgeSnapshot | null;
  tabsCount: number;
  startedAt: number;
  launchMs?: number | null;
  launchMode?: LaunchMode;
}

export interface RunningTabItem {
  profileId: number;
  profileName: string;
  serial: string;
  targetId: string;
  title: string;
  url: string;
}

export interface ActivityEntry {
  id: number;
  at: number;
  level: 'info' | 'success' | 'warn' | 'error';
  message: string;
  detail: string;
}

export interface ProfileStatusEvent {
  lastUsed?:number;
  profileId: number;
  running: boolean;
  cdpPort?: number | null;
  webdriverPort?: number | null;
  bridgePort?: number | null;
  pid?: number;
  tabsCount?: number;
  engineLabel?: string;
  launchMs?: number | null;
  launchMode?: LaunchMode;
  error?: string;
}

export interface KernelDownloadProgressEvent {
  kernelId: string;
  percent: number;
  stage: string;
  downloadedBytes: number;
  totalBytes: number | null;
  speedBytesPerSec?: number;
  etaSeconds?: number | null;
  cancelled?: boolean;
  done: boolean;
  error?: string;
}

export interface ProxyProbeProgressEvent {
  addressKey: string;
  done: number;
  total: number;
  result: ProbeResult;
}

export interface ProxyTrafficEvent {
  profileId: number;
  snapshot: BridgeSnapshot;
}

export interface ProfileTabsEvent {
  profileId: number;
  tabs: CdpTarget[];
}
