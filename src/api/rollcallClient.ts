import { tauriInvoke } from './transport';

export interface RollCallLocationItem {
  longitude: string;
  latitude: string;
  actualLocation: string;
  weight: number;
}

export interface RollCallScheduleConfig {
  windowStart: string;
  windowEnd: string;
  times: string[];
  timeJitterMinutes: number;
}

export interface RollCallVacationRange {
  name: string;
  start: string;
  end: string;
}

export interface RollCallNotifyView {
  notifyType: string;
  hasServerchanKey: boolean;
  hasPushplusToken: boolean;
  barkUrlSet: boolean;
  wecomWebhookSet: boolean;
}

export interface RollCallConfigView {
  autoEnabled: boolean;
  username: string;
  hasPassword: boolean;
  hasToken: boolean;
  tokenPreview: string;
  hasCookie: boolean;
  longitude: string;
  latitude: string;
  actualLocation: string;
  locations: RollCallLocationItem[];
  locationJitterM: number;
  schedule: RollCallScheduleConfig;
  skipRanges: RollCallVacationRange[];
  notify: RollCallNotifyView;
  updatedAtMs: number;
}

export interface RollCallConfigPatch {
  autoEnabled?: boolean;
  username?: string;
  password?: string;
  token?: string;
  cookie?: string;
  longitude?: string;
  latitude?: string;
  actualLocation?: string;
  locations?: RollCallLocationItem[];
  locationJitterM?: number;
  schedule?: RollCallScheduleConfig;
  skipRanges?: RollCallVacationRange[];
  notifyType?: string;
  serverchanKey?: string;
  pushplusToken?: string;
  barkUrl?: string;
  wecomWebhook?: string;
}

export interface DayPlanCache {
  date: string;
  start: string;
  end: string;
  lateLine: string;
  hasPlan: boolean;
  checked: boolean;
  fstate: string;
  polygonCount: number;
  fetchedAtMs: number;
}

export interface RollCallRuntimeState {
  lastSuccessDate: string;
  lastAttemptMs: number;
  lastRunId: string;
  lastSlotKey: string;
  dayCache: DayPlanCache | null;
}

export interface RunLocation {
  lon: number;
  lat: number;
  label: string;
  jittered: boolean;
  actualLocation: string;
}

export interface RunRecord {
  id: string;
  mode: string;
  status: string;
  startedAtMs: number;
  finishedAtMs: number;
  campus: string;
  isLate: boolean;
  location: RunLocation | null;
  error: string;
  logs: string[];
}

export interface PendingSmsView {
  sessionId: string;
  phoneMasked: string;
  tip: string;
  resendAfterSecs: number;
  expireSecs: number;
}

export interface RollCallStatusSnapshot {
  config: RollCallConfigView;
  state: RollCallRuntimeState;
  running: boolean;
  hasCredential: boolean;
  hasLocation: boolean;
  todayDate: string;
  todayDone: boolean;
  activeVacation: string | null;
  pendingSms: PendingSmsView | null;
  recentRuns: RunRecord[];
}

export interface SsoStartResponse {
  status: string;
  message: string;
  tokenPreview: string;
  pendingSms: PendingSmsView | null;
}

export interface SmsSendResponse {
  ok: boolean;
  message: string;
  resendAfterSecs: number;
  expireSecs: number;
}

export interface RollCallActionResult {
  ok: boolean;
  message: string;
  run: RunRecord | null;
}

export const rollcallApi = {
  getStatus: () => tauriInvoke<RollCallStatusSnapshot>('rollcall_get_status'),
  updateConfig: (patch: RollCallConfigPatch) =>
    tauriInvoke<RollCallStatusSnapshot>('rollcall_update_config', { patch }),
  ssoStart: (username?: string, password?: string, saveCredentials = true) =>
    tauriInvoke<SsoStartResponse>('rollcall_sso_start', {
      username: username ?? null,
      password: password ?? null,
      saveCredentials,
    }),
  smsSend: (sessionId: string) =>
    tauriInvoke<SmsSendResponse>('rollcall_sms_send', { sessionId }),
  smsVerify: (sessionId: string, code: string) =>
    tauriInvoke<SsoStartResponse>('rollcall_sms_verify', { sessionId, code }),
  cookieExchange: (cookie?: string, saveCookie = true) =>
    tauriInvoke<SsoStartResponse>('rollcall_cookie_exchange', {
      cookie: cookie ?? null,
      saveCookie,
    }),
  probe: () => tauriInvoke<RollCallActionResult>('rollcall_probe'),
  runNow: (force = false) => tauriInvoke<RollCallActionResult>('rollcall_run_now', { force }),
  testNotify: () => tauriInvoke<RollCallActionResult>('rollcall_test_notify'),
  importFzuDir: (dirPath: string) =>
    tauriInvoke<RollCallStatusSnapshot>('rollcall_import_fzu_dir', { dirPath }),
  normalizeAddress: (raw: string) =>
    tauriInvoke<string>('rollcall_normalize_address', { raw }),
};
