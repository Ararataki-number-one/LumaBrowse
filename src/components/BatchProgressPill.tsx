import React from 'react';
import { Button, Progress, Tooltip } from 'antd';
import { CheckCircle2, Loader2, Square, X, XCircle } from 'lucide-react';
import { useBatchTaskStore } from '../store/useBatchTaskStore';

export const BatchProgressPill: React.FC = () => {
  const task = useBatchTaskStore((s) => s.task);
  const cancelActiveTask = useBatchTaskStore((s) => s.cancelActiveTask);
  const hideTask = useBatchTaskStore((s) => s.hideTask);

  if (!task || task.hidden) return null;

  const pct = Math.min(100, Math.round((task.done / Math.max(1, task.total)) * 100));
  const isRunning = task.status === 'running';
  const isCancelled = task.status === 'cancelled';

  return (
    <div
      className="luma-batch-progress-pill"
      data-testid="batch-progress-pill"
      data-batch-status={task.status}
      role="status"
      aria-live="polite"
    >
      <div className="luma-batch-progress-head">
        <div style={{ display: 'flex', alignItems: 'center', gap: 7, minWidth: 0 }}>
          {isRunning ? (
            <Loader2 size={14} className="luma-spin" color="var(--luma-accent)" />
          ) : isCancelled ? (
            <XCircle size={14} color="var(--luma-warning)" />
          ) : (
            <CheckCircle2 size={14} color="var(--luma-success)" />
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

      <Progress
        percent={pct}
        size="small"
        showInfo={false}
        status={isCancelled ? 'exception' : isRunning ? 'active' : 'success'}
        style={{ marginBlock: 2 }}
      />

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
