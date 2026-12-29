import type { Dispatch, SetStateAction } from 'react';
import type { ProfileView, RunningSessionView } from '../../api/types';
import { Button, Checkbox } from '../../components/ui';
import { cn } from '../../lib/cn';
import { formatProfileCode } from '../../theme/tokens';

interface TargetSelectorProps {
  profiles: ProfileView[];
  controllableRunning: RunningSessionView[];
  selectedIds: number[];
  setSelectedIds: Dispatch<SetStateAction<number[]>>;
}

export function TargetSelector({
  profiles,
  controllableRunning,
  selectedIds,
  setSelectedIds,
}: TargetSelectorProps) {
  const toggleSelect = (id: number) => {
    setSelectedIds((prev) => (prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id]));
  };

  return (
    <section className="rounded-[12px] border border-hairline bg-canvas p-3.5 flex flex-col gap-2">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="text-[12.5px] font-semibold text-ink">
          目标控制窗口（已选 {selectedIds.length} / {controllableRunning.length} 个运行窗）
        </span>
        <div className="flex items-center gap-2">
          <Button
            size="xs"
            variant="outline"
            onClick={() => setSelectedIds(controllableRunning.map((r) => r.profileId))}
          >
            全选运行窗
          </Button>
          <Button size="xs" variant="ghost" onClick={() => setSelectedIds([])}>
            清空
          </Button>
        </div>
      </div>
      {controllableRunning.length === 0 ? (
        <div className="text-[12px] text-ink-muted">
          暂无支持 CDP / WebDriver 群控的运行窗口，请先启动至少 1 个 Chromium 或 Servo 窗口。
        </div>
      ) : (
        <div className="flex flex-wrap gap-2">
          {controllableRunning.map((sess) => {
            const prof = profiles.find((p) => p.id === sess.profileId);
            const checked = selectedIds.includes(sess.profileId);
            return (
              <label
                key={sess.profileId}
                className={cn(
                  'inline-flex items-center gap-1.5 rounded-[8px] border px-2.5 py-1.5 text-[12px] cursor-pointer',
                  checked
                    ? 'border-accent bg-accent-soft/60 text-ink font-medium'
                    : 'border-hairline bg-subtle/60 text-ink-secondary'
                )}
              >
                <Checkbox
                  checked={checked}
                  onCheckedChange={() => toggleSelect(sess.profileId)}
                />
                <span className="tabular-nums text-accent">
                  {formatProfileCode(sess.profileId)}
                </span>
                <span>{prof?.config.name ?? `#${sess.profileId}`}</span>
              </label>
            );
          })}
        </div>
      )}
    </section>
  );
}
