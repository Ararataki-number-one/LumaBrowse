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
  const size = useTelemetryStore(({ memorySnapshot: s }) => {
    const bytes = runningCount > 0
      ? s?.totalBrowsersPrivateWorkingSetBytes || s?.totalBrowsersWorkingSetBytes || s?.totalBrowsersPrivateBytes
      : s?.managerPrivateWorkingSetBytes || s?.managerWorkingSetBytes || s?.managerPrivateBytes;
    return bytes ? formatBytes(bytes) : '';
  });
  const highPressure = useTelemetryStore((s) => (s.memorySnapshot?.systemUsedPercent ?? 0) >= 85);
  const label =
    size
      ? runningCount > 0
        ? `内存 ${size}`
        : `主控 ${size}`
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
            highPressure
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
      content={open &&
        <Suspense fallback={null}>
          <MemoryMonitorPopover onDismiss={() => setOpen(false)} />
        </Suspense>
      }
    />
  );
});
