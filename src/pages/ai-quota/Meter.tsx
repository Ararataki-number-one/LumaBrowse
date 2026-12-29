import type { RadarAccount as Account } from '../../api/types';
import { duration } from './display';

export function Meter({ account: a, now }: { account: Account; now: number }) {
  const cooldown = a.status === 'cooldown';
  const fraction = cooldown
    ? Math.min(100, Math.max(0, ((a.cooldownUntilMs - now) * 0.1) / a.windowSec))
    : a.remainingPercent;
  return (
    <div className="min-w-0 text-xs space-y-1.5">
      <div className="flex flex-wrap items-center gap-2 tabular-nums">
        <span className="break-all">
          {cooldown
            ? '剩余 ' + duration(a.cooldownUntilMs, now)
            : a.balanceText ||
              (a.mode === 'browser_profile'
                ? '手动计时 · ' + a.windowSec / 3600 + ' 小时'
                : '未获取额度')}
        </span>
        {!cooldown && fraction != null && (
          <b className="ml-auto text-ink">{Number(fraction.toFixed(1))}%</b>
        )}
      </div>
      {fraction != null && (
        <div className="h-1.5 bg-subtle rounded-full overflow-hidden">
          <div
            className={
              'h-full rounded-full ' +
              (cooldown ? 'bg-accent' : a.status === 'low' ? 'bg-warning' : 'bg-success')
            }
            style={{ width: fraction + '%' }}
          />
        </div>
      )}
    </div>
  );
}
