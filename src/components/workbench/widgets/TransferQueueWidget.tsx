import { reportError } from '../../../runtime/actions';
import React from 'react';
import { Cloud, Film, FolderOpen, RefreshCw, Smartphone, X } from 'lucide-react';
import { cn } from '../../../lib/cn';
import { useWorkbenchStore } from '../../../store/useWorkbenchStore';
import type { CanvasWidgetItem } from '../../../types/workbenchCanvas';
import { formatBytes, formatDisplayPath } from '../../../utils/pathDisplay';
import { Badge } from '../../ui';
import { getTransferCategory } from '../TransferQueuePanel';

export const TransferQueueWidget: React.FC<{ widget: CanvasWidgetItem }> = ({ widget }) => {
  const overview = useWorkbenchStore((s) => s.overview);
  const cancelTransfer = useWorkbenchStore((s) => s.cancelTransfer);
  const retryTransfer = useWorkbenchStore((s) => s.retryTransfer);
  const openTransferLocation = useWorkbenchStore((s) => s.openTransferLocation);

  const transfers = overview?.transfers ?? [];
  const limit = widget.size === 'XL' || widget.size === 'L' ? 5 : 2;
  const visible = transfers.slice(0, limit);
  const activeCount = transfers.filter(
    (t) => t.status === 'running' || t.status === 'queued'
  ).length;

  return (
    <div className="flex flex-1 min-h-0 flex-col justify-between gap-2">
      {visible.length === 0 ? (
        <div className="flex flex-1 items-center justify-between gap-3 rounded-[9px] border border-dashed border-hairline bg-subtle/35 px-3 py-2.5">
          <div className="min-w-0">
            <div className="text-[12.5px] font-medium text-ink">传输队列空闲</div>
            <div className="text-[11px] text-ink-muted mt-0.5 truncate">
              在上方视频或网盘模块发起下载，进度与历史将实时汇总于此
            </div>
          </div>
          <Badge variant="default" className="shrink-0 font-mono">
            {formatDisplayPath(overview?.downloadDir)}
          </Badge>
        </div>
      ) : (
        <div className="flex flex-col gap-1.5 overflow-y-auto">
          {visible.map((rec) => {
            const category = getTransferCategory(rec);
            const isRunning = rec.status === 'running' || rec.status === 'queued';
            const isDone = rec.status === 'completed';
            const pct = isDone ? 100 : Math.max(0, Math.min(100, rec.percent || 0));
            return (
              <div
                key={rec.id}
                className="rounded-[8px] border border-hairline bg-subtle/45 px-2.5 py-1.5 flex flex-col gap-1"
              >
                <div className="flex items-center justify-between gap-2">
                  <div className="flex items-center gap-1.5 min-w-0 flex-1">
                    {category === 'airdrop' ? (
                      <Smartphone className="h-3.5 w-3.5 text-accent shrink-0" />
                    ) : category === 'cloud' ? (
                      <Cloud className="h-3.5 w-3.5 text-success shrink-0" />
                    ) : (
                      <Film className="h-3.5 w-3.5 text-accent shrink-0" />
                    )}
                    <span className="truncate text-[12px] font-medium text-ink">
                      {rec.title || rec.fileName}
                    </span>
                  </div>
                  <div className="flex items-center gap-1 shrink-0 tabular-nums text-[11px] text-ink-muted">
                    <span>
                      {isRunning
                        ? rec.speedText || `${pct.toFixed(0)}%`
                        : isDone
                          ? formatBytes(rec.downloadedBytes)
                          : rec.status === 'failed'
                            ? '失败'
                            : '已取消'}
                    </span>
                    {isRunning && (
                      <button
                        type="button"
                        aria-label="取消下载"
                        onClick={() => void cancelTransfer(rec.id).catch(reportError)}
                        className="inline-flex h-5 w-5 items-center justify-center rounded text-ink-muted hover:bg-danger-soft hover:text-danger cursor-pointer"
                      >
                        <X className="h-3 w-3" />
                      </button>
                    )}
                    {isDone && (
                      <button
                        type="button"
                        aria-label="打开所在文件夹"
                        onClick={() => void openTransferLocation(rec.id).catch(reportError)}
                        className="inline-flex h-5 w-5 items-center justify-center rounded text-ink-muted hover:bg-hover hover:text-ink cursor-pointer"
                      >
                        <FolderOpen className="h-3 w-3" />
                      </button>
                    )}
                    {(rec.status === 'failed' || rec.status === 'cancelled') && (
                      <button
                        type="button"
                        aria-label="重试下载"
                        onClick={() => void retryTransfer(rec.id).catch(reportError)}
                        className="inline-flex h-5 w-5 items-center justify-center rounded text-ink-muted hover:bg-hover hover:text-ink cursor-pointer"
                      >
                        <RefreshCw className="h-3 w-3" />
                      </button>
                    )}
                  </div>
                </div>
                <div className="h-1 w-full overflow-hidden rounded-full bg-canvas">
                  <div
                    className={cn(
                      'h-full rounded-full transition-[width] duration-200',
                      isDone ? 'bg-success' : rec.status === 'failed' ? 'bg-danger' : 'bg-accent'
                    )}
                    style={{ width: `${Math.max(pct, isRunning ? 4 : 0)}%` }}
                  />
                </div>
              </div>
            );
          })}
        </div>
      )}

      <div className="flex items-center justify-between text-[11px] text-ink-muted pt-0.5 tabular-nums">
        <span>
          共 {transfers.length} 条任务{activeCount > 0 ? ` · ${activeCount} 进行中` : ' · 已同步'}
        </span>
        <span className="font-mono truncate max-w-[180px]">
          {formatDisplayPath(overview?.downloadDir)}
        </span>
      </div>
    </div>
  );
};
