import { Clock3, Globe, KeyRound } from 'lucide-react';
import type { RadarAccount as Account } from '../../api/types';
import { Badge, Button } from '../../components/ui';
import { duration, isProviderBlocked, line, panel, platforms, time } from './display';
import { Meter } from './Meter';
import type { RadarModel, ShowAccountForm } from './useRadar';

const labels = { ready: '就绪', low: '低额', exhausted: '已用尽', cooldown: '冷却中', error: '异常' };
const styles = {
  ready: 'success',
  low: 'warning',
  cooldown: 'accent',
  error: 'danger',
  exhausted: 'danger',
} as const;

interface AccountCardProps extends Pick<RadarModel, 'active' | 'busy' | 'now' | 'run'> {
  account: Account;
  show: ShowAccountForm;
}

export function AccountCard({ account: a, active, busy, now, run, show }: AccountCardProps) {
  const browser = a.mode === 'browser_profile';
  const blocked = isProviderBlocked(a, now);
  return (
    <article
      data-testid="quota-account"
      className={panel + ' space-y-3 ' + (active?.id === a.id ? 'border-accent/60' : '')}
    >
      <div className={line}>
        {browser ? <Globe size={16} /> : <KeyRound size={16} />}
        <h3 className="font-semibold text-sm text-ink break-all">{a.name}</h3>
        <Badge>{platforms[a.provider]}</Badge>
        <Badge variant="outline">健康 {a.healthScore}</Badge>
        {a.id === active?.id && <Badge variant="accent">主账号</Badge>}
        <Badge
          variant={a.enabled ? (blocked ? 'warning' : styles[a.status]) : 'default'}
          className="ml-auto"
        >
          {a.enabled ? (blocked ? '上游限流' : labels[a.status]) : '已停用'}
        </Badge>
      </div>
      <div className={line + ' text-xs'}>
        <span className="truncate">
          {a.group || '默认组'} · 优先级 {a.priority}
        </span>
        <code>
          {browser
            ? '窗口 ' + a.profileId + ' · ' + (a.running ? '运行中' : '未运行')
            : a.maskedKey}
        </code>
        <span className="ml-auto">{browser ? '手动额度计时' : time(a.lastCheckedMs)}</span>
      </div>
      {!browser && (
        <div className="flex gap-2 items-center flex-wrap text-xs tabular-nums">
          <button
            title="编辑模型前缀"
            onClick={() => show('set_filter', a)}
            className="max-w-[52%] rounded-md bg-subtle border border-hairline px-2 py-1 cursor-pointer hover:border-accent break-all text-ink"
          >
            {a.modelFilter || '全部模型'}
          </button>
          <span className="ml-auto">
            {a.todayRequests ?? 0} 次 · {(a.todayTokens ?? 0).toLocaleString()} Token ·{' '}
            {a.avgLatencyMs ? '首包 ' + a.avgLatencyMs + ' ms' : '暂无延迟'}
          </span>
        </div>
      )}
      <Meter account={a} now={now} />
      {a.lastError && (
        <p className="text-xs">
          {a.lastError}
          {a.status === 'ready' && a.resetAtMs > now
            ? ' · ' + duration(a.resetAtMs, now)
            : ''}
        </p>
      )}
      <div className={line}>
        <Button
          size="xs"
          variant="soft"
          disabled={busy || !a.enabled || !['ready', 'low'].includes(a.status) || blocked}
          onClick={() => void run('activate', { accountId: a.id })}
        >
          {browser ? '打开隔离窗' : '设为主账号'}
        </Button>
        <Button
          size="xs"
          disabled={busy || !a.enabled || blocked || a.status === 'cooldown'}
          onClick={() => void run(browser ? 'next_ready' : 'probe', { accountId: a.id })}
        >
          {browser ? '切到下一窗口' : '立刻检测'}
        </Button>
        {['cooldown', 'error'].includes(a.status) ? (
          <Button
            size="xs"
            disabled={busy}
            onClick={() => void run('clear_cooldown', { accountId: a.id })}
          >
            解除冷却
          </Button>
        ) : (
          <>
            {' '}
            <Button
              size="xs"
              onClick={() => show('mark_cooldown', a)}
              disabled={
                blocked ||
                a.status === 'cooldown' ||
                a.status === 'exhausted' ||
                a.status === 'error'
              }
            >
              <Clock3 size={12} />
              冷却
            </Button>
          </>
        )}
        <Button
          size="xs"
          className="ml-auto"
          variant="ghost"
          disabled={busy}
          onClick={() => void run('toggle', { accountId: a.id })}
        >
          {a.enabled ? '停用' : '启用'}
        </Button>
        <Button size="xs" variant="ghost" onClick={() => show('delete', a)}>
          移除
        </Button>
      </div>
    </article>
  );
}
