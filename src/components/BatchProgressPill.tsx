import React, { useLayoutEffect, useState } from 'react';
import { Button, Tooltip } from 'antd';
import { AlertTriangle, CheckCircle2, Loader2, Square, X, XCircle } from 'lucide-react';
import { useAppStore } from '../store/useAppStore';
import { useBatchTaskStore } from '../store/useBatchTaskStore';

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
      const bulkEl = document.querySelector<HTMLElement>('.luma-bulk-bar');
      if (!bulkEl) {
        setLiftedBottom(null);
        return;
      }
      const rect = bulkEl.getBoundingClientRect();
      if (rect.height <= 0) {
        setLiftedBottom(null);
        return;
      }
      const nextBottom = Math.max(120, Math.ceil(window.innerHeight - rect.top) + 12);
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

  const barColor =
    outcome === 'running'
      ? 'var(--luma-accent)'
      : outcome === 'success'
        ? '#16a34a'
        : outcome === 'partial'
          ? '#d97706'
          : '#e11d48';

  return (
    <div
      className={`luma-batch-progress-pill outcome-${outcome}`}
      data-testid="batch-progress-pill"
      data-batch-status={task.status}
      data-batch-outcome={outcome}
      data-batch-percent={pct}
      data-batch-paused={hoverPaused ? '1' : '0'}
      data-batch-lifted={liftedBottom !== null ? '1' : '0'}
      style={liftedBottom !== null ? { bottom: liftedBottom } : undefined}
      role="status"
      aria-live="polite"
      onMouseEnter={pauseAutoClear}
      onMouseLeave={resumeAutoClear}
    >
      <div className="luma-batch-progress-head">
        <div style={{ display: 'flex', alignItems: 'center', gap: 7, minWidth: 0 }}>
          {outcome === 'running' ? (
            <Loader2 size={14} className="luma-spin" color="var(--luma-accent)" />
          ) : outcome === 'success' ? (
            <CheckCircle2 size={14} color="#16a34a" style={{ flexShrink: 0 }} />
          ) : outcome === 'partial' ? (
            <AlertTriangle size={14} color="#d97706" style={{ flexShrink: 0 }} />
          ) : (
            <XCircle size={14} color="#e11d48" style={{ flexShrink: 0 }} />
          )}
          <span
            style={{
              fontWeight: 600,
              fontSize: 12.5,
              color: 'var(--luma-text-primary)',
              overflow: 'hidden',
              textOverflow: 'ellipsis',
              whiteSpace: 'nowrap',
            }}
          >
            {task.title}
          </span>
        </div>

        <div style={{ display: 'flex', alignItems: 'center', gap: 4, flexShrink: 0 }}>
          <span
            className="tabular-nums"
            data-testid="batch-progress-counter"
            style={{ fontSize: 12, fontWeight: 600, color: 'var(--luma-text-secondary)' }}
          >
            {task.done} / {task.total}
          </span>
          {isRunning && task.cancellable && (
            <Tooltip title="取消剩余任务">
              <Button
                type="text"
                size="small"
                danger
                data-testid="batch-pill-cancel-btn"
                icon={<Square size={11} />}
                style={{ width: 22, height: 22, padding: 0 }}
                onClick={cancelActiveTask}
              />
            </Tooltip>
          )}
          <Tooltip title="隐藏进度条">
            <Button
              type="text"
              size="small"
              data-testid="batch-pill-hide-btn"
              icon={<X size={13} />}
              style={{ width: 22, height: 22, padding: 0 }}
              onClick={hideTask}
            />
          </Tooltip>
        </div>
      </div>

      <div className="luma-batch-track" role="progressbar" aria-valuenow={pct} aria-valuemin={0} aria-valuemax={100}>
        <div
          className={`luma-batch-fill${isRunning ? ' running' : ''}`}
          data-testid="batch-progress-bar-fill"
          style={{ width: `${pct}%`, background: barColor }}
        />
      </div>

      <div className="luma-batch-progress-foot tabular-nums">
        <span>
          成功 <strong style={{ color: 'var(--luma-success)' }}>{task.ok}</strong>
          {task.failed > 0 && (
            <>
              {' · '}失败 <strong style={{ color: 'var(--luma-danger)' }}>{task.failed}</strong>
            </>
          )}
        </span>
        {task.detail && (
          <span
            style={{
              color: 'var(--luma-text-muted)',
              overflow: 'hidden',
              textOverflow: 'ellipsis',
              whiteSpace: 'nowrap',
              maxWidth: 165,
            }}
          >
            {task.detail}
          </span>
        )}
      </div>
    </div>
  );
};
