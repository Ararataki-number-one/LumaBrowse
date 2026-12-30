import { useState } from 'react';
import { ArrowRightLeft, KeyRound, Plus, Radar, RefreshCw } from 'lucide-react';
import type { RadarAccount as Account } from '../api/types';
import { Button } from '../components/ui';
import { AccountCard } from './ai-quota/AccountCard';
import { AccountEditorModal } from './ai-quota/AccountEditorModal';
import { line, panel } from './ai-quota/display';
import { OverviewCards } from './ai-quota/OverviewCards';
import { StrategyPanel } from './ai-quota/StrategyPanel';
import { useRadar } from './ai-quota/useRadar';

export type { RadarView } from '../api/types';
export { QuotaWidget } from './ai-quota/QuotaWidget';

export function AiQuotaPage() {
  const { v, run, list, active, busy, ready, now, retry } = useRadar();
  const [editing, edit] = useState('');
  const [selected, pick] = useState<Account>();

  function show(action: string, target?: Account) {
    pick(target);
    edit(action);
    document.getElementById('quota-root')?.scrollTo(0, 0);
  }

  if (!v) return (
    <div className="p-6">
      {retry ? <Button size="sm" onClick={() => void retry()}>读取账号池失败，点击重试</Button> : '读取本机账号池…'}
    </div>
  );
  return (
    <div
      id="quota-root"
      data-testid="ai-quota-page"
      className="p5-readable flex-1 min-h-0 overflow-y-auto px-5 py-5 text-ink-secondary text-[12.5px]"
    >
      <div className="mx-auto max-w-[1120px] space-y-4">
        <header className={line}>
          <Radar className="size-9 rounded-xl bg-accent-soft text-accent p-2" />
          <div>
            <h1 className="text-lg text-ink font-semibold">AI 额度雷达</h1>
            <p>本机账号池 · 配对手机只接收脱敏状态</p>
          </div>
          <Button
            className="ml-auto"
            loading={busy}
            disabled={!list.length}
            data-testid="ai-refresh"
            onClick={() => void run('refresh_all')}
          >
            <RefreshCw size={14} />
            检测全部
          </Button>
          <Button variant="primary" data-testid="ai-add" onClick={() => show('add')}>
            <Plus size={15} />
            添加账号
          </Button>
        </header>

        <OverviewCards
          v={v}
          list={list}
          active={active}
          busy={busy}
          ready={ready}
          now={now}
          run={run}
          show={show}
        />
        <AccountEditorModal
          key={editing + ':' + (selected?.id ?? '')}
          v={v}
          list={list}
          editing={editing}
          edit={edit}
          selected={selected}
          busy={busy}
          run={run}
        />

        <section className="space-y-3">
          <div className={line}>
            <h2 className="text-sm font-semibold text-ink">账号池</h2>
            <span>按优先级排列</span>
            <Button
              size="sm"
              className="ml-auto"
              disabled={busy || !ready}
              onClick={() => void run('next_ready')}
            >
              <ArrowRightLeft size={14} />
              下一可用账号
            </Button>
          </div>
          {!list.length && (
            <article className={panel + ' py-10 text-center'}>
              <KeyRound className="mx-auto mb-3 text-accent" />
              <h3 className="text-ink text-base font-semibold">添加第一个账号</h3>
              <p className="my-2">接入公开 API 检测可用性，或绑定本机隔离环境并设置手动冷却计时。</p>
            </article>
          )}
          <div className="grid grid-cols-1 lg:grid-cols-2 gap-3">
            {[...list]
              .sort((a, b) => a.priority - b.priority)
              .map((a) => (
                <AccountCard
                  key={a.id}
                  account={a}
                  active={active}
                  busy={busy}
                  now={now}
                  run={run}
                  show={show}
                />
              ))}
          </div>
        </section>

        <StrategyPanel v={v} run={run} busy={busy} />
      </div>
    </div>
  );
}
