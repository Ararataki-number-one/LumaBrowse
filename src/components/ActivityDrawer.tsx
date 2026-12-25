import React, { useMemo, useState } from 'react';
import { Bell, Copy, Download, Trash2 } from 'lucide-react';
import { api, isTauriRuntime } from '../api/client';
import { useAppStore } from '../store/useAppStore';
import { formatTimestamp } from '../theme/tokens';
import { cn } from '../lib/cn';
import { LumaEmptyState } from './LumaEmptyState';
import { Badge, Button, Sheet, Tooltip, toast } from './ui';

type LevelFilter = 'all' | 'success' | 'warn' | 'error';

const LEVEL_META: Record<
  string,
  { variant: 'accent' | 'success' | 'warning' | 'danger'; borderClass: string; label: string }
> = {
  info: { variant: 'accent', borderClass: 'border-l-accent', label: '信息' },
  success: { variant: 'success', borderClass: 'border-l-success', label: '成功' },
  warn: { variant: 'warning', borderClass: 'border-l-warning', label: '警告' },
  error: { variant: 'danger', borderClass: 'border-l-danger', label: '错误' },
};

export const ActivityDrawer: React.FC = () => {
  const bootstrap = useAppStore((s) => s.bootstrap);
  const activityDrawerOpen = useAppStore((s) => s.activityDrawerOpen);
  const setActivityDrawerOpen = useAppStore((s) => s.setActivityDrawerOpen);
  const refreshState = useAppStore((s) => s.refreshState);
  const [levelFilter, setLevelFilter] = useState<LevelFilter>('all');
  const activities = bootstrap?.activities ?? [];

  const counts = useMemo(
    () => ({
      all: activities.length,
      success: activities.filter((a) => a.level === 'success').length,
      warn: activities.filter((a) => a.level === 'warn').length,
      error: activities.filter((a) => a.level === 'error').length,
    }),
    [activities]
  );

  const filtered = useMemo(() => {
    if (levelFilter === 'all') return activities;
    return activities.filter((a) => a.level === levelFilter);
  }, [activities, levelFilter]);

  const handleClear = async () => {
    try {
      await api.clearActivities();
      await refreshState();
      toast.success('已清空操作日志');
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleCopyDetail = async (text: string) => {
    try {
      if (isTauriRuntime()) {
        await api.copyToClipboard(text);
      } else if (navigator.clipboard) {
        await navigator.clipboard.writeText(text);
      }
      toast.success('已复制日志详情');
    } catch (e) {
      toast.error(String(e));
    }
  };

  const handleExportLogs = async (format: 'json' | 'csv') => {
    try {
      if (isTauriRuntime()) {
        const { save } = await import('@tauri-apps/plugin-dialog');
        const dest = await save({
          title: `导出脱敏操作日志 (${format.toUpperCase()})`,
          defaultPath: `lumabrowse-activity-logs.${format}`,
          filters: [{ name: format.toUpperCase(), extensions: [format] }],
        });
        if (!dest) return;
        await api.exportActivityLogs(format, dest);
        toast.success(`已导出脱敏 ${format.toUpperCase()} 日志`);
      } else {
        const content = await api.exportActivityLogs(format);
        if (navigator.clipboard && content) {
          await navigator.clipboard.writeText(content);
        }
        toast.success(`已复制脱敏 ${format.toUpperCase()} 日志`);
      }
    } catch (e) {
      toast.error(String(e));
    }
  };

  const filterPills: Array<{ key: LevelFilter; label: string; count: number }> = [
    { key: 'all', label: '全部', count: counts.all },
    { key: 'success', label: '成功', count: counts.success },
    { key: 'warn', label: '警告', count: counts.warn },
    { key: 'error', label: '错误', count: counts.error },
  ];

  return (
    <Sheet
      open={activityDrawerOpen}
      onOpenChange={setActivityDrawerOpen}
      width={460}
      title="操作日志与运行通知"
      data-testid="activity-drawer"
      headerExtra={
        <div className="flex items-center gap-1">
          <Tooltip content="导出脱敏 JSON 操作日志">
            <Button
              variant="outline"
              size="xs"
              data-testid="activity-export-json-btn"
              disabled={activities.length === 0}
              onClick={() => void handleExportLogs('json')}
            >
              <Download className="h-3 w-3" />
              <span>JSON</span>
            </Button>
          </Tooltip>
          <Tooltip content="导出脱敏 CSV 操作日志">
            <Button
              variant="outline"
              size="xs"
              data-testid="activity-export-csv-btn"
              disabled={activities.length === 0}
              onClick={() => void handleExportLogs('csv')}
            >
              <Download className="h-3 w-3" />
              <span>CSV</span>
            </Button>
          </Tooltip>
          <Button
            variant="ghost"
            size="xs"
            data-testid="activity-clear-btn"
            disabled={activities.length === 0}
            onClick={() => void handleClear()}
          >
            <Trash2 className="h-3 w-3" />
            <span>清空</span>
          </Button>
        </div>
      }
      bodyClassName="flex flex-col gap-3"
    >
      <div
        data-testid="activity-filter-bar"
        className="flex flex-wrap items-center gap-1.5 pb-2.5 border-b border-hairline shrink-0"
      >
        {filterPills.map((p) => {
          const active = levelFilter === p.key;
          return (
            <button
              key={p.key}
              type="button"
              data-testid={`activity-filter-${p.key}`}
              onClick={() => setLevelFilter(p.key)}
              className={cn(
                'inline-flex items-center gap-1 rounded-[7px] px-2.5 py-1 text-[12px] font-medium tabular-nums border transition-colors cursor-pointer',
                active
                  ? 'bg-accent-soft text-accent border-accent/30'
                  : 'bg-subtle text-ink-secondary border-hairline hover:bg-hover hover:text-ink'
              )}
            >
              <span>{p.label}</span>
              <span className="opacity-75">({p.count})</span>
            </button>
          );
        })}
      </div>

      {filtered.length === 0 ? (
        <LumaEmptyState
          compact
          icon={<Bell className="h-5 w-5" />}
          title={activities.length === 0 ? '暂无运行记录' : '当前级别下暂无日志'}
          description="启动窗口、热切代理或批量操作后的脱敏事件会实时记录在这里。"
        />
      ) : (
        <div data-testid="activity-log-list" className="flex flex-col gap-2 overflow-y-auto">
          {filtered.map((item) => {
            const meta = LEVEL_META[item.level] || LEVEL_META.info;
            const copyPayload = item.detail ? `${item.message}\n${item.detail}` : item.message;
            return (
              <div
                key={item.id}
                data-testid={`activity-item-${item.level}`}
                className={cn(
                  'flex flex-col gap-1 rounded-[9px] bg-subtle border border-hairline border-l-[3px] px-3 py-2.5',
                  meta.borderClass
                )}
              >
                <div className="flex items-center justify-between gap-2">
                  <Badge variant={meta.variant}>{meta.label}</Badge>
                  <div className="inline-flex items-center gap-1.5">
                    <span className="tabular-nums text-[11px] text-ink-muted">
                      {formatTimestamp(item.at)}
                    </span>
                    <Tooltip content="复制详情">
                      <button
                        type="button"
                        aria-label="复制日志详情"
                        data-testid={`activity-copy-${item.id}`}
                        onClick={() => void handleCopyDetail(copyPayload)}
                        className="inline-flex h-5 w-5 items-center justify-center rounded-[5px] text-ink-muted hover:bg-hover hover:text-ink cursor-pointer"
                      >
                        <Copy className="h-3 w-3" />
                      </button>
                    </Tooltip>
                  </div>
                </div>
                <div className="text-[12.5px] font-medium text-ink leading-snug">
                  {item.message}
                </div>
                {item.detail && (
                  <div className="luma-selectable text-[11.5px] text-ink-secondary break-words leading-relaxed">
                    {item.detail}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}
    </Sheet>
  );
};
