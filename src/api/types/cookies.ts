export interface CookieSummaryItem {
  name: string;
  maskedValue: string;
  domain: string;
  path: string;
  expires: number | null;
  httpOnly: boolean;
  secure: boolean;
  sameSite: string;
}

export interface ProfileCookiesView {
  profileId: number;
  live: boolean;
  count: number;
  domains: Array<[string, number]>;
  items: CookieSummaryItem[];
}

export interface CookieParsePreview {
  format: 'json' | 'netscape' | 'header' | string;
  count: number;
  domains: Array<[string, number]>;
  sampleNames: string[];
}

export interface CookieTransferReport {
  sourceId: number;
  sourceLive: boolean;
  totalSourceCookies: number;
  matchedCount: number;
  liveSyncedTargets: number;
  queuedOfflineTargets: number;
  targetIds: number[];
  domainFilters: string[];
}
