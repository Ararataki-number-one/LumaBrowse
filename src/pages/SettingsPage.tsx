import React from 'react';
import { App as AntApp, Button, Divider, Input, Radio, Select, Space, Switch, Table, Tag } from 'antd';
import { Keyboard, Palette, SlidersHorizontal, Trash2 } from 'lucide-react';
import { api } from '../api/client';
import type { EngineFamily, ThemeMode } from '../api/types';
import { useAppStore } from '../store/useAppStore';
import { formatTimestamp } from '../theme/tokens';

export const SettingsPage: React.FC = () => {
  const { message } = AntApp.useApp();
  const { bootstrap, setThemeMode, savePreferences, refreshState } = useAppStore();

  const prefs = bootstrap?.prefs;
  const activities = bootstrap?.activities ?? [];

  if (!prefs) return null;

  return (
    <div className="luma-page-scroll">
      <div style={{ maxWidth: 860, display: 'flex', flexDirection: 'column', gap: 14 }}>
        {/* Appearance */}
        <div className="luma-surface-card" style={{ padding: '16px 18px' }}>
          <div style={{ fontSize: 15, fontWeight: 650, display: 'flex', alignItems: 'center', gap: 8, marginBottom: 12 }}>
            <Palette size={16} color="var(--luma-accent)" />
            <span>外观主题与工作区展示</span>
          </div>

          <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12 }}>
              <div>
                <div style={{ fontWeight: 500 }}>界面主题</div>
                <div style={{ fontSize: 12, color: 'var(--luma-text-muted)' }}>
                  同步切换控制台与 Windows 11 DWM 原生深浅边框色
                </div>
              </div>
              <Radio.Group
                optionType="button"
                buttonStyle="solid"
                value={prefs.theme}
                onChange={(e) => void setThemeMode(e.target.value as ThemeMode)}
                options={[
                  { label: '浅色', value: 'light' },
                  { label: '深色', value: 'dark' },
                  { label: '跟随系统', value: 'system' },
                ]}
              />
            </div>

            <Divider style={{ margin: '4px 0' }} />

            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12 }}>
              <div>
                <div style={{ fontWeight: 500 }}>本地工作区名称</div>
                <div style={{ fontSize: 12, color: 'var(--luma-text-muted)' }}>
                  仅保存在本机，无云端账号强制绑定
                </div>
              </div>
              <Input
                style={{ width: 220 }}
                defaultValue={prefs.workspace}
                onBlur={(e) => {
                  const val = e.target.value.trim();
                  if (val && val !== prefs.workspace) {
                    void savePreferences({ workspace: val });
                    message.success('已更新工作区名称');
                  }
                }}
              />
            </div>

            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12 }}>
              <div>
                <div style={{ fontWeight: 500 }}>表格紧凑模式</div>
                <div style={{ fontSize: 12, color: 'var(--luma-text-muted)' }}>
                  适合同时管理大量窗口时提高单屏密度
                </div>
              </div>
              <Switch
                checked={prefs.compact}
                onChange={(v) => void savePreferences({ compact: v })}
              />
            </div>

            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12 }}>
              <div>
                <div style={{ fontWeight: 500 }}>隐藏窗口备注列</div>
                <div style={{ fontSize: 12, color: 'var(--luma-text-muted)' }}>
                  录屏或共享屏幕时可一键隐藏敏感备注文本
                </div>
              </div>
              <Switch
                checked={prefs.hideNotes}
                onChange={(v) => void savePreferences({ hideNotes: v })}
              />
            </div>
          </div>
        </div>

        {/* Engine & Launch Behavior */}
        <div className="luma-surface-card" style={{ padding: '16px 18px' }}>
          <div style={{ fontSize: 15, fontWeight: 650, display: 'flex', alignItems: 'center', gap: 8, marginBottom: 12 }}>
            <SlidersHorizontal size={16} color="var(--luma-accent)" />
            <span>默认内核与启动策略</span>
          </div>
          <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12 }}>
              <div>
                <div style={{ fontWeight: 500 }}>新建窗口默认内核</div>
                <div style={{ fontSize: 12, color: 'var(--luma-text-muted)' }}>
                  100% 真实独立外部内核进程，绝不使用 WebView2 假浏览壳
                </div>
              </div>
              <Select
                style={{ width: 250 }}
                value={prefs.defaultEngine}
                onChange={(v) => void savePreferences({ defaultEngine: v as EngineFamily })}
                options={[
                  { value: 'chromium', label: 'Fingerprint-Chromium / Chrome' },
                  { value: 'camoucat', label: 'Camoucat (Gecko C++ 高风控)' },
                ]}
              />
            </div>

            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12 }}>
              <div>
                <div style={{ fontWeight: 500 }}>打开窗口前先检测代理连通性</div>
                <div style={{ fontSize: 12, color: 'var(--luma-text-muted)' }}>
                  若绑定代理不可达则提前拦截启动，防止意外暴露或登录失败
                </div>
              </div>
              <Switch
                checked={prefs.checkProxyBeforeOpen}
                onChange={(v) => void savePreferences({ checkProxyBeforeOpen: v })}
              />
            </div>
          </div>
        </div>

        {/* Shortcuts */}
        <div className="luma-surface-card" style={{ padding: '16px 18px' }}>
          <div style={{ fontSize: 15, fontWeight: 650, display: 'flex', alignItems: 'center', gap: 8, marginBottom: 10 }}>
            <Keyboard size={16} color="var(--luma-accent)" />
            <span>全局快捷键</span>
          </div>
          <Space size={16} wrap>
            <div>
              <Tag className="tabular-nums">Ctrl + K</Tag>
              <span style={{ fontSize: 12.5 }}>打开全局快速搜索与命令面板</span>
            </div>
            <div>
              <Tag className="tabular-nums">Ctrl + N</Tag>
              <span style={{ fontSize: 12.5 }}>快速进入创建浏览器窗口页</span>
            </div>
            <div>
              <Tag className="tabular-nums">Ctrl + Shift + D</Tag>
              <span style={{ fontSize: 12.5 }}>一键切换浅色 / 深色主题</span>
            </div>
          </Space>
        </div>

        {/* Activity Log History */}
        <div className="luma-surface-card" style={{ padding: '16px 18px' }}>
          <div
            style={{
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'space-between',
              marginBottom: 10,
            }}
          >
            <span style={{ fontSize: 15, fontWeight: 650 }}>最近操作与系统日志 ({activities.length})</span>
            <Button
              size="small"
              icon={<Trash2 size={13} />}
              disabled={activities.length === 0}
              onClick={async () => {
                await api.clearActivities();
                await refreshState();
                message.success('已清空系统日志');
              }}
            >
              清空日志
            </Button>
          </div>
          <Table
            rowKey="id"
            size="small"
            pagination={{ pageSize: 8 }}
            dataSource={activities}
            columns={[
              {
                title: '时间',
                dataIndex: 'at',
                width: 155,
                render: (t: number) => <span className="tabular-nums">{formatTimestamp(t)}</span>,
              },
              {
                title: '级别',
                dataIndex: 'level',
                width: 80,
                render: (lv: string) => (
                  <Tag
                    color={lv === 'error' ? 'red' : lv === 'warn' ? 'orange' : lv === 'success' ? 'green' : 'blue'}
                    style={{ margin: 0 }}
                  >
                    {lv}
                  </Tag>
                ),
              },
              { title: '事件内容', dataIndex: 'message' },
            ]}
          />
        </div>
      </div>
    </div>
  );
};
