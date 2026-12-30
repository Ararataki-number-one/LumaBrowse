import type { RadarView } from '../../api/types';
import { Button } from '../../components/ui';
import { line, panel, time } from './display';
import type { RadarModel } from './useRadar';

interface StrategyProps {
  v: RadarView;
  run: RadarModel['run'];
  busy: boolean;
}

export function StrategyPanel({ v, run, busy }: StrategyProps) {
  return (
    <section className="grid gap-3 grid-cols-[1fr_1.3fr]">
      <div className={panel + ' space-y-3'}>
        <h2 className="text-sm text-ink font-semibold">切换策略</h2>
        <div className={line}>
          {[
            ['priority', '优先级顺延'],
            ['round_robin', '轮询'],
            ['highest_quota', '最高余量'],
            ['health_weighted', '智能健康加权'],
          ].map(([strategy, title]) => (
            <Button
              key={strategy}
              size="sm"
              aria-pressed={strategy === v.strategy}
              disabled={busy}
              variant={strategy === v.strategy ? 'soft' : 'outline'}
              onClick={() => void run('set_strategy', { strategy })}
            >
              {title}
            </Button>
          ))}
        </div>
        <p className="text-xs leading-relaxed">
          同组优先，组内无可用账号时再跨组匹配协议和模型。健康分综合余量、请求成功率、连续故障和首包延迟。冷却到期后先放行一次请求。
        </p>
      </div>
      <div className={panel + ' space-y-2'}>
        <h2 className="text-sm text-ink font-semibold">近期切换</h2>
        {!v.recentSwitches.length && <p>还没有切换记录。</p>}
        {v.recentSwitches.slice(0, 5).map((log, i) => (
          <p className={line + ' text-xs'} key={log.atMs + '-' + i}>
            <time>{time(log.atMs)}</time>
            <span className="break-all text-ink">
              {log.fromName || '未选择'} → {log.toName}
            </span>
            <span className="ml-auto">{log.reason}</span>
          </p>
        ))}
      </div>
    </section>
  );
}
