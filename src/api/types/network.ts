export interface HostMappingRule {
  host: string;
  target: string;
  enabled: boolean;
}

export interface MockRule {
  urlPattern: string;
  status: number;
  contentType: string;
  body: string;
  enabled: boolean;
}

export interface NetworkRulesConfig {
  enabled: boolean;
  blockTrackers: boolean;
  blockDomains: string[];
  hosts: HostMappingRule[];
  mocks: MockRule[];
  captureRequests: boolean;
}

export interface NetworkLogEntry {
  id: number;
  at: number;
  method: string;
  host: string;
  port: number;
  path: string;
  action: 'allow' | 'blocked' | 'mocked' | 'host_mapped' | string;
  detail: string;
}

export interface RouteView {
  id: string;
  name: string;
  addressDisplay: string;
  scheme: 'http' | 'socks5';
  hostPort: string;
  hasAuth: boolean;
  note: string;
  group: string;
  country: string;
  countryCode: string;
  city: string;
  timezone: string;
  asn: string;
  isp: string;
  lastIp: string;
  lastLatencyMs: number | null;
  recentLatencies?: number[];
  lastError: string;
  lastCheckedAt: number;
  created: number;
}

export interface RouteInput {
  id?: string;
  name: string;
  address: string;
  note?: string;
  group?: string;
}

export interface ParsedProxyPreview {
  raw: string;
  valid: boolean;
  name: string;
  normalized: string;
  display: string;
  scheme: string;
  hasAuth: boolean;
  error?: string;
}

export interface ProbeResult {
  addressKey: string;
  ok: boolean;
  ip: string;
  country: string;
  countryCode: string;
  region?: string;
  city: string;
  postal?: string;
  timezone: string;
  isp: string;
  org?: string;
  asn: string;
  latitude: number | null;
  longitude: number | null;
  languages: string[];
  isDatacenter?: boolean;
  riskScore?: number;
  ipTypeLabel?: string;
  source?: string;
  ms: number;
  at: number;
  error: string;
}
