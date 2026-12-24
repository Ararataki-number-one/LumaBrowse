import React from 'react';
import { App as AntApp, Button, Drawer, Empty, Tag } from 'antd';
import { Trash2 } from 'lucide-react';
import { api } from '../api/client';
import { useAppStore } from '../store/useAppStore';
import { formatTimestamp } from '../theme/tokens';

const LEVEL_MAP: Record<string, { color: string; label: string }> = {
  info: { color: 'blue', label: '信息' },
  success: { color: 'green', label: '成功' },
  warn: { color: 'orange', label: '提示' },
  error: { color: 'red', label: '错误' },
};

export const ActivityDrawer: React.FC = () => {
  const { message } = AntApp.useApp();
  const { bootstrap, activityDrawerOpen, setActivityDrawerOpen, refreshState } = useAppStore();
  const activities = bootstrap?.activities ?? [];

  const handleClear = async () => {
    try {
      await api.clearActivities();
      await refreshState();
      message.success('已清空操作日志');
    } catch (e) {
      message.error(String(e));
    }
  };

  return (
    <Drawer
      title="操作日志与运行通知"
      open={activityDrawerOpen}
      onClose={() => setActivityDrawerOpen(false)}
      width={420}
      extra={
        <Button
          size="small"
          icon={<Trash2 size={13} />}
          disabled={activities.length === 0}
          onClick={() => void handleClear()}
        >
          清空
        </Button>
      }
      styles={{ body: { padding: '12px 16px' } }}
    >
      {activities.length === 0 ? (
        <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description="暂无运行记录" />
      ) : (
        <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          {activities.map((item) => {
            const meta = LEVEL_MAP[item.level] || LEVEL_MAP.info;
            return (
              <div
                key={item.id}
                className="luma-subtle-box"
                style={{ padding: '10px 12px', display: 'flex', flexDirection: 'column', gap: 4 }}
              >
                <div
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    gap: 8,
                  }}
                >
                  <Tag color={meta.color} style={{ margin: 0 }}>
                    {meta.label}
                  </Tag>
                  <span
                    className="tabular-nums"
                    style={{ fontSize: 11.5, color: 'var(--luma-text-muted)' }}
                  >
                    {formatTimestamp(item.at)}
                  </span>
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
