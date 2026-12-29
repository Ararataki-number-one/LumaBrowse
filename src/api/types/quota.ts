export type RadarAccount = {
  healthScore: number;
  consecutiveErrors: number;
  nextResetSecs: number;
  providerRetryUntilMs?: number;
  modelFilter: string;
  todayRequests: number;
  todayTokens: number;
  avgLatencyMs: number;
  id: string;
  name: string;
  provider: string;
  mode: string;
  maskedKey: string;
  profileId: number;
  syncUuid: string;
  status: 'ready' | 'low' | 'cooldown' | 'error' | 'exhausted';
  remainingPercent: number | null;
  balanceText: string;
  cooldownUntilMs: number;
  resetAtMs: number;
  priority: number;
  enabled: boolean;
  lastCheckedMs: number;
  lastError: string;
  group: string;
  lowThresholdPercent: number;
  windowSec: number;
  running: boolean;
};

export type RadarHealth = {
  ok: boolean;
  gatewayRunning: boolean;
  gatewayPort: number;
  strategy: string;
  readyCount: number;
  cooldownCount: number;
  errorCount: number;
  exhaustedCount: number;
  selected: { openai: string | null; anthropic: string | null };
  accounts: Pick<RadarAccount, 'id' | 'provider' | 'enabled' | 'status' | 'healthScore' |
    'avgLatencyMs' | 'consecutiveErrors' | 'nextResetSecs'>[];
};

export type RadarView = {
  todayRequests: number;
  todayFailovers: number;
  todayTokens: number;
  gatewayRunning: boolean;
  gatewayPort: number;
  activeAccountId: string;
  updatedAtMs: number;
  strategy: string;
  accounts: RadarAccount[];
  recentSwitches: { fromName: string; toName: string; atMs: number; reason: string }[];
};
