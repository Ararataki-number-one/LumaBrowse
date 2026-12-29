import { Suspense, lazy, memo, useState } from 'react';
import { Activity } from 'lucide-react';
import { cn } from '../../lib/cn';
import { useTelemetryStore } from '../../store/useTelemetryStore';
import { formatBytes } from '../../theme/tokens';
import { Popover } from '../ui';

const MemoryMonitorPopover = lazy(() =>
  import('../MemoryMonitorPopover').then((m) => ({ default: m.MemoryMonitorPopover }))
);

export const TopbarMemoryPill = memo(({ runningCount }: { runningCount: number }) => {
  const [open, setOpen] = useState(false);
  const totalBytes = useTelemetryStore((s) =>
    runningCount > 0
      ? (s.memorySnapshot?.totalBrowsersPrivateWorkingSetBytes ||
          s.memorySnapshot?.totalBrowsersWorkingSetBytes ||
          s.memorySnapshot?.totalBrowsersPrivateBytes ||
          0)
      : (s.memorySnapshot?.managerPrivateWorkingSetBytes ||
          s.memorySnapshot?.managerWorkingSetBytes ||
          s.memorySnapshot?.managerPrivateBytes ||
          0)
  );
  const sysPct = useTelemetryStore((s) => s.memorySnapshot?.systemUsedPercent ?? 0);
  const label =
    totalBytes > 0
      ? runningCount > 0
        ? `内存 ${formatBytes(totalBytes)}`
        : `主控 ${formatBytes(totalBytes)}`
      : '内存监控';

  return (
    <Popover
      open={open}
      onOpenChange={setOpen}
      align="end"
      side="bottom"
      className="p-0 overflow-hidden"
      trigger={
        <button
          type="button"
          data-testid="topbar-memory-pill"
          aria-label="实时浏览器内存监控"
          className={cn(
            'inline-flex h-7 items-center gap-1.5 rounded-full border px-2.5 text-[11.5px] font-semibold transition-all cursor-pointer tabular-nums',
            sysPct >= 85
              ? 'bg-danger-soft border-danger/30 text-danger'
              : runningCount > 0
                ? 'bg-accent-soft border-accent/25 text-accent hover:brightness-95'
                : 'bg-canvas/85 border-hairline text-ink-secondary hover:border-strong hover:text-ink'
          )}
        >
          <Activity size={12.5} className="shrink-0" />
          <span>{label}</span>
        </button>
      }
      content={
        <Suspense fallback={null}>
          <MemoryMonitorPopover onDismiss={() => setOpen(false)} />
        </Suspense>
      }
    />
  );
});
