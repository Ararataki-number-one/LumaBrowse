import React, { useLayoutEffect, useState } from 'react';
import { AlertTriangle, CheckCircle2, Loader2, Square, X, XCircle } from 'lucide-react';
import { useAppStore } from '../store/useAppStore';
import { useBatchTaskStore } from '../store/useBatchTaskStore';
import { cn } from '../lib/cn';
import { Tooltip } from './ui';

export const BatchProgressPill: React.FC = () => {
  const task = useBatchTaskStore((s) => s.task);
  const hoverPaused = useBatchTaskStore((s) => s.hoverPaused);
  const bulkBarCount = useBatchTaskStore((s) => s.bulkBarCount);
  const cancelActiveTask = useBatchTaskStore((s) => s.cancelActiveTask);
  const pauseAutoClear = useBatchTaskStore((s) => s.pauseAutoClear);
  const resumeAutoClear = useBatchTaskStore((s) => s.resumeAutoClear);
  const hideTask = useBatchTaskStore((s) => s.hideTask);
  const winSelCount = useAppStore((s) =>
    s.page === 'windows' ? s.selectedProfileIds.length : 0
  );
  const hasBulkBar = winSelCount > 0 || bulkBarCount > 0;
  const [liftedBottom, setLiftedBottom] = useState<number | null>(null);

  useLayoutEffect(() => {
    if (!task || task.hidden || !hasBulkBar) {
      setLiftedBottom(null);
      return;
    }
    const measure = () => {
      const bulkEl = document.querySelector<HTMLElement>(
        '[data-testid="bulk-action-bar"], .luma-bulk-bar'
      );
      if (!bulkEl) {
        setLiftedBottom(null);
        return;
      }
      const rect = bulkEl.getBoundingClientRect();
      if (rect.height <= 0) {
        setLiftedBottom(null);
        return;
      }
      const nextBottom = Math.max(96, Math.ceil(window.innerHeight - rect.top) + 12);
      setLiftedBottom(nextBottom);
    };
    measure();
    const raf = window.requestAnimationFrame(measure);
    window.addEventListener('resize', measure);
    return () => {
      window.cancelAnimationFrame(raf);
      window.removeEventListener('resize', measure);
    };
  }, [hasBulkBar, task, winSelCount, bulkBarCount]);

  if (!task || task.hidden) return null;

  const isRunning = task.status === 'running';
  const pct = !isRunning
    ? 100
    : Math.min(100, Math.round((task.done / Math.max(1, task.total)) * 100));

  const outcome: 'running' | 'success' | 'partial' | 'error' = isRunning
    ? 'running'
    : task.failed === 0 && task.status === 'done'
      ? 'success'
      : task.ok > 0
        ? 'partial'
        : 'error';

  const barBg =
    outcome === 'running'
      ? 'bg-accent'
      : outcome === 'success'
        ? 'bg-success'
        : outcome === 'partial'
          ? 'bg-warning'
          : 'bg-danger';

  return (
    <div
      data-testid="batch-progress-pill"
      data-batch-status={task.status}
      data-batch-outcome={outcome}
      data-batch-percent={pct}
      data-batch-paused={hoverPaused ? '1' : '0'}
      data-batch-lifted={liftedBottom !== null ? '1' : '0'}
      style={{ bottom: liftedBottom !== null ? liftedBottom : 68 }}
      role="status"
      aria-live="polite"
      onMouseEnter={pauseAutoClear}
      onMouseLeave={resumeAutoClear}
      className={cn(
        'luma-glass-dock fixed right-5 z-[1100] w-[312px] max-w-[calc(100vw-32px)]',
        'rounded-[12px] border border-strong px-3.5 py-2.5 text-ink',
        'transition-[bottom,transform,opacity] duration-200 ease-[var(--luma-ease)]'
      )}
    >
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-2 min-w-0">
          {outcome === 'running' ? (
            <Loader2 className="h-3.5 w-3.5 animate-spin text-accent shrink-0" />
          ) : outcome === 'success' ? (
            <CheckCircle2 className="h-3.5 w-3.5 text-success shrink-0" />
          ) : outcome === 'partial' ? (
            <AlertTriangle className="h-3.5 w-3.5 text-warning shrink-0" />
          ) : (
            <XCircle className="h-3.5 w-3.5 text-danger shrink-0" />
          )}
          <span className="truncate text-[12.5px] font-semibold text-ink">{task.title}</span>
        </div>

        <div className="flex items-center gap-1 shrink-0">
          <span
            className="tabular-nums text-[11.5px] font-semibold text-ink-secondary"
            data-testid="batch-progress-counter"
          >
            {task.done} / {task.total}
          </span>
          {isRunning && task.cancellable && (
            <Tooltip content="取消剩余任务">
              <button
                type="button"
                aria-label="取消剩余任务"
                data-testid="batch-pill-cancel-btn"
                onClick={cancelActiveTask}
                className="inline-flex h-5 w-5 items-center justify-center rounded-[5px] text-danger hover:bg-danger-soft cursor-pointer"
              >
                <Square className="h-2.5 w-2.5 fill-current" />
              </button>
            </Tooltip>
          )}
          <Tooltip content="隐藏进度条">
            <button
              type="button"
              aria-label="隐藏进度条"
              data-testid="batch-pill-hide-btn"
              onClick={hideTask}
              className="inline-flex h-5 w-5 items-center justify-center rounded-[5px] text-ink-muted hover:bg-hover hover:text-ink cursor-pointer"
            >
              <X className="h-3 w-3" />
            </button>
          </Tooltip>
        </div>
      </div>

      <div
        className="mt-2 h-1.5 w-full overflow-hidden rounded-full bg-subtle"
        role="progressbar"
        aria-valuenow={pct}
        aria-valuemin={0}
        aria-valuemax={100}
      >
        <div
          data-testid="batch-progress-bar-fill"
          style={{ width: `${pct}%` }}
          className={cn(
            'h-full rounded-full transition-[width] duration-200 ease-[var(--luma-ease)]',
            barBg
          )}
        />
      </div>

      <div className="mt-1.5 flex items-center justify-between gap-2 text-[11.5px] text-ink-secondary tabular-nums">
        <span>
          成功 <strong className="text-success font-semibold">{task.ok}</strong>
          {task.failed > 0 && (
            <>
              {' · '}失败 <strong className="text-danger font-semibold">{task.failed}</strong>
            </>
          )}
        </span>
        {task.detail && !/^可用\s*\d+\s*\/\s*异常\s*\d+$/.test(task.detail.trim()) && (
          <span className="truncate max-w-[165px] text-ink-muted">{task.detail}</span>
        )}
      </div>
    </div>
  );
};
