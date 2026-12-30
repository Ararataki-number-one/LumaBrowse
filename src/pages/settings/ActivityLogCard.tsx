import { guardAction } from '../../runtime/actions';
import { useState } from 'react';
import { ChevronLeft, ChevronRight, Trash2 } from 'lucide-react';
import { api } from '../../api/client';
import type { ActivityEntry } from '../../api/types';
import { Badge, Button, toast } from '../../components/ui';
import { useAppStore } from '../../store/useAppStore';
import { formatTimestamp } from '../../theme/tokens';

export function ActivityLogCard({ activities }: { activities: ActivityEntry[] }) {
  const refreshState = useAppStore((s) => s.refreshState);
  const [logPage, setLogPage] = useState(1);
  const logPageSize = 8;
  const maxLogPage = Math.max(1, Math.ceil(activities.length / logPageSize));
  const safeLogPage = Math.min(logPage, maxLogPage);
  const pagedLogs = activities.slice((safeLogPage - 1) * logPageSize, safeLogPage * logPageSize);

  return (
    <section className="rounded-[12px] border border-hairline bg-canvas p-4 flex flex-col gap-3">
      <div className="flex items-center justify-between gap-2">
        <h2 className="m-0 text-[14.5px] font-semibold text-ink">
          最近操作与系统日志 ({activities.length})
        </h2>
        <Button
          size="xs"
          variant="outline"
          disabled={activities.length === 0}
          onClick={guardAction(async () => {
            await api.clearActivities();
            await refreshState();
            toast.success('已清空系统日志');
          })}
        >
          <Trash2 className="h-3 w-3" />
          <span>清空日志</span>
        </Button>
      </div>

      <div className="overflow-hidden rounded-[9px] border border-hairline">
        <table className="w-full border-collapse text-left text-[12px]">
          <thead className="bg-subtle border-b border-hairline text-[11.5px] text-ink-secondary">
            <tr>
              <th className="py-2 px-3 font-semibold w-[156px]">时间</th>
              <th className="py-2 px-3 font-semibold w-[82px]">级别</th>
              <th className="py-2 px-3 font-semibold">事件内容</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-hairline">
            {pagedLogs.length === 0 ? (
              <tr>
                <td colSpan={3} className="py-6 text-center text-ink-muted">
                  暂无操作日志
                </td>
              </tr>
            ) : (
              pagedLogs.map((item) => (
                <tr key={item.id} className="hover:bg-subtle/60">
                  <td className="py-2 px-3 tabular-nums text-ink-secondary whitespace-nowrap">
                    {formatTimestamp(item.at)}
                  </td>
                  <td className="py-2 px-3">
                    <Badge
                      variant={
                        item.level === 'error'
                          ? 'danger'
                          : item.level === 'warn'
                            ? 'warning'
                            : item.level === 'success'
                              ? 'success'
                              : 'accent'
                      }
                    >
                      {item.level}
                    </Badge>
                  </td>
                  <td className="py-2 px-3 text-ink break-words">{item.message}</td>
                </tr>
              ))
            )}
          </tbody>
        </table>
      </div>

      {activities.length > logPageSize && (
        <div className="flex items-center justify-end gap-1.5 text-[11.5px] text-ink-secondary tabular-nums">
          <Button
            size="icon-xs"
            variant="outline"
            aria-label="上一页日志"
            disabled={safeLogPage <= 1}
            onClick={() => setLogPage((p) => Math.max(1, p - 1))}
          >
            <ChevronLeft className="h-3.5 w-3.5" />
          </Button>
          <span className="px-1.5">
            {safeLogPage} / {maxLogPage}
          </span>
          <Button
            size="icon-xs"
            variant="outline"
            aria-label="下一页日志"
            disabled={safeLogPage >= maxLogPage}
            onClick={() => setLogPage((p) => Math.min(maxLogPage, p + 1))}
          >
            <ChevronRight className="h-3.5 w-3.5" />
          </Button>
        </div>
      )}
    </section>
  );
}
