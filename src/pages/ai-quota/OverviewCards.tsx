import { reportError } from '../../runtime/actions';
import { Activity, CircleGauge, Copy, Network } from 'lucide-react';
import { api } from '../../api/client';
import type { RadarView } from '../../api/types';
import { Badge, Button, toast } from '../../components/ui';
import { Guide } from '../PhaseFive';
import { isProviderBlocked, line, panel, platforms } from './display';
import type { RadarModel, ShowAccountForm } from './useRadar';

interface OverviewProps extends Omit<RadarModel, 'v' | 'retry'> {
  v: RadarView;
  show: ShowAccountForm;
}

export function OverviewCards({ v, list, ready, now, active, busy, run, show }: OverviewProps) {
  const url = 'http://127.0.0.1:' + (v?.gatewayPort ?? 17892);
  const running = v.gatewayRunning;

  async function selfTest() {
    try {
      const health = await api.quotaHealth();
      const name = (id: string | null) => list.find((a) => a.id === id)?.name ?? '无';
      const showResult = health.ok ? toast.success : toast.warning;
      showResult(
        health.ok ? '网关自检通过' : health.gatewayRunning ? '暂无可用 API 账号' : '网关未运行',
        `可用 ${health.readyCount} · 冷却 ${health.cooldownCount} · 异常 ${health.errorCount} · 用尽 ${health.exhaustedCount}。OpenAI 兼容 · ${name(health.selected.openai)}，Anthropic · ${name(health.selected.anthropic)}`,
        5500,
      );
    } catch (e) {
      toast.error(String(e));
    }
  }

  return (
    <>
      <section className="grid gap-3 grid-cols-[.85fr_1fr_1.35fr]">
        <article className={panel}>
          <div className={line}>
            <CircleGauge size={16} />
            可用账号
          </div>
          <div className="mt-2 flex items-baseline gap-2">
            <strong className="text-3xl text-ink tabular-nums">{ready}</strong>
            <span>/ {list.length} 个</span>
            <Badge variant="outline" className="ml-auto">
              {list.filter((a) => a.status === 'cooldown' || isProviderBlocked(a, now)).length} 冷却
            </Badge>
          </div>
        </article>
        <article className={panel}>
          <div className={line}>
            <Activity size={16} />
            当前主账号
          </div>
          <div className={line + ' mt-3'}>
            <b className="truncate text-ink text-base">{active?.name || '待选择'}</b>
            {active && <Badge variant="accent">{platforms[active.provider]}</Badge>}
          </div>
        </article>
        <article className={panel}>
          <div className={line}>
            <Network size={16} />
            本机网关
            <Badge variant={running ? 'success' : 'default'}>{running ? '运行中' : '已关闭'}</Badge>
            <Button
              size="xs"
              className="ml-auto"
              variant="soft"
              data-testid="ai-gateway"
              disabled={busy}
              onClick={() => (running ? void run('gateway', { enabled: false }) : show('gateway'))}
            >
              {running ? '关闭网关' : '配置并启用'}
            </Button>
          </div>
          <div className={line + ' mt-2'}>
            <code className="text-ink">{url}</code>
            <Button
              size="icon-xs"
              variant="ghost"
              aria-label="复制网关地址"
              onClick={() => void api.copyToClipboard(url).then(() => toast.success('地址已复制')).catch(reportError)}
            >
              <Copy size={13} />
            </Button>
            <Button size="xs" variant="soft" data-testid="ai-self-test" disabled={busy} onClick={() => void selfTest()}>
              网关自检
            </Button>
            <Guide port={v.gatewayPort} running={running} />
          </div>
        </article>
      </section>
      <section
        data-testid="ai-usage"
        className="flex flex-wrap gap-x-6 gap-y-1 items-center rounded-lg border border-hairline bg-subtle px-4 py-3 tabular-nums"
      >
        <strong className="text-ink">今日用量</strong>
        <span>
          请求 <b className="text-ink ml-1">{v.todayRequests ?? 0}</b>
        </span>
        <span>
          自动切换 <b className="text-ink ml-1">{v.todayFailovers ?? 0}</b>
        </span>
        <span>
          Token <b className="text-ink ml-1">{(v.todayTokens ?? 0).toLocaleString()}</b>
        </span>
        <span className="ml-auto text-xs">按本机自然日统计 · 仅计入上游报告的用量</span>
      </section>
    </>
  );
}
