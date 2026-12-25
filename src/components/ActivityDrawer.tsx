import React, { useMemo, useState } from 'react';
import { App as AntApp, Button, Drawer, Empty, Space, Tag, Tooltip } from 'antd';
import { Copy, Download, Trash2 } from 'lucide-react';
import { api, isTauriRuntime } from '../api/client';
import { useAppStore } from '../store/useAppStore';
import { formatTimestamp } from '../theme/tokens';

type LevelFilter = 'all' | 'success' | 'warn' | 'error';

const LEVEL_MAP: Record<string, { color: string; accent: string; label: string }> = {
  info: { color: 'blue', accent: '#1684ff', label: '信息' },
  success: { color: 'green', accent: '#16a34a', label: '成功' },
  warn: { color: 'orange', accent: '#d97706', label: '警告' },
  error: { color: 'red', accent: '#e11d48', label: '错误' },
};

export const ActivityDrawer: React.FC = () => {
  const { message } = AntApp.useApp();
  const { bootstrap, activityDrawerOpen, setActivityDrawerOpen, refreshState } = useAppStore();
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
      message.success('已清空操作日志');
    } catch (e) {
      message.error(String(e));
    }
  };

  const handleCopyDetail = async (text: string) => {
    try {
      if (isTauriRuntime()) {
        await api.copyToClipboard(text);
      } else if (navigator.clipboard) {
        await navigator.clipboard.writeText(text);
      }
      message.success('已复制日志详情');
    } catch (e) {
      message.error(String(e));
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
        message.success(`已导出脱敏 ${format.toUpperCase()} 日志`);
      } else {
        const content = await api.exportActivityLogs(format);
        if (navigator.clipboard && content) {
          await navigator.clipboard.writeText(content);
        }
        message.success(`已复制脱敏 ${format.toUpperCase()} 日志`);
      }
    } catch (e) {
      message.error(String(e));
    }
  };

  const filterPills: Array<{ key: LevelFilter; label: string; count: number }> = [
    { key: 'all', label: '全部', count: counts.all },
    { key: 'success', label: '成功', count: counts.success },
    { key: 'warn', label: '警告', count: counts.warn },
    { key: 'error', label: '错误', count: counts.error },
  ];

  return (
    <Drawer
      title="操作日志与运行通知"
      open={activityDrawerOpen}
      onClose={() => setActivityDrawerOpen(false)}
      width={460}
      extra={
        <Space size={4}>
          <Tooltip title="导出脱敏 JSON 操作日志">
            <Button
              size="small"
              data-testid="activity-export-json-btn"
              icon={<Download size={12} />}
              disabled={activities.length === 0}
              onClick={() => void handleExportLogs('json')}
            >
              JSON
            </Button>
          </Tooltip>
          <Tooltip title="导出脱敏 CSV 操作日志">
            <Button
              size="small"
              data-testid="activity-export-csv-btn"
              icon={<Download size={12} />}
              disabled={activities.length === 0}
              onClick={() => void handleExportLogs('csv')}
            >
              CSV
            </Button>
          </Tooltip>
          <Button
            size="small"
            data-testid="activity-clear-btn"
            icon={<Trash2 size={13} />}
            disabled={activities.length === 0}
            onClick={() => void handleClear()}
          >
            清空
          </Button>
        </Space>
      }
      styles={{ body: { padding: '12px 16px', display: 'flex', flexDirection: 'column', gap: 12 } }}
    >
      <div
        data-testid="activity-filter-bar"
        style={{
          display: 'flex',
          alignItems: 'center',
          gap: 6,
          flexWrap: 'wrap',
          paddingBottom: 8,
          borderBottom: '1px solid var(--luma-border)',
          flexShrink: 0,
        }}
      >
        {filterPills.map((p) => {
          const active = levelFilter === p.key;
          return (
            <button
              key={p.key}
              type="button"
              data-testid={`activity-filter-${p.key}`}
              className={`luma-preset-pill tabular-nums${active ? ' active' : ''}`}
              onClick={() => setLevelFilter(p.key)}
            >
              <span>{p.label}</span>
              <span style={{ opacity: 0.78 }}>({p.count})</span>
            </button>
          );
        })}
      </div>

      {filtered.length === 0 ? (
        <Empty
          image={Empty.PRESENTED_IMAGE_SIMPLE}
          description={activities.length === 0 ? '暂无运行记录' : '当前筛选级别下暂无日志'}
        />
      ) : (
        <div
          data-testid="activity-log-list"
          style={{ display: 'flex', flexDirection: 'column', gap: 9, overflowY: 'auto' }}
        >
          {filtered.map((item) => {
            const meta = LEVEL_MAP[item.level] || LEVEL_MAP.info;
            const copyPayload = item.detail ? `${item.message}\n${item.detail}` : item.message;
            return (
              <div
                key={item.id}
                data-testid={`activity-item-${item.level}`}
                className="luma-subtle-box luma-activity-card"
                style={{
                  padding: '10px 12px',
                  display: 'flex',
                  flexDirection: 'column',
                  gap: 4,
                  borderLeft: `3px solid ${meta.accent}`,
                }}
              >
                <div
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    gap: 8,
                  }}
                >
                  <Tag color={meta.color} style={{ margin: 0, fontSize: 11 }}>
                    {meta.label}
                  </Tag>
                  <div style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
                    <span
                      className="tabular-nums"
                      style={{ fontSize: 11.5, color: 'var(--luma-text-muted)' }}
                    >
                      {formatTimestamp(item.at)}
                    </span>
                    <Tooltip title="复制详情">
                      <Button
                        type="text"
                        size="small"
                        aria-label="复制日志详情"
                        data-testid={`activity-copy-${item.id}`}
                        icon={<Copy size={12} />}
                        style={{ width: 22, height: 22, padding: 0 }}
                        onClick={() => void handleCopyDetail(copyPayload)}
                      />
                    </Tooltip>
                  </div>
                </div>
                <div style={{ fontSize: 13, fontWeight: 500, color: 'var(--luma-text-primary)' }}>
                  {item.message}
                </div>
                {item.detail && (
                  <div
                    className="luma-selectable"
                    style={{
                      fontSize: 12,
                      color: 'var(--luma-text-secondary)',
                      wordBreak: 'break-word',
                    }}
                  >
                    {item.detail}
                  </div>
                )}
              </div>
            );
          })}
        </div>
      )}
    </Drawer>
  );
};
