import React, { useMemo } from 'react';
import { Play } from 'lucide-react';
import { api } from '../../../api/client';
import { cn } from '../../../lib/cn';
import { useAppStore } from '../../../store/useAppStore';
import { formatProfileCode } from '../../../theme/tokens';
import type { CanvasWidgetItem } from '../../../types/workbenchCanvas';
import { toast } from '../../ui';

export const ProfileLauncherWidget: React.FC<{ widget: CanvasWidgetItem }> = () => {
  const profiles = useAppStore((s) => s.bootstrap?.profiles ?? []);
  const running = useAppStore((s) => s.bootstrap?.running ?? []);
  const setSpace = useAppStore((s) => s.setSpace);

  const runningSet = useMemo(() => new Set(running.map((r) => r.profileId)), [running]);
  const topProfiles = useMemo(
    () =>
      profiles
        .filter((p) => p.trashed === 0 && !p.archived)
        .sort((a, b) => Number(b.favorite) - Number(a.favorite) || b.lastUsed - a.lastUsed)
        .slice(0, 4),
    [profiles]
  );

  const handleLaunch = async (id: number, name: string) => {
    try {
      if (runningSet.has(id)) {
        await api.focusProfile(id);
        toast.success(`已定位运行窗口「${name}」`);
      } else {
        await api.openProfile(id);
        toast.success(`正在启动隔离环境「${name}」`);
      }
    } catch (e) {
      toast.error(String(e));
    }
  };

  return (
    <div className="flex flex-1 min-h-0 flex-col justify-between gap-2">
      <div className="grid grid-cols-2 gap-1.5">
        {topProfiles.map((p) => {
          const isRunning = runningSet.has(p.id);
          return (
            <button
              key={p.id}
              type="button"
              onClick={() => void handleLaunch(p.id, p.config.name)}
              className="flex items-center justify-between gap-2 rounded-[8px] border border-hairline bg-subtle/55 px-2.5 py-2 text-left hover:border-strong hover:bg-subtle transition-colors cursor-pointer"
            >
              <div className="min-w-0">
                <div className="truncate text-[12px] font-medium text-ink">{p.config.name}</div>
                <div className="text-[10.5px] text-ink-muted tabular-nums">
                  {formatProfileCode(p.id)} · {isRunning ? '运行中' : '就绪'}
                </div>
              </div>
              <Play
                className={cn(
                  'h-3.5 w-3.5 shrink-0',
                  isRunning ? 'text-success fill-success' : 'text-accent'
                )}
              />
            </button>
          );
        })}
      </div>
      <div className="flex items-center justify-between text-[11px] text-ink-muted">
        <span>可选桥接 · 不用时可在编辑态移除</span>
        <button
          type="button"
          onClick={() => setSpace('browser')}
          className="text-accent hover:underline cursor-pointer font-medium"
        >
          进入浏览器空间 →
        </button>
      </div>
    </div>
  );
};
