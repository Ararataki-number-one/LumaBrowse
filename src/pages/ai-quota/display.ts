import type { RadarAccount as Account } from '../../api/types';

export const platforms: Record<string, string> = {
  openai: 'OpenAI',
  anthropic: 'Anthropic',
  gemini: 'Gemini',
  deepseek: 'DeepSeek',
  openrouter: 'OpenRouter',
  siliconflow: 'SiliconFlow',
  new_api: 'New API / One API',
  openai_compatible: 'OpenAI 兼容',
};

export const isProviderBlocked = (a: Account, now: number) =>
  (a.providerRetryUntilMs ?? 0) > now || (a.lastError === '仍需等待服务商重置' && a.resetAtMs > now);

export const panel = 'bg-canvas rounded-xl border border-hairline p-4 min-w-0';
export const control =
  'h-8 bg-subtle rounded-lg border border-strong px-2.5 w-full min-w-0 text-ink text-[12.5px]';
export const line = 'flex flex-wrap items-center gap-2';

export const time = (n: number) =>
  n ? new Date(n).toLocaleTimeString('zh-CN', { hour12: false }) : '尚未检测';
export const duration = (end: number, now: number) => {
  const left = Math.max(0, Math.ceil((end - now) / 1000));
  return [Math.floor(left / 3600), Math.floor(left / 60) % 60, left % 60]
    .map((x) => String(x).padStart(2, '0'))
    .join(':');
};
