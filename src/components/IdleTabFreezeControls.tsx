import { useState } from 'react';
import { useAppStore } from '../store/useAppStore';
import { Input, Switch } from './ui';

export function IdleTabFreezeControls({ scope }: { scope: 'settings' | 'memory' }) {
  const compact = scope === 'memory';
  const enabled = useAppStore((s) => s.bootstrap?.prefs.autoFreezeIdleTabs ?? false);
  const minutes = useAppStore((s) => s.bootstrap?.prefs.autoFreezeIdleMins ?? 10);
  const save = useAppStore((s) => s.savePreferences);
  const [draft, setDraft] = useState<string | null>(null);
  const id = `${scope}-auto-freeze`;

  return (
    <div className="flex flex-wrap items-center justify-between gap-2">
      <div>
        <label
          htmlFor={id}
          className={compact ? 'text-[11.5px] font-medium text-ink' : 'text-[13px] font-medium text-ink'}
        >
          自动冻结闲置后台标签
        </label>
        {!compact && (
          <div className="text-[11.5px] text-ink-muted mt-0.5">
            仅适用于 Chromium。保留当前标签，跳过人工接管的窗口。可设为 1–120 分钟。
          </div>
        )}
      </div>
      <div className="flex items-center gap-2">
        <label className="flex items-center gap-1 text-[11.5px] text-ink-secondary">
          <Input
            size="sm"
            type="number"
            min={1}
            max={120}
            step={1}
            style={{ width: 72 }}
            disabled={!enabled}
            aria-label="后台标签闲置分钟数"
            data-testid={`${id}-mins`}
            value={draft ?? String(minutes)}
            onChange={(event) => setDraft(event.currentTarget.value)}
            onKeyDown={(event) => {
              if (event.key === 'Enter') event.currentTarget.blur();
            }}
            onBlur={(event) => {
              const value = event.currentTarget.valueAsNumber;
              setDraft(null);
              if (draft === null || !Number.isFinite(value)) return;
              const next = Math.max(1, Math.min(120, Math.trunc(value)));
              if (next !== minutes) void save({ autoFreezeIdleMins: next });
            }}
          />
          分钟
        </label>
        <Switch
          id={id}
          size={compact ? 'sm' : 'md'}
          checked={enabled}
          aria-label="自动冻结闲置后台标签"
          data-testid={`${id}-switch`}
          onCheckedChange={(checked) => void save({ autoFreezeIdleTabs: checked })}
        />
      </div>
    </div>
  );
}
