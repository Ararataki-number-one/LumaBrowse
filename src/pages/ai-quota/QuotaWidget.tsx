import { Badge, Button } from '../../components/ui';
import { useAppStore } from '../../store/useAppStore';
import { line } from './display';
import { Meter } from './Meter';
import { useRadar } from './useRadar';

export function QuotaWidget() {
  const { v, active, list, ready, busy, run, now, retry } = useRadar();
  const go = useAppStore((s) => s.setPage);
  return (
    <div
      data-testid="widget-ai-quota"
      className="flex flex-col gap-2 flex-1 min-h-0 overflow-auto text-xs"
    >
      <div className={line}>
        <Badge variant="accent">
          {ready} / {list.length} 可用
        </Badge>
        {!v && retry ? (
          <Button size="xs" onClick={() => void retry()}>重新读取账号池</Button>
        ) : (
          <span className="font-medium truncate">{active?.name || '尚未添加账号'}</span>
        )}
      </div>
      {active && <Meter account={active} now={now} />}
      <div className={line + ' mt-auto'}>
        <Button size="xs" variant="soft" onClick={() => go('ai-quota')}>
          管理账号
        </Button>
        <Button size="xs" disabled={busy || !ready} onClick={() => void run('next_ready')}>
          下一可用账号
        </Button>
      </div>
    </div>
  );
}
